//! Window-bound Excel automation. Never attach to the global active application,
//! open workbooks, select a different tab, execute formulas, or fall back to keystrokes.
use super::*;
use crate::hitl::{self, Frame, Surface};
use std::time::Instant;
use windows::core::{Interface, BSTR, GUID, PCWSTR};
use windows::Win32::{
    Foundation::HWND,
    System::{
        Com::{
            CoInitializeEx, CoUninitialize, IDispatch, COINIT_MULTITHREADED, DISPATCH_PROPERTYGET,
            DISPATCH_PROPERTYPUT, DISPPARAMS,
        },
        Variant::{VARIANT, VT_EMPTY},
    },
    UI::Accessibility::AccessibleObjectFromWindow,
};

type R<T> = Result<T, &'static str>;
const UNKNOWN: &str = "anchor_unavailable";
const CHANGED: &str = "target_changed";
pub(crate) const MAX: usize = 256;
pub(super) fn native(w: &WindowInfo) -> bool {
    w.process_name.eq_ignore_ascii_case("excel.exe")
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
fn apartment() -> R<Apartment> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| UNKNOWN)?;
    }
    Ok(Apartment)
}

struct Object(IDispatch);
impl Object {
    fn invoke(&self, key: &str, args: &mut [VARIANT], put: bool) -> R<VARIANT> {
        let name: Vec<_> = key.encode_utf16().chain([0]).collect();
        let mut id = 0;
        let mut property = -3; // DISPID_PROPERTYPUT
        let mut p = DISPPARAMS::default();
        if !args.is_empty() {
            p.cArgs = args.len() as u32;
            p.rgvarg = args.as_mut_ptr();
        }
        if put {
            p.cNamedArgs = 1;
            p.rgdispidNamedArgs = &mut property;
        }
        let mut out = VARIANT::default();
        unsafe {
            self.0
                .GetIDsOfNames(&GUID::zeroed(), &PCWSTR(name.as_ptr()), 1, 1033, &mut id)
                .map_err(|_| UNKNOWN)?;
            self.0
                .Invoke(
                    id,
                    &GUID::zeroed(),
                    1033,
                    if put {
                        DISPATCH_PROPERTYPUT
                    } else {
                        DISPATCH_PROPERTYGET
                    },
                    &p,
                    Some(&mut out),
                    None,
                    None,
                )
                .map_err(|_| UNKNOWN)?;
        }
        Ok(out)
    }
    fn prop(&self, name: &str) -> R<VARIANT> {
        self.invoke(name, &mut [], false)
    }
    fn obj(&self, name: &str) -> R<Object> {
        IDispatch::try_from(&self.prop(name)?)
            .map(Object)
            .map_err(|_| UNKNOWN)
    }
    fn text(&self, name: &str) -> R<String> {
        let v = self.prop(name)?;
        if unsafe { v.Anonymous.Anonymous.vt } == VT_EMPTY {
            return Ok(String::new());
        }
        BSTR::try_from(&v)
            .map(|s| s.to_string())
            .map_err(|_| UNKNOWN)
    }
    fn flag(&self, name: &str) -> R<bool> {
        bool::try_from(&self.prop(name)?).map_err(|_| UNKNOWN)
    }
    fn num(&self, name: &str) -> R<i32> {
        i32::try_from(&self.prop(name)?).map_err(|_| UNKNOWN)
    }
    fn cell(&self, addr: &str) -> R<Object> {
        let (col, row) = coord(addr)?;
        let val = self
            .invoke(
                "Cells",
                &mut [VARIANT::from(col as i32), VARIANT::from(row as i32)],
                false,
            )
            .or_else(|_| self.invoke("Range", &mut [VARIANT::from(addr)], false))?;
        let cell = Object(IDispatch::try_from(&val).map_err(|_| UNKNOWN)?);
        if cell.num("Row")? != row as i32
            || cell.num("Column")? != col as i32
            || cell.num("Count")? != 1
        {
            return Err(CHANGED);
        }
        Ok(cell)
    }
    fn identity(&self) -> R<u64> {
        let sheet = self.obj("ActiveSheet")?;
        let book = sheet.obj("Parent")?;
        Ok(hitl::hash((
            book.text("FullName")?,
            sheet.text("CodeName")?,
            sheet.text("Name")?,
        )))
    }
}
fn coord(a: &str) -> R<(usize, usize)> {
    super::cell_xy(a)
        .filter(|(c, r)| *c <= 16384 && *r <= 1048576)
        .ok_or("invalid_args")
}
fn rectangle(s: &str) -> R<(Vec<String>, usize)> {
    let (a, b) = s.split_once(':').unwrap_or((s, s));
    let ((x, y), (u, v)) = (coord(a)?, coord(b)?);
    if x > u || y > v || (u - x + 1).saturating_mul(v - y + 1) > MAX {
        return Err("invalid_args");
    }
    Ok((
        (y..=v)
            .flat_map(|r| (x..=u).map(move |c| crate::uia_html::address(c, r)))
            .collect(),
        u - x + 1,
    ))
}

