//! Short input critical sections. Never hold a lease for inference or idle waits.
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Barrier {
    closing: AtomicBool,
    in_flight: AtomicUsize,
}
pub static INPUT: Barrier = Barrier {
    closing: AtomicBool::new(false),
    in_flight: AtomicUsize::new(0),
};
pub struct Lease<'a>(
    &'a Barrier,
    #[cfg(windows)]
    #[allow(dead_code)]
    Option<crate::input_desktop::Permit>,
);
#[cfg(windows)]
pub use crate::input_desktop::{acknowledge, latch, pending};
#[cfg(not(windows))]
pub fn pending() -> bool {
    false
}
#[cfg(windows)]
pub fn guarded_chord<T>(
    events: &[T],
    held: bool,
    send: impl FnMut(&[T]) -> usize,
) -> Result<(), ShortWrite> {
    let result = chord(events, held, send);
    if result.as_ref().is_err_and(|e| e.pending != 0) {
        latch()
    }
    result
}
#[cfg(windows)]
pub fn release(mut send: impl FnMut() -> bool) -> bool {
    if send() || send() {
        return true;
    }
    latch();
    false
}
impl Drop for Lease<'_> {
    fn drop(&mut self) {
        self.0.in_flight.fetch_sub(1, SeqCst);
    }
}
impl Barrier {
    pub fn closing(&self) -> bool {
        self.closing.load(SeqCst)
    }
    pub fn enter(&self) -> Option<Lease<'_>> {
        self.in_flight.fetch_add(1, SeqCst);
        let mut lease = Lease(
            self,
            #[cfg(windows)]
            None,
        );
        if self.closing() {
            return None;
        }
        #[cfg(windows)]
        if std::ptr::eq(self, &INPUT) {
            lease.1 = Some(crate::input_desktop::take()?);
        }
        Some(lease)
    }
    pub fn close(&self) {
        self.closing.store(true, SeqCst);
    }
    pub fn drain(&self, limit: Duration) -> bool {
        let start = Instant::now();
        while self.in_flight.load(SeqCst) != 0 {
            if start.elapsed() >= limit {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        true
    }
}

#[derive(Debug, PartialEq)]
pub struct ShortWrite {
    pub inserted: usize,
    pub pending: usize,
}
// With down A,B,C then up C,B,A, any unmatched downs are a prefix of A,B,C.
// The matching releases are always a suffix. Never replay a down on failure.
pub fn chord<T>(
    events: &[T],
    held: bool,
    mut send: impl FnMut(&[T]) -> usize,
) -> Result<(), ShortWrite> {
    if held || events.is_empty() || events.len() % 2 != 0 {
        return Err(ShortWrite {
            inserted: 0,
            pending: 0,
        });
    }
    let inserted = send(events).min(events.len());
    if inserted == events.len() {
        return Ok(());
    }
    let mut pending = inserted.min(events.len() - inserted);
    for _ in 0..2 {
        if pending == 0 {
            break;
        }
        pending = pending.saturating_sub(send(&events[events.len() - pending..]));
    }
    Err(ShortWrite { inserted, pending })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_prefix_releases_only_owned_keys() {
        let keys = [1, 2, 3, -3, -2, -1];
        for n in 0..=6 {
            let mut calls = vec![];
            let result = chord(&keys, false, |part| {
                calls.push(part.to_vec());
                if calls.len() == 1 {
                    n
                } else {
                    part.len()
                }
            });
            assert_eq!(calls[0], keys);
            assert_eq!(result.is_ok(), n == 6);
            let m = n.min(6 - n);
            if m > 0 {
                assert_eq!(calls[1], keys[6 - m..]);
            }
            assert_eq!(calls.len(), 1 + usize::from(m > 0));
        }
        assert!(chord(&keys, true, |_| panic!("user holds modifier")).is_err());
    }
    #[test]
    fn two_failed_releases_stop_without_replay() {
        let mut calls = vec![];
        let result = chord(&[1, 2, -2, -1], false, |part| {
            calls.push(part.to_vec());
            if calls.len() == 1 {
                3
            } else {
                0
            }
        });
        assert_eq!(
            result,
            Err(ShortWrite {
                inserted: 3,
                pending: 1
            })
        );
        assert_eq!(&calls[1..], &[vec![-1], vec![-1]]);
        let mut writes = [2, 1, 1].into_iter();
        let mut last = vec![];
        let short = chord(&[1, 2, -2, -1], false, |part| {
            last = part.to_vec();
            writes.next().unwrap()
        })
        .unwrap_err();
        assert_eq!((short.pending, last), (0, vec![-1]));
    }
    #[test]
    fn closing_blocks_new_input_and_drains_current_release() {
        let fence = Barrier::default();
        let active = fence.enter().unwrap();
        fence.close();
        assert!(fence.enter().is_none());
        assert!(!fence.drain(Duration::ZERO));
        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| fence.drain(Duration::from_millis(500)));
            std::thread::sleep(Duration::from_millis(10));
            drop(active);
            assert!(waiter.join().unwrap());
        });
    }
}
