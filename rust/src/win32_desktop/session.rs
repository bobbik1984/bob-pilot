//! Foreground dispatch only. A failed lock probe never grants input permission.
use windows_sys::Win32::System::RemoteDesktop::*;

fn flag(level: u32, flags: i32) -> Option<bool> {
    if level != 1 {
        return None;
    }
    match flags as u32 {
        WTS_SESSIONSTATE_LOCK => Some(true),
        WTS_SESSIONSTATE_UNLOCK => Some(false),
        _ => None,
    }
}

pub(super) fn locked() -> bool {
    let mut buffer = std::ptr::null_mut();
    let mut size = 0;
    // Only the lock flag is inspected. Never export names or the reply buffer.
    unsafe {
        if WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buffer,
            &mut size,
        ) == 0
            || buffer.is_null()
        {
            return false;
        }
        let result = if size as usize >= std::mem::size_of::<WTSINFOEXW>() {
            let info = buffer.cast::<WTSINFOEXW>();
            let level = std::ptr::addr_of!((*info).Level).read_unaligned();
            level == 1
                && flag(
                    level,
                    std::ptr::addr_of!((*info).Data.WTSInfoExLevel1.SessionFlags).read_unaligned(),
                ) == Some(true)
        } else {
            false
        };
        WTSFreeMemory(buffer.cast());
        result
    }
}

#[test]
fn lock_signal_does_not_conflate_unknown_state_with_takeover() {
    assert_eq!(flag(1, 0), Some(true));
    assert_eq!(flag(1, 1), Some(false));
    assert_eq!(flag(1, -1), None);
    assert_eq!(flag(0, 0), None);
    assert!(crate::hitl::paused("session_locked"));
    assert_eq!(
        crate::hitl::reject("session_locked")["execution_status"],
        "not_executed"
    );
}