fn permitted(w: &WindowInfo, g: &ActionGate) -> R<()> {
    if w.hwnd == 0 || !native(w) || w.is_elevated || w.pid == 0 {
        return Err("denied");
    }
    if g.is_privacy_blacklisted(&w.process_name, &w.title)
        .is_some()
        || crate::uia_html::secret_hint(&w.title)
    {
        return Err("privacy_blacklist");
    }
    if crate::uia_html::modal(w.hwnd) {
        return Err("WAITING_FOR_HUMAN");
    }
    Ok(())
}
fn connect(w: &WindowInfo, g: &ActionGate) -> R<Object> {
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowExW;
    permitted(w, g)?;
    let child = |parent, cls: &str| {
        let name: Vec<_> = cls.encode_utf16().chain([0]).collect();
        let hwnd = unsafe {
            FindWindowExW(
                parent,
                std::ptr::null_mut(),
                name.as_ptr(),
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            Err(UNKNOWN)
        } else {
            Ok(hwnd)
        }
    };
    let pane = child(child(w.hwnd as _, "XLDESK")?, "EXCEL7")?;
    let mut raw = std::ptr::null_mut();
    let window = unsafe {
        AccessibleObjectFromWindow(HWND(pane), 0xfffffff0, &IDispatch::IID, &mut raw)
            .map_err(|_| UNKNOWN)?;
        if raw.is_null() {
            return Err(UNKNOWN);
        }
        Object(IDispatch::from_raw(raw))
    };
    if window.num("Hwnd")? as u32 != w.hwnd as u32 {
        return Err(CHANGED);
    }
    Ok(window)
}
fn verify(w: &WindowInfo, g: &ActionGate, window: &Object, page: u64) -> R<()> {
    let now = get_window_info(Some(w.hwnd)).ok_or(CHANGED)?;
    if now.pid != w.pid || now.title != w.title {
        return Err(CHANGED);
    }
    permitted(&now, g)?;
    if window.identity()? != page {
        return Err(CHANGED);
    }
    Ok(())
}
fn fingerprint(c: &Object) -> R<u64> {
    Ok(hitl::hash((c.text("Formula")?, c.text("NumberFormat")?)))
}

pub(crate) fn snapshot(
    hwnd: isize,
    pid: u32,
    gate: &ActionGate,
    expected_page: u64,
    addresses: Vec<String>,
) -> Option<Frame> {
    let win = get_window_info(Some(hwnd))?;
    if win.pid != pid || permitted(&win, gate).is_err() {
        return None;
    }
    let _com = apartment().ok()?;
    let window = connect(&win, gate).ok()?;
    let page = window.identity().ok()?;
    if page != expected_page {
        return Some(Frame {
            page,
            ..Frame::default()
        });
    }
    let sheet = window.obj("ActiveSheet").ok()?;
    let mut frame = Frame {
        page,
        ..Frame::default()
    };
    for name in addresses {
        let cell = sheet.cell(&name).ok()?;
        frame.fields.insert(name, fingerprint(&cell).ok()?);
    }
    verify(&win, gate, &window, page).ok()?;
    Some(frame)
}

fn abort(ks: &KillSwitch, cancel: Option<&AtomicBool>) -> R<()> {
    if ks.is_triggered() {
        return Err("emergency_stopped");
    }
    if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
        return Err("cancelled");
    }
    if let Some(status) = hitl::blocked() {
        return Err(status);
    }
    Ok(())
}

// Never export formulas, underlying unformatted values or their fingerprints.
// Format alone can hide a changed number or make a literal look like a formula.
#[derive(PartialEq)]
struct Readback {
    display: String,
    formula: bool,
    content: u64,
}
fn readback(cell:&Object)->R<Readback> {
    Ok(Readback {
        display:cell.text("Text")?,
        formula:cell.flag("HasFormula")?,
        content:hitl::hash((fingerprint(cell)?,cell.text("Value2")?)),
    })
}

