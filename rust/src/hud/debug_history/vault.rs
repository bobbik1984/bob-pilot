//! Windows current-user DPAPI. No plaintext fallback, including temporary files.
use super::{now, History, Records};
use std::{
    fs,
    path::{Path, PathBuf},
    ptr,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

fn transform(bytes: &mut [u8], encrypt: bool) -> Result<Vec<u8>, ()> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().map_err(|_| ())?,
        pbData: bytes.as_mut_ptr(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    let none = ptr::null();
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                none,
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                ptr::null(),
                none,
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(());
        }
        let data = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let v = data.to_vec();
        data.fill(0);
        LocalFree(out.pbData.cast());
        Ok(v)
    }
}

const MAX_FILE: u64 = 12 * 1024 * 1024;
fn read(path: &Path) -> Result<Records, ()> {
    match fs::metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Records::default()),
        Ok(m) if m.len() <= MAX_FILE => (),
        _ => return Err(()),
    }
    let mut bytes = fs::read(path).map_err(|_| ())?;
    let mut plain = transform(&mut bytes, false)?;
    let data = serde_json::from_slice(&plain).map_err(|_| ());
    plain.fill(0);
    data
}
// Keep whole turns, newest first. Reserve space for the record envelope
// and DPAPI overhead. A single oversize answer must not wipe the old vault.
pub(super) fn fit_records(data: &mut Records, mut budget: u64) -> Result<(), ()> {
    let mut keep = 0;
    for turn in &data.turns {
        let size = serde_json::to_vec(turn).map_err(|_| ())?.len() as u64 + 1;
        let Some(left) = budget.checked_sub(size) else {
            if keep == 0 {
                return Err(());
            }
            break;
        };
        budget = left;
        keep += 1;
    }
    data.turns.truncate(keep);
    Ok(())
}

fn write(path: &Path, data: &Records) -> Result<(), ()> {
    let mut plain = serde_json::to_vec(data).map_err(|_| ())?;
    let encrypted = transform(&mut plain, true);
    plain.fill(0);
    let encrypted = encrypted?;
    if encrypted.len() as u64 > MAX_FILE {
        return Err(());
    }
    let tmp = path.with_extension("dat.tmp");
    fs::write(&tmp, encrypted).map_err(|_| ())?;
    fs::rename(tmp, path).map_err(|_| ())
}
fn lock(path: &Path) -> Result<fs::File, ()> {
    fs::create_dir_all(path.parent().ok_or(())?).map_err(|_| ())?;
    let file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))
        .map_err(|_| ())?;
    file.try_lock().map_err(|_| ())?;
    Ok(file)
}
fn path(root: &Path) -> PathBuf {
    root.join("memory/history.dat")
}
fn stamp(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

#[derive(Default)]
pub(super) struct Store {
    path: Option<PathBuf>,
    stamp: Option<SystemTime>,
    checked: Option<Instant>,
    pub(super) error: bool,
}
impl History {
    pub(crate) fn open(root: &Path) -> Self {
        let mut h = Self::default();
        h.store.path = Some(path(root));
        h.refresh(true);
        h
    }
    pub(crate) fn refresh(&mut self, force: bool) -> bool {
        if !force
            && self
                .store
                .checked
                .is_some_and(|i| i.elapsed().as_secs() < 2)
        {
            return false;
        }
        self.store.checked = Some(Instant::now());
        let Some(p) = self.store.path.as_ref() else {
            return self.data.prune(now());
        };
        let mut changed = false;
        let disk_changed = stamp(p) != self.store.stamp;
        if disk_changed || self.store.error {
            let Ok(_guard) = lock(p) else {
                self.store.error = true;
                return false;
            };
            let Ok(mut data) = read(p) else {
                self.store.error = true;
                return false;
            };
            if self.data.generation == data.generation {
                if let Some(t) = self
                    .data
                    .turns
                    .pop_front()
                    .filter(|t| t.status == "running")
                {
                    data.turns.push_front(t);
                }
            }
            self.data = data;
            self.store.stamp = stamp(p);
            self.store.error = false;
            changed = true;
        }
        if self.data.prune(now()) {
            self.save();
            changed = true;
        }
        changed
    }
    pub(super) fn save(&mut self) {
        let Some(p) = self.store.path.as_ref() else {
            return;
        };
        let result = (|| {
            let _guard = lock(p)?;
            if stamp(p) != self.store.stamp || self.store.error {
                let data = read(p)?;
                self.store.stamp = stamp(p);
                // Another HUD or the settings window won the race. Never undo a clear.
                self.data = data;
                return Ok::<_, ()>(());
            }
            self.data.prune(now());
            let running = self
                .data
                .turns
                .front()
                .is_some_and(|t| t.status == "running")
                .then(|| self.data.turns.pop_front().unwrap());
            let result = fit_records(&mut self.data, MAX_FILE - 64 * 1024)
                .and_then(|_| write(p, &self.data));
            if let Some(t) = running {
                self.data.turns.push_front(t)
            }
            result?;
            self.store.stamp = stamp(p);
            Ok(())
        })();
        self.store.error = result.is_err();
    }
    pub(crate) fn clear(root: &Path) -> Result<(), String> {
        let p = path(root);
        let _guard = lock(&p).map_err(|_| "history_busy")?;
        let generation = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        write(
            &p,
            &Records {
                generation,
                ..Default::default()
            },
        )
        .map_err(|_| "history_clear_failed".to_string())
    }
}
