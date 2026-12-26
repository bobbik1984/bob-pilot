//! Short-lived reservations become durable review markers only on ambiguity.
//! No raw arguments, business identifiers, URLs or authorization are stored.
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};

pub fn notice(v: &Value, en: bool) -> String {
    let id = v["operation_id"].as_str().unwrap_or("");
    if v["return_unverified"]==true && v["selection_verified"]==true {
        return if en {format!("Selection verified. Focus or pointer return is unverified. Do not repeat. Check locally with /review. {id}")}
            else {format!("已核实选中目标，焦点或指针归还未确认。请勿重复点击，核对后在小球输入 /review。{id}")};
    }
    if v["status"] == "effect_storage_unavailable" {
        return if en {
            "Cannot record the action. Nothing sent."
        } else {
            "无法记录操作状态，未执行。 "
        }
        .into();
    }
    if en {
        format!("Result uncertain. Check the target and release any held keys, then enter /review locally. No automatic retry. {id}")
    } else {
        format!("已停止，未自动重试。请核对目标结果，确认键鼠已松开后在小球输入 /review。{id}")
    }
}
pub struct Attempt {
    path: PathBuf,
    handle: File,
    id: String,
}

fn folder(root: &Path) -> PathBuf {
    root.join("pending-effects")
}
fn denied(reason: &str) -> Value {
    let mut v = crate::hitl::reject(reason);
    v["next"] = json!("check_result_only");
    v["review_required"] = json!(true);
    v
}
impl Attempt {
    fn reserve(root: &Path, kind: &str, key: u64) -> Result<Self, Value> {
        let dir = folder(root);
        fs::create_dir_all(&dir).map_err(|_| denied("effect_storage_unavailable"))?;
        let path = dir.join(format!("{kind}-{key:016x}.pending"));
        let mut opts = OpenOptions::new();
        opts.read(true).write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            opts.share_mode(0);
        }
        let handle = opts.open(&path).map_err(|e| {
            denied(
                if e.kind() == std::io::ErrorKind::AlreadyExists || path.exists() {
                    "replay_blocked"
                } else {
                    "effect_storage_unavailable"
                },
            )
        })?;
        let id = format!(
            "{:016x}",
            crate::hitl::hash((key, std::process::id(), std::time::SystemTime::now()))
        );
        use std::io::Write;
        (&handle)
            .write_all(id.as_bytes())
            .and_then(|_| handle.sync_all())
            .map_err(|_| denied("effect_storage_unavailable"))?;
        Ok(Self { path, handle, id })
    }
    // A recipe and a direct control may refer to the same form with different
    // identifiers. Only transport ambiguity leaves this cross-entry hold.
    pub fn web_route(root:&Path,url:&str)->Result<Self,Value>{
        Self::web(root,crate::hitl::hash(("web-route",crate::brain::origin_of(url))))
    }
    pub fn web(root: &Path, key: u64) -> Result<Self, Value> {
        Self::reserve(root, "web", key)
    }
    pub fn desktop(root: &Path, name: &str, args: &Value) -> Result<Option<Self>, Value> {
        let name = name.trim_start_matches("pilot_");
        if !crate::hitl::background(name) && crate::input_guard::pending() {
            return Err(denied("input_cleanup_pending"));
        }
        if !matches!(
            name,
            "desktop_click"
                | "desktop_view_click"
                | "desktop_type"
                | "desktop_hotkey"
                | "desktop_drag"
                | "desktop_batch"
                | "sheet_fill_cells"
        ) {
            return Ok(None);
        }
        // A native window cannot reliably distinguish an Enter from a button
        // on the same form. Never key by the spelling of the tool or prompt.
        let h = args["hwnd"].as_i64().filter(|h| *h != 0);
        #[cfg(windows)]
        let h = if h.is_none() && matches!(name, "desktop_click" | "desktop_view_click") {
            use crate::win32_desktop::*;
            let m = get_screen_metrics();
            let rect = (
                m.virtual_left,
                m.virtual_top,
                m.virtual_left + m.virtual_width,
                m.virtual_top + m.virtual_height,
            );
            let (x, y) = norm_to_screen_pixel(
                rect,
                args["x_norm"].as_f64().unwrap_or(500.),
                args["y_norm"].as_f64().unwrap_or(500.),
            );
            get_window_at_point(x, y).map(|w| w.hwnd as i64)
        } else {
            h
        };
        let Some(key) = crate::observation::surface(h) else {
            // For an inaccessible process retain a conservative native scope.
            return if let Some(hwnd) =
                h.filter(|h| crate::win32_desktop::get_window_info(Some(*h as isize)).is_some())
            {
                Self::reserve(root, "window", crate::hitl::hash(hwnd)).map(Some)
            } else {
                Ok(None)
            };
        };
        Self::reserve(root, "window", key).map(Some)
    }
    pub fn finish(self, v: &mut Value) {
        if crate::input_guard::pending()
            && v["execution_status"] != "not_executed"
            && self
                .path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("window-"))
        {
            v["input_cleanup_pending"] = json!(true);
            v["outcome_unknown"] = json!(true);
        }
        let pending = unknown(v);
        if pending || v["submission_verified"] == false {
            // A normal submit can still be followed by read-only verification.
            // Keep its hold across reconnects without changing the dispatch receipt.
            if pending {
                v["outcome_unknown"] = json!(true);
                v["review_required"] = json!(true);
            }
            v["replay_hold"] = json!(true);
            v["operation_id"] = json!(self.id);
            v["next"] = json!("check_result_only");
        } else {
            drop(self.handle);
            if fs::remove_file(self.path).is_err() {
                v["review_required"] = json!(true);
                v["next"] = json!("check_result_only");
            }
        }
    }
}
fn unknown(v: &Value) -> bool {
    v["outcome_unknown"] == true
        || v["write_uncertain"] == true
        || v["release_pending"].as_u64().unwrap_or(0) > 0
        || (v["ok"] == false
            && (v["completed_inputs"].as_u64().unwrap_or(0) > 0
                || v["drag_inputs_sent"].as_u64().unwrap_or(0) > 0))
        || v["results"]
            .as_array()
            .is_some_and(|a| a.iter().any(|r| unknown(&r["result"])))
}
pub fn complete(attempt: Option<Attempt>, v: &mut Value) {
    if let Some(a) = attempt {
        a.finish(v)
    }
}
fn markers(root: &Path) -> Vec<(PathBuf, String)> {
    let mut out = vec![];
    for entry in folder(root).read_dir().into_iter().flatten().flatten() {
        let p = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_file())
            || p.extension().is_none_or(|x| x != "pending")
        {
            continue;
        }
        if let Ok(s) = fs::read_to_string(&p) {
            if s.len() <= 16 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
                out.push((p, s));
            }
        }
    }
    out
}
pub fn status(root: &Path) -> Value {
    json!({"pending_operations":markers(root).len(),"input_cleanup_pending":crate::input_guard::pending()})
}
// Called only from the local UI after review. A concurrent acknowledgement
// must not delete a reservation created while the dialog was open.
fn acknowledge(p: &Path, id: &str) -> bool {
    let Ok(lock) = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(p.with_file_name("review.lock"))
    else {
        return false;
    };
    if lock.try_lock().is_err() {
        return false;
    }
    fs::read_to_string(p).is_ok_and(|v| v == id) && fs::remove_file(p).is_ok()
}
#[cfg(any(windows,test))]
fn review_question(web:bool,en:bool,id:&str)->String {
    let short=id.get(id.len().saturating_sub(4)..).unwrap_or(id);
    match (web,en) {
        (true,true)=>format!("Have you checked the last action on the web page?\n\nYes clears this hold. No keeps it paused.\nNothing will be resent. No permissions will change.\n\nReference ending in {short}"),
        (false,true)=>format!("Have you checked what happened in the target window?\n\nYes clears this hold. No keeps it paused.\nNothing will be repeated. No permissions will change.\n\nReference ending in {short}"),
        (true,false)=>format!("请先查看网页，确认上次操作是否生效。\n\n已核对，解除本次暂停吗？\n选「是」解除，选「否」保留暂停。\n不会重复提交，也不会增加权限。\n\n操作尾号 {short}"),
        (false,false)=>format!("请先查看目标窗口，确认上次操作的结果。\n\n已核对，解除本次暂停吗？\n选「是」解除，选「否」保留暂停。\n不会重复操作，也不会增加权限。\n\n操作尾号 {short}"),
    }
}

