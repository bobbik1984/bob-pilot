//! Standalone-only review grants. Console can list/revoke, never create.
//! Neither tool arguments nor editable preferences can mint an entry.
use crate::{local_seal::transform, win32_desktop::WindowInfo};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub(crate) struct App {
    version: u8,
    path: PathBuf,
    bytes: u64,
    modified: u64,
}

impl App {
    pub(crate) fn identify(w: &WindowInfo) -> Option<Self> {
        if w.is_elevated
            || w.pid == 0
            || w.pid == std::process::id()
            || crate::hitl::browser_process(&w.process_name)
        {
            return None;
        }
        let exe = w.process_name.to_ascii_lowercase();
        if !exe.ends_with(".exe")
            || matches!(
                exe.as_str(),
                "explorer.exe"
                    | "applicationframehost.exe"
                    | "msedgewebview2.exe"
                    | "electron.exe"
                    | "rundll32.exe"
                    | "javaw.exe"
                    | "python.exe"
                    | "pythonw.exe"
                    | "cmd.exe"
                    | "powershell.exe"
                    | "pwsh.exe"
                    | "windowsterminal.exe"
                    | "conhost.exe"
                    | "wscript.exe"
                    | "node.exe"
            )
        {
            return None;
        }
        #[cfg(test)]
        if w.pid == 92 && w.hwnd == 707 && exe == "fixture.exe" {
            return Some(Self {
                version: 1,
                path: "fixture.exe".into(),
                bytes: 1,
                modified: 1,
            });
        }
        let (path, elevated) = crate::win32_desktop::query_process_path(w.pid);
        if elevated != Some(false) || !Path::new(&path).is_absolute() {
            return None;
        }
        let path = fs::canonicalize(path).ok()?;
        if !path.file_name()?.to_str()?.eq_ignore_ascii_case(&exe) {
            return None;
        }
        let meta = fs::metadata(&path).ok()?;
        if !meta.is_file() {
            return None;
        }
        use std::os::windows::fs::MetadataExt;
        Some(Self {
            version: 1,
            path,
            bytes: meta.len(),
            modified: meta.last_write_time(),
        })
    }
    fn id(&self) -> String {
        format!("{:016x}", crate::hitl::hash(("unread-app-v1", &self.path)))
    }
    pub(crate) fn file(&self, root: &Path) -> PathBuf {
        folder(root).join(self.id())
    }
    pub(crate) fn permitted(&self, root: &Path) -> bool {
        load(&self.file(root)).as_ref() == Some(self)
    }
    pub(super) fn store(&self, root: &Path) -> Option<()> {
        let mut bytes = serde_json::to_vec(self).ok()?;
        let sealed = transform(&mut bytes, true).ok()?;
        let dir = folder(root);
        fs::create_dir_all(&dir).ok()?;
        let tmp = dir.join(format!("{}.{}.tmp", self.id(), std::process::id()));
        let mut f = fs::File::create_new(&tmp).ok()?;
        let result = f.write_all(&sealed).and_then(|_| f.sync_all());
        drop(f);
        if result
            .and_then(|_| fs::rename(&tmp, self.file(root)))
            .is_err()
        {
            let _ = fs::remove_file(&tmp);
            return None;
        }
        self.permitted(root).then_some(())
    }
}
fn folder(root: &Path) -> PathBuf {
    root.join("unread-apps")
}
fn valid_id(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|c| c.is_ascii_hexdigit())
}
fn load(path: &Path) -> Option<App> {
    let mut buf = vec![];
    fs::File::open(path)
        .ok()?
        .take(16385)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() > 16384 {
        return None;
    }
    let mut plain = transform(&mut buf, false).ok()?;
    let app = serde_json::from_slice::<App>(&plain).ok();
    plain.fill(0);
    app
}
pub(crate) fn list(root: &Path) -> Vec<Value> {
    let mut out = vec![];
    let Ok(entries) = fs::read_dir(folder(root)) else {
        return out;
    };
    for entry in entries.flatten() {
        let Ok(id) = entry.file_name().into_string() else {
            continue;
        };
        if !valid_id(&id) {
            continue;
        }
        if let Some(app) = load(&entry.path()).filter(|app| app.id() == id && app.version == 1) {
            if let Some(name) = app.path.file_name().and_then(|s| s.to_str()) {
                out.push(json!({"id":id,"name":name}))
            }
        }
    }
    out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    out
}
pub(crate) fn revoke(root: &Path, id: &str) -> bool {
    valid_id(id) && fs::remove_file(folder(root).join(id)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grants_are_file_bound_private_and_revocable() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let app = App {
            version: 1,
            path: "one/fixture.exe".into(),
            bytes: 2,
            modified: 5,
        };
        assert!(!app.permitted(root));
        app.store(root).unwrap();
        assert!(app.permitted(root));
        assert!(!json!(list(root)).to_string().contains("one/"));
        let mut other = app.clone();
        other.path = "two/fixture.exe".into();
        fs::copy(app.file(root), other.file(root)).unwrap();
        assert!(!other.permitted(root));
        other.store(root).unwrap();
        assert_eq!(list(root).len(), 2);
        assert!(!App {
            modified: 6,
            ..app.clone()
        }
        .permitted(root));
        assert!(!revoke(root, "../fixture.exe"));
        assert!(revoke(root, &app.id()));
        assert!(!app.permitted(root) && other.permitted(root));
        fs::write(other.file(root), b"{}").unwrap();
        assert!(!other.permitted(root) && list(root).is_empty());
    }
}
