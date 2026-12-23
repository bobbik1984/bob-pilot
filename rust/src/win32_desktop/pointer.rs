//! One return point for a contiguous physical operation. Never keep it while
//! waiting for a model, a later MCP request, or a human to resume.
use super::{input_tick, wait_for_user_idle, KillSwitch, LAST_AGENT_INPUT_TICK};
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::{
    Foundation::{POINT, RECT},
    Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL},
    UI::WindowsAndMessaging::{GetClipCursor, SetCursorPos},
};

type Pixel = (i32, i32);

struct Trail {
    origin: Pixel,
    monitor: isize,
    last: Pixel,
    tick: u32,
}

impl Trail {
    fn owned(&self, position: Option<Pixel>, tick: Option<u32>, agent: u32) -> bool {
        position == Some(self.last)
            && tick.is_some_and(|n| n == self.tick || (agent != 0 && n == agent))
    }

    fn reachable(&self, monitor: isize, clip: RECT) -> bool {
        self.monitor != 0 && self.monitor == monitor
            && (clip.left..clip.right).contains(&self.origin.0)
            && (clip.top..clip.bottom).contains(&self.origin.1)
    }
}

fn monitor((x, y): Pixel) -> isize {
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) as isize }
}

pub(super) struct Handoff<'a> {
    ks: &'a KillSwitch,
    cancel: Option<&'a AtomicBool>,
    trail: Option<Trail>,
    relinquished: bool,
}

impl<'a> Handoff<'a> {
    pub(super) fn new(ks: &'a KillSwitch, cancel: Option<&'a AtomicBool>) -> Self {
        Self { ks, cancel, trail: None, relinquished: false }
    }

    pub(super) fn relinquish(&mut self) {
        self.relinquished = true;
    }

    pub(super) fn jump(&mut self, from: Pixel, to: Pixel) -> Result<(), &'static str> {
        let tick = input_tick().ok_or("input_failed")?;
        let here = crate::guidance::pointer().ok();
        if self.relinquished || here != Some(from) || self.trail.as_ref().is_some_and(|t| {
            !t.owned(here, Some(tick), LAST_AGENT_INPUT_TICK.load(Ordering::Acquire))
        }) {
            self.relinquish();
            return Err("human_takeover");
        }
        if from == to { return Ok(()); }
        let trail = self.trail.get_or_insert_with(|| Trail {
            origin: from, monitor: monitor(from), last: from, tick,
        });
        if trail.monitor == 0 || monitor(to) == 0 || unsafe { SetCursorPos(to.0, to.1) } == 0 {
            return Err("input_failed");
        }
        trail.last = to;
        Ok(())
    }
}

impl Drop for Handoff<'_> {
    fn drop(&mut self) {
        let Some(t) = self.trail.take() else { return };
        if self.relinquished || t.origin == t.last || std::thread::panicking() { return; }
        let Some(_lease) = crate::input_guard::INPUT.enter() else { return };
        // A click may legitimately change the foreground. Moving back has no
        // click or activation and must never override user input or a stop.
        if wait_for_user_idle(self.ks, self.cancel, 0).is_err() { return; }
        let mut clip: RECT = unsafe { std::mem::zeroed() };
        if unsafe { GetClipCursor(&mut clip) } == 0 || !t.reachable(monitor(t.origin), clip) {
            return;
        }
        if t.owned(crate::guidance::pointer().ok(), input_tick(), LAST_AGENT_INPUT_TICK.load(Ordering::Acquire)) {
            unsafe { SetCursorPos(t.origin.0, t.origin.1); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_pixel_or_a_new_human_event_revokes_return() {
        let t = Trail { origin: (-202, 22), monitor: 7, last: (12, 48), tick: 100 };
        assert!(t.owned(Some(t.last), Some(100), 0));
        assert!(t.owned(Some(t.last), Some(107), 107));
        assert!(!t.owned(Some((13, 48)), Some(107), 107));
        assert!(!t.owned(Some(t.last), Some(108), 107));
        assert!(!t.owned(None, Some(100), 0));
        assert!(!t.owned(Some(t.last), None, 0));
        let mut clip = RECT { left:-1920, top:0, right:1920, bottom:1080 };
        assert!(t.reachable(7, clip));
        assert!(!t.reachable(0, clip));
        assert!(!t.reachable(8, clip));
        clip.left = 0;
        assert!(!t.reachable(7, clip));
    }
}