#[test]
fn local_review_explains_both_choices_without_raw_id() {
    for web in [false,true] {
        for en in [false,true] {
            let q=review_question(web,en,"001122334455abcd");
            assert!(q.ends_with("abcd") && !q.contains("00112233"));
            assert!(if en {q.contains("Yes") && q.contains("No keeps")} else {q.contains("选「是」") && q.contains("选「否」")});
        }
    }
}

#[cfg(windows)]
pub fn review(root: &Path, en: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONINFORMATION, MB_TOPMOST, MB_YESNO,
    };
    let show = |text: &str, buttons: u32| {
        let w = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                w(text).as_ptr(),
                w(if en {"BobPilot · Check the last action"} else {"BobPilot · 核对上次操作"}).as_ptr(),
                buttons | MB_TOPMOST,
            )
        }
    };
    let ask = |s: &str| show(s, MB_YESNO | MB_DEFBUTTON2 | MB_ICONINFORMATION) == IDYES;
    let list = markers(root);
    let held = crate::input_guard::pending();
    if list.is_empty() && !held {
        show(
            if en {
                "No unresolved actions."
            } else {
                "没有待核对的操作。"
            },
            0,
        );
        return;
    }
    if held
        && ask(if en {
            "Check that all keys and mouse buttons are up. Resume physical input? No replay."
        } else {
            "请确认键盘按键和鼠标按键都已松开。恢复物理输入？不会重放动作。"
        })
        && !crate::input_guard::acknowledge()
    {
        show(
            if en {
                "Input still busy."
            } else {
                "仍有输入在进行，请停手后再核对。"
            },
            0,
        );
        return;
    }
    for (p, id) in list {
        let web = p
            .file_name()
            .is_some_and(|s| s.to_string_lossy().starts_with("web-"));
        let msg = review_question(web, en, &id);
        if ask(&msg) && !acknowledge(&p, &id) {
            show(
                if en {
                    "Review state changed."
                } else {
                    "待核对状态已变化，请重新查看。"
                },
                0,
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lost_receipt_survives_reconnect() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let first = Attempt::web(root, 11).unwrap();
        assert!(Attempt::web(root, 11).is_err());
        let path = first.path.clone();
        let mut v = json!({"outcome_unknown":true});
        first.finish(&mut v);
        assert!(
            matches!(Attempt::web(root,11),Err(ref e) if e["execution_status"]=="not_executed")
        );
        Attempt::web(root, 12)
            .unwrap()
            .finish(&mut json!({"ok":true}));
        assert_eq!(markers(root).len(), 1);
        assert!(acknowledge(&path, v["operation_id"].as_str().unwrap()));
        let next = Attempt::web(root, 11).unwrap();
        drop(next); // crash before reply
        let mut submit = json!({"ok":true,"submission_verified":false});
        Attempt::web(root, 22).unwrap().finish(&mut submit);
        assert_eq!(submit["replay_hold"], true);
        assert_ne!(submit["outcome_unknown"], true);
        assert!(Attempt::web(root, 22).is_err());
        assert!(!acknowledge(&path, v["operation_id"].as_str().unwrap()));
        assert!(Attempt::web(root, 11).is_err());
        assert!(unknown(
            &json!({"results":[{"result":{"release_pending":1}}]})
        ));
        assert!(!unknown(&crate::hitl::reject("denied")));
    }
}