pub(super) fn read(
    w: &WindowInfo,
    range: Option<&str>,
    g: &ActionGate,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    let start = Instant::now();
    let run = || -> R<Value> {
        abort(ks, cancel)?;
        let _com = apartment()?;
        let window = connect(w, g)?;
        let page = window.identity()?;
        let sheet = window.obj("ActiveSheet")?;
        crate::continuity::sheet_target(page)?;
        let range = match range.map(str::trim).filter(|s| !s.is_empty()) {
            Some(r) => r.to_owned(),
            None => sheet.obj("UsedRange")?.text("Address")?.replace('$', ""),
        };
        let (addresses, width) = rectangle(&range)?;
        let mut values = Vec::new();
        let mut stamps = Vec::new();
        let mut formulas = Vec::new();
        let mut chars = 0;
        for a in &addresses {
            abort(ks, cancel)?;
            let stamp = readback(&sheet.cell(a)?)?;
            if stamp.formula { formulas.push(a); }
            let value = stamp.display.clone();
            stamps.push(stamp);
            chars += value.len();
            if chars > 65536 || value.contains(['\r', '\n', '\t']) {
                return Err("invalid_args");
            }
            values.push(value);
        }
        // A read does not monopolize the desktop writer. Reject torn reads
        // when a person or another client changes this range mid-observation.
        verify(w, g, &window, page)?;
        let fresh=window.obj("ActiveSheet")?;
        for (a, stamp) in addresses.iter().zip(&stamps) {
            abort(ks, cancel)?;
            if &readback(&fresh.cell(a)?)? != stamp { return Err(CHANGED); }
        }
        verify(w, g, &window, page)?;
        crate::continuity::sheet(page, &range, hitl::hash(stamps.iter().map(|s| (s.content, &s.display, s.formula)).collect::<Vec<_>>()))?;
        let pause_scope = hitl::current().map(|t| {
            t.remember_sheet(&Surface::Native(w.hwnd, w.pid), page, &addresses)
        }).transpose()?;
        let text = values
            .chunks(width)
            .map(|row| row.join("\t"))
            .collect::<Vec<_>>()
            .join("\n");
        Ok(
            json!({"ok":true,"status":"ok","channel":"excel_native","range":range,"worksheet_ref":format!("w{page:016x}"),
      "pause_scope":pause_scope,"range_proof":{"samples":2,"scope":"active_sheet","cells":addresses.len(),"formula_cells":formulas},
      "char_count":text.chars().count(),"table_summary":summarize_tsv_table(&text,40),
      "text":text,"truncated":false,"clipboard_changed":false,"readback_verified":true,
      "duration_ms":start.elapsed().as_millis() as u64}),
        )
    };
    run().unwrap_or_else(|e| json!({"ok":false,"status":e,"channel":"excel_native"}))
}

