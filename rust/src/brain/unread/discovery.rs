//! A list sweep is scoped to one approved window. Never use a body scroll to explore a list.
use super::*;

#[derive(Default)]
pub(super) struct Sweep {
    pub moves: u8,
    last: Option<(i64, Vec<(u32, u64)>)>,
    visited: Vec<(i64, Vec<(u32, u64)>)>,
    stopped: [bool; 2],
    gap: bool,
}
type Rect = [u32; 4];
fn inside([x, y, r, b]: Rect, i: u32, j: u32) -> bool {
    (x..r).contains(&i) && (y..b).contains(&j)
}
fn signature(p: &evidence::Layout, rect: Rect) -> Vec<(u32, u64)> {
    let mut rows: Vec<_> = p
        .lines
        .iter()
        .filter(|(x, y, s)| inside(rect, *x, *y) && s.chars().count() >= 3)
        .map(|(_, y, s)| (*y, crate::hitl::hash(s)))
        .collect();
    rows.sort_unstable();
    rows.dedup_by(|a, b| a.0.abs_diff(b.0) < 14);
    rows.truncate(40);
    rows
}
fn same_view(a: &[(u32, u64)], b: &[(u32, u64)]) -> bool {
    let common = a
        .iter()
        .filter(|(y, h)| b.iter().any(|(j, k)| h == k && y.abs_diff(*j) < 8))
        .count();
    common >= 3 && common * 2 >= a.len().max(b.len())
}
impl Sweep {
    pub fn observe(&mut self, page: &evidence::Layout, rect: Rect) {
        let Some((d, old)) = self.last.take() else {
            return;
        };
        let now = signature(page, rect);
        if now.len() < 3
            || same_view(&old, &now)
            || self
                .visited
                .iter()
                .any(|(dir, v)| *dir == d && same_view(v, &now))
        {
            self.stopped[(d > 0) as usize] = true;
        }
        if !old.iter().any(|(_, a)| now.iter().any(|(_, b)| a == b)) {
            self.gap = true;
        }
        self.visited.push((d, old));
    }
}
impl Plan {
    pub fn scope_valid(&self) -> bool {
        let n = self.threads.iter().map(|r| r.unread).sum::<u32>();
        if let Some(total) = self.expected_total {
            if self.continue_open || !(1..=9999).contains(&total) || n > total {
                return false;
            }
        }
        match self.list_region {
            None => !self.threads.is_empty(),
            Some(rect @ [l, t, r, b]) => {
                self.expected_total.is_some()
                    && l < r
                    && r <= 500
                    && (95..=400).contains(&(r - l))
                    && t < b
                    && b <= 1000
                    && b - t >= 280
                    && self
                        .threads
                        .iter()
                        .all(|row| inside(rect, row.x_norm as u32, row.y_norm as u32))
            }
        }
    }
}
impl Visit {
    fn registered(&self) -> u32 {
        self.plan.threads.iter().map(|r| r.unread).sum()
    }
    pub fn missing(&self) -> u32 {
        self.plan
            .expected_total
            .unwrap_or_default()
            .saturating_sub(self.registered())
    }
    pub fn discovery(&self) -> bool {
        self.plan.list_region.is_some() && self.missing() > 0
    }
    pub fn list_hint(&self) -> &'static str {
        match self.sweep.stopped {
            [true,true] => "Both directions exhausted. Report missing rows. Do not scroll again.",
            [true,false] => "Up stopped. For remaining rows use area=list dy=120 down.",
            [false,true] => "Down stopped. For remaining rows use area=list dy=-120 up.",
            _ if self.sweep.gap => "No overlap on a previous step. Use area=list one notch (-120 up, 120 down). Recheck skipped rows.",
            _ => "Choose direction from visible evidence: area=list dy=-120 up toward earlier rows or dy=120 down toward later rows. On resuming mid-list check above too.",
        }
    }
    pub fn scope(&self) -> Value {
        let verified = self
            .plan
            .threads
            .iter()
            .zip(&self.seen)
            .filter(|(_, v)| **v)
            .map(|(r, _)| r.unread)
            .sum::<u32>();
        let bound = self
            .anchors
            .iter()
            .zip(&self.plan.threads)
            .filter(|(a, _)| a.is_some())
            .map(|(_, r)| r.unread)
            .sum::<u32>();
        json!({"entry_total":self.plan.expected_total,"registered_messages":self.registered(),"bound_messages":bound,
            "unbound_messages":self.registered().saturating_sub(bound),"verified_messages":verified,"unlocated":self.plan.expected_total.map(|_|self.missing()),"list_moves":self.sweep.moves,
            "stop_up":self.sweep.stopped[0],"stop_down":self.sweep.stopped[1],"list_gap":self.sweep.gap})
    }
    pub fn list_allowed(&self, args: &Value) -> bool {
        let Some(rect) = self.plan.list_region else {
            return false;
        };
        let Some(d) = args["dy"].as_i64() else {
            return false;
        };
        self.discovery()
            && self.fresh
            && self.pending.is_none()
            && self.sweep.moves < 12
            && !self.sweep.stopped[(d > 0) as usize]
            && self.sweep.last.is_none()
            && d != 0
            && d.unsigned_abs() <= 1200
            && args["previous"].is_null()
            && args["cooperative"].is_null()
            && reading::pages(args) == Some(1)
            && self
                .page
                .as_ref()
                .is_some_and(|p| signature(p, rect).len() >= 3)
    }
    pub fn list_point(&self, args: &mut Value) {
        if let Some([l, t, r, b]) = self.plan.list_region {
            args["x_norm"] = json!((l + r) / 2);
            args["y_norm"] = json!((t + b) / 2);
            let limit = if self.sweep.gap { 120 } else { 240 };
            args["dy"] = json!(args["dy"].as_i64().unwrap_or_default().clamp(-limit, limit));
        }
    }
    pub fn moved_list(&mut self, args: &Value) {
        if let (Some(p), Some(rect)) = (&self.page, self.plan.list_region) {
            self.sweep.moves += 1;
            self.sweep.last = Some((
                args["dy"].as_i64().unwrap_or_default().signum(),
                signature(p, rect),
            ));
        }
    }
    #[cfg(windows)]
    pub fn live_list(&self, args: &Value, gate: &ActionGate) -> bool {
        let (Some(rect), Some(page)) = (self.plan.list_region, self.page.as_ref()) else {
            return false;
        };
        self.list_allowed(args)
            && current(&self.window, gate)
            && Self::local_image(&self.window, gate, 0)
                .is_some_and(|p| same_view(&signature(page, rect), &signature(&p, rect)))
            && current(&self.window, gate)
    }
    pub fn register(&mut self, args: &Value) -> Value {
        let invalid = json!({"ok":false,"status":"scope_recheck","scope":self.scope()});
        let Some(rect) = self.plan.list_region else {
            return invalid;
        };
        if !self.fresh
            || self.pending.is_some()
            || !self.discovery()
            || args.as_object().is_none_or(|o| o.len() != 2)
        {
            return invalid;
        }
        let Some(more) = Plan::parse(args, &self.window) else {
            return invalid;
        };
        let Some(page) = self.page.as_ref() else {
            return invalid;
        };
        let mut added = vec![];
        for row in more.threads {
            let x = row.x_norm as u32;
            let y = row.y_norm as u32;
            let key = evidence::key(&row.label);
            if self.plan.threads.len() >= 64
                || row.unread > self.missing()
                || key.chars().count() < 2
                || !inside(rect, x, y)
                || self
                    .plan
                    .threads
                    .iter()
                    .any(|r| evidence::key(&r.label) == key)
            {
                continue;
            }
            let mark = page.pin(x, y);
            if mark.is_some() && self.marks.contains(&mark) {
                continue;
            }
            let Some((a, b)) = page.bind_label(&row.label, x,mark) else {
                continue;
            };
            if b.abs_diff(y) > 35
                || !inside(rect, a, b)
                || self.plan.threads.iter().any(|r| {
                    page.locate(&r.label, r.x_norm as u32)
                        .is_some_and(|(_, j)| j.abs_diff(b) < 20)
                })
            {
                continue;
            }
            self.plan.threads.push(row);
            self.marks.push(mark);
            self.anchors.push(Some((a, b)));
            self.coverage.push(Default::default());
            self.alternate.push(Default::default());
            self.seen.push(false);
            added.push(self.seen.len());
        }
        json!({"ok":!added.is_empty(),"new_indices":added,"scope":self.scope(),"bound_indices":self.ready(),
            "next_action":"Use new indices for confirmed visible rows only. No duplicate, out-of-scope or unmatched row can be added."})
    }
}
