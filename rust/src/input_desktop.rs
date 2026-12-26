//! One reentrant OS mutex per interactive session, independent of state dirs.
//! Hold it only for an input fragment, never while waiting for the user.
use std::sync::OnceLock;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{
        CreateEventW, CreateMutexW, ReleaseMutex, ResetEvent, SetEvent, WaitForSingleObject,
    },
    UI::Input::KeyboardAndMouse::GetAsyncKeyState,
};

struct Handle(usize);
impl Handle {
    fn new(h: HANDLE) -> Option<Self> {
        (!h.is_null()).then_some(Self(h as usize))
    }
    fn raw(&self) -> HANDLE {
        self.0 as HANDLE
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.raw());
        }
    }
}
struct Gate {
    owner: Handle,
    hold: Handle,
}
pub struct Permit(&'static Gate, std::marker::PhantomData<*mut ()>);
impl Drop for Permit {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0.owner.raw());
        }
    }
}
impl Gate {
    fn open(name: &str) -> Option<Self> {
        let wide = |suffix: &str| {
            format!("Local\\BobPilot.Input.{name}.{suffix}")
                .encode_utf16()
                .chain(Some(0))
                .collect::<Vec<_>>()
        };
        unsafe {
            let owner = Handle::new(CreateMutexW(std::ptr::null(), 0, wide("writer").as_ptr()))?;
            let hold = Handle::new(CreateEventW(
                std::ptr::null(),
                1,
                0,
                wide("review").as_ptr(),
            ))?;
            Some(Self { owner, hold })
        }
    }
    fn pending(&self) -> bool {
        unsafe { WaitForSingleObject(self.hold.raw(), 0) != WAIT_TIMEOUT }
    }
    fn latch(&self) {
        unsafe {
            SetEvent(self.hold.raw());
        }
    }
    fn take(&'static self, review: bool) -> Option<Permit> {
        let rc = unsafe { WaitForSingleObject(self.owner.raw(), 0) };
        if !matches!(rc, WAIT_OBJECT_0 | WAIT_ABANDONED) {
            return None;
        }
        let lease = Permit(self, std::marker::PhantomData);
        if rc == WAIT_ABANDONED {
            self.latch();
        }
        (review || !self.pending()).then_some(lease)
    }
}
fn shared() -> Option<&'static Gate> {
    static G: OnceLock<Option<Gate>> = OnceLock::new();
    G.get_or_init(|| {
        #[cfg(test)]
        let name = format!("test-{}", std::process::id());
        #[cfg(not(test))]
        let name = String::from("v1");
        Gate::open(&name)
    })
    .as_ref()
}
pub fn take() -> Option<Permit> {
    shared()?.take(false)
}
pub fn pending() -> bool {
    shared().is_none_or(Gate::pending)
}
pub fn latch() {
    if let Some(g) = shared() {
        g.latch()
    }
}
pub fn acknowledge() -> bool {
    let Some(g) = shared() else { return false };
    let Some(_lease) = g.take(true) else {
        return false;
    };
    // Never send key-ups on recovery. Check only aggregate down/up state.
    unsafe { !(1..=254).any(|vk| GetAsyncKeyState(vk) < 0) && ResetEvent(g.hold.raw()) != 0 }
}
#[cfg(test)]
#[test]
fn another_process_cannot_write_after_cleanup_failure() {
    const CHILD: &str = "BP_TEST_PENDING_INPUT";
    if let Ok(name) = std::env::var(CHILD) {
        // Exercise production compensation with injected results in a private
        // test process. This event is separate from all live desktop sessions.
        let own = shared().unwrap();
        let first = take().unwrap();
        let mut calls = 0;
        let err = crate::input_guard::guarded_chord(&[1, -1], false, |part| {
            calls += 1;
            if calls == 1 {
                1
            } else {
                assert_eq!(part, [-1]);
                0
            }
        })
        .unwrap_err();
        assert_eq!((calls, err.pending), (3, 1));
        drop(first);
        assert!(crate::input_guard::INPUT.enter().is_none());
        assert!(pending());
        unsafe {
            ResetEvent(own.hold.raw());
        }
        let second = take().unwrap();
        let mut ups = 0;
        assert!(!crate::input_guard::release(|| {
            ups += 1;
            false
        }));
        assert_eq!(ups, 2);
        drop(second);
        assert!(pending());
        assert!(crate::input_guard::INPUT.enter().is_none());
        let other = Box::leak(Box::new(Gate::open(&name).unwrap()));
        assert!(other.pending());
        assert!(other.take(false).is_none());
        return;
    }
    let name = format!("fixture-{}", std::process::id());
    let gate = Box::leak(Box::new(Gate::open(&name).unwrap()));
    let lease = gate.take(false).unwrap();
    let mut sent = Vec::new();
    let failure = crate::input_guard::chord(&[1, -1], false, |part| {
        sent.push(part.to_vec());
        usize::from(sent.len() == 1)
    })
    .unwrap_err();
    assert_eq!(sent, [vec![1, -1], vec![-1], vec![-1]]);
    if failure.pending > 0 {
        gate.latch();
    }
    drop(lease);
    let root = tempfile::tempdir().unwrap();
    let res = std::process::Command::new(std::env::current_exe().unwrap())
        .env(CHILD, &name)
        .env("BOB_PILOT_STATE_DIR", root.path())
        .args([
            "--exact",
            "input_desktop::another_process_cannot_write_after_cleanup_failure",
        ])
        .output()
        .unwrap();
    assert!(res.status.success() && String::from_utf8_lossy(&res.stdout).contains("1 passed"));
    assert!(gate.take(false).is_none());
    unsafe {
        ResetEvent(gate.hold.raw());
    }
    assert!(gate.take(false).is_some());
}
