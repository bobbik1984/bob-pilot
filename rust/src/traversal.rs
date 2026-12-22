//! Task-local coverage of list rows. Never persist titles, bodies, or pixels.
use crate::hitl::hash;
use serde_json::{json, Value};
use std::collections::HashSet;
const LIMIT: usize = 4096;
#[derive(Default)]
pub struct Scan {
    scope: Option<u64>,
    initial: Option<HashSet<u64>>,
    seen: HashSet<u64>,
    added: HashSet<u64>,
    weak: bool,
    stalled: usize,
    pages: usize,
    stopped: bool,
    pub summary: Value,
}
pub struct Row {
    pub key: u64,
    pub strong: bool,
    pub control: Value,
}
impl Scan {
    pub fn active(&self) -> bool {
        self.scope.is_some() && !self.stopped
    }
    pub fn observe(
        &mut self,
        mode: &str,
        scope: u64,
        inventory: Option<Vec<u64>>,
        rows: Vec<Row>,
        end: bool,
    ) -> Value {
        if mode == "start" {
            *self = Self {
                scope: Some(scope),
                ..Default::default()
            };
            if let Some(keys) = inventory {
                let count = keys.len();
                let ids = keys.into_iter().collect::<HashSet<_>>();
                if ids.len() == count && count <= LIMIT && !ids.contains(&0) {
                    self.initial = Some(ids)
                } else {
                    self.weak = true
                }
            }
        } else if mode != "continue" || self.scope != Some(scope) || self.stopped {
            self.stopped = true;
            self.summary=Value::Null;
            return json!({"complete":false,"reason":"rescan_required","can_advance":false});
        }
        let mut distinct = HashSet::new();
        let mut ambiguous = HashSet::new();
        for r in &rows {
            if !distinct.insert(r.key) {
                ambiguous.insert(r.key);
            }
        }
        let mut page = Vec::new();
        let before = self.seen.len();
        for r in rows {
            if self.seen.len() + self.added.len() >= LIMIT {
                self.stopped = true;
                break;
            }
            let (status, control) = if !r.strong || r.key == 0 || ambiguous.contains(&r.key) {
                self.weak = true;
                ("ambiguous", Value::Null)
            } else if self
                .initial
                .as_ref()
                .is_some_and(|ids| !ids.contains(&r.key))
            {
                self.added.insert(r.key);
                ("added", Value::Null)
            } else if self.seen.insert(r.key) {
                ("new", r.control)
            } else {
                ("seen", r.control)
            };
            page.push(json!({"id":format!("{:016x}",hash((scope,r.key))),"state":status,"control":control}));
        }
        self.pages += 1;
        let progress = self.seen.len() - before;
        self.stalled = if progress == 0 { self.stalled + 1 } else { 0 };
        let total = self.initial.as_ref().map(HashSet::len);
        let n = self.seen.len();
        let complete = !self.weak && total == Some(n) && end && !self.stopped;
        let reason = if complete {
            "inventory_verified"
        } else if self.pages >= 60 || self.stopped {
            "budget"
        } else if self.stalled >= 2 {
            "no_progress"
        } else if self.weak {
            "ambiguous_identity"
        } else if end && total.is_some() {
            "gap"
        } else if total.is_none() {
            "unknown_total"
        } else {
            "in_progress"
        };
        self.stopped = matches!(
            reason,
            "budget" | "no_progress" | "gap" | "ambiguous_identity"
        );
        self.summary = json!({"evidence":"list_rows_only","page":self.pages,"planned":total,"verified":n,
            "not_started":total.map(|t|t-n),"protected":0,"uncertain":0,"failed":0,"dispatched":0,
            "added":self.added.len(),"new":progress,"complete":complete,"reason":reason,
            "can_advance":!complete&&!self.stopped,"next":if complete{"review_evidence"}else if self.stopped{"relocate"}else{"read_next_page"}});
        let mut v = self.summary.clone();
        v["rows"] = json!(page);
        v
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn rows(r: impl IntoIterator<Item = u64>) -> Vec<Row> {
        r.into_iter()
            .map(|key| Row {
                key,
                strong: true,
                control: Value::Null,
            })
            .collect()
    }
    #[test]
    fn overlap_reorder_and_additions() {
        let mut s = Scan::default();
        s.observe("start", 1, Some((1..=30).collect()), rows(1..=6), false);
        s.observe("continue", 1, None, rows([5, 6, 8, 7, 31, 32]), false);
        for i in (7..=23).step_by(4) {
            s.observe("continue", 1, None, rows(i..i + 6), false);
        }
        let v = s.observe("continue", 1, None, rows(25..=30), true);
        assert!(v["complete"] == true && v["verified"] == 30 && v["added"] == 2);
        assert_eq!(
            s.observe("continue", 2, None, rows([1]), false)["reason"],
            "rescan_required"
        );
    }
    #[test]
    fn bounded_incomplete_and_ambiguous() {
        let mut s = Scan::default();
        assert_eq!(
            s.observe("start", 1, Some(vec![1, 2]), rows([1]), true)["not_started"],
            1
        );
        s.observe("start", 2, None, rows([1]), false);
        for _ in 0..2 {
            s.observe("continue", 2, None, rows([1]), true);
        }
        assert_eq!(s.summary["reason"], "no_progress");
        assert_eq!(
            s.observe("start", 1, None, rows([1, 1]), false)["verified"],
            0
        );
        assert_eq!(
            s.observe("start", 1, Some(vec![]), rows([]), true)["complete"],
            true
        );
    }
}