fn writable(cell: &Object) -> R<()> {
    if cell.flag("HasFormula")? || cell.flag("MergeCells")? || cell.flag("HasArray")? {
        return Err("denied");
    }
    Ok(())
}
fn valid_value(text: &str) -> bool {
    !text.trim().is_empty()
        && !text.contains(['\t', '\r', '\n', '\0'])
        && !text.trim_start().starts_with(['=', '+', '@'])
        && (!text.trim_start().starts_with('-') || text.parse::<f64>().is_ok_and(f64::is_finite))
        && text.encode_utf16().count() <= 32767
}
pub(super) fn fill(
    w: &WindowInfo,
    cells: &[(String, String)],
    g: &ActionGate,
    ks: &KillSwitch,
    cancel: Option<&AtomicBool>,
) -> Value {
    let start = Instant::now();
    let mut sent = vec![];
    let mut verified = 0usize;
    let mut worksheet=None;
    let mut skipped = 0;
    let mut uncertain = false;
    let mut run = || -> R<()> {
        abort(ks, cancel)?;
        permitted(w, g)?;
        let surface = Surface::Native(w.hwnd, w.pid);
        let task = hitl::current().ok_or(UNKNOWN)?;
        if cells.is_empty() || cells.len() > 50 {
            return Err("invalid_args");
        }
        let mut names = Vec::new();
        for (a, v) in cells {
            let a = a.trim().to_ascii_uppercase();
            coord(&a)?;
            if v.trim_start().starts_with('='){return Err("formula_not_supported");}
            if names.contains(&a) || !valid_value(v) {
                return Err("invalid_args");
            }
            if task.checked(&surface) && !task.sheet_known(&surface, &a) {
                return Err(UNKNOWN);
            }
            names.push(a)
        }
        if task.cell_replay(&surface, cells) {
            return Err("replay_blocked");
        }
        let _com = apartment()?;
        let window = connect(w, g)?;
        let page = window.identity()?;
        worksheet=Some(format!("w{page:016x}"));
        task.remember_sheet(&surface, page, &names)?;
        let sheet = window.obj("ActiveSheet")?;
        if sheet.obj("Parent")?.flag("ReadOnly")?
            || sheet.flag("ProtectContents")?
            || window.obj("SelectedSheets")?.num("Count")? != 1
        {
            return Err("denied");
        }
        let mut plan = Vec::new();
        for (addr, (_, text)) in names.iter().zip(cells) {
            if task.locked(&surface, addr) {
                skipped += 1;
                continue;
            }
            let cell = sheet.cell(addr)?;
            writable(&cell)?;
            let digest = fingerprint(&cell)?;
            if task.sheet_changed(&surface, addr, digest) {
                skipped += 1;
                continue;
            }
            plan.push((addr, cell, text, digest));
        }
        if plan.is_empty() {
            return Err("HUMAN_EDITED");
        }
        verify(w, g, &window, page)?;
        if let Err(e) = guarded_focus(w.hwnd, ks, cancel, false) {
            return Err(if e["status"] == "paused_user_busy" {
                "paused_user_busy"
            } else {
                "focus_lost"
            });
        }
        let origin = get_cursor_pos();
        let mut expected = Vec::new();
        for (addr, cell, text, digest) in plan {
            abort(ks, cancel)?;
            let _lease = crate::input_guard::INPUT.enter().ok_or("cancelled")?;
            writable(&cell)?;
            let fmt = cell.text("NumberFormat")?;
            if fingerprint(&cell)? != digest {
                return Err("HUMAN_EDITED");
            }
            if window.obj("SelectedSheets")?.num("Count")? != 1 {
                return Err(CHANGED);
            }
            verify(w, g, &window, page)?;
            check_calm_guard(origin, w.hwnd, ks).map_err(|err| match err.as_str() {
                "cancelled" => "cancelled",
                "emergency_stopped" => "emergency_stopped",
                "focus_lost" => "focus_lost",
                "human_takeover" => "human_takeover",
                _ => "paused_user_busy",
            })?;
            if held(&[]) || get_cursor_pos() != origin || !document_current(w) {
                return Err("human_takeover");
            }
            abort(ks, cancel)?;
            uncertain = true;
            let installed = cell.invoke("Value2", &mut [VARIANT::from(text.as_str())], true);
            task.cell_sent(surface.clone(), addr);
            installed?;
            uncertain = false;
            sent.push(addr.clone());
            verify(w, g, &window, page)?;
            let fresh = sheet.cell(addr)?;
            if fresh.flag("HasFormula")?
                || fresh.text("NumberFormat")? != fmt
                || fresh.text("Value2")? != *text
            {
                return Err("readback_mismatch");
            }
            expected.push(readback(&fresh)?);
            verified += 1;
        }
        // A later edit can invalidate an earlier one. Re-open all sent
        // cells by address, never autofill missing or skipped cells.
        verified=0;
        verify(w,g,&window,page)?;
        let fresh=window.obj("ActiveSheet")?;
        for (name,stamp) in sent.iter().zip(expected) {
            abort(ks,cancel)?;
            if readback(&fresh.cell(name)?)?!=stamp {return Err("readback_mismatch")}
            verified+=1;
        }
        verify(w,g,&window,page)?;
        Ok(())
    };
    let outcome = run();
    let status = outcome.err().unwrap_or("ok");
    json!({"ok":outcome.is_ok()||(status=="HUMAN_EDITED" && skipped==cells.len()),"status":status,"channel":"excel_native",
   "total":cells.len(),"filled_count":sent.len(),"filled_cells":sent,"verified_count":verified,"worksheet_ref":worksheet,"verified_cells":&sent[..verified],
   "readback_verified":outcome.is_ok()&&verified>0,"write_uncertain":uncertain,"skipped_human_edited":skipped,
   "duration_ms":start.elapsed().as_millis() as u64})
}

#[test]
fn bounded_cell_scope_and_no_formula_injection() {
    assert_eq!(rectangle("c1:D2").unwrap().0, ["C1", "D1", "C2", "D2"]);
    for bad in ["A0", "XFE1", "A1:A257", "D2:C2", "Sheet1!C2", "A2:B9:C9"] {
        assert!(rectangle(bad).is_err())
    }
    for bad in [" =1+2", "-1+2", "+1", "@test", "a\tb"] {
        assert!(!valid_value(bad))
    }
    assert!(valid_value("-12.50"));
}

#[test]
fn rc4_identical_display_is_not_cell_identity(){
    let stamp=|formula,content|Readback{display:"1.00".into(),formula,content};
    assert!(stamp(false,3)!=stamp(true,3));
    assert!(stamp(true,3)!=stamp(true,4));
}
