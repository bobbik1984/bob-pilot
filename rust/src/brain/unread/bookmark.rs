//! A resume hint contains neither permission nor a replayable action.
//! Only a new local title and two matching lines can link a prior view.
use super::*;
use crate::{hitl::hash, local_seal::transform, state::now_unix_secs};
use std::path::Path;

const FILE: &str = "reading-position.dpapi";
#[derive(serde::Serialize, serde::Deserialize)]
struct Position {
    at: u64,
    scope: u64,
    lines: Vec<u64>,
    views: usize,
    fragments: usize,
    direction: i64,
}
impl Position {
    fn matches(&self, now: &Self) -> bool {
        self.scope == now.scope
            && now.at.checked_sub(self.at).is_some_and(|age| age < 7200)
            && self
                .lines
                .iter()
                .filter(|k| now.lines.contains(k))
                .take(2)
                .count()
                == 2
    }
    fn load(root: &Path) -> Option<Self> {
        let file = root.join(FILE);
        if std::fs::metadata(&file).ok()?.len() > 32768 {
            return None;
        }
        let mut encrypted = std::fs::read(file).ok()?;
        let data = transform(&mut encrypted, false).ok()?;
        serde_json::from_slice(&data).ok()
    }
    fn save(&self, root: &Path) -> Option<()> {
        let mut data = serde_json::to_vec(self).ok()?;
        let cipher = transform(&mut data, true).ok()?;
        let path = root.join(FILE);
        let tmp = root.join(format!(".reading-{}.tmp", std::process::id()));
        std::fs::write(&tmp, cipher).ok()?;
        if std::fs::rename(&tmp, path).is_err() {
            let _ = std::fs::remove_file(tmp);
            return None;
        }
        Some(())
    }
}

impl Visit {
    pub(in crate::brain) fn bookmark(&mut self, root: &Path) -> Option<Value> {
        let i = self.pending?;
        if !self.fresh {
            return None;
        }
        let body = self.active_body()?;
        let row = &self.plan.threads[i];
        let c = &self.coverage[i];
        let mut lines: Vec<_> = body
            .iter()
            .filter(|s| {
                s.chars().count() >= 6
                    && s.chars().any(char::is_alphabetic)
                    && body.iter().filter(|v| v == s).count() == 1
            })
            .take(128)
            .map(hash)
            .collect();
        lines.sort_unstable();
        lines.dedup();
        if lines.len() < 2 {
            return None;
        }
        let position = Position {
            at: now_unix_secs() as u64,
            scope: hash((
                crate::observation::pin(self.window.hwnd as i64)?,
                &self.window.process_name,
                &self.window.title,
                evidence::key(&row.label),
                row.unread,
            )),
            lines,
            views: c.pages.progress()["pages"].as_u64()? as usize,
            fragments: c.anchors.len(),
            direction: c.pages.direction,
        };
        let previous = if self.plan.continue_open && !self.checked_position {
            self.checked_position = true;
            Position::load(root).filter(|p|p.matches(&position)).map(|p|json!({
                "prior_views":p.views,"prior_fragments":p.fragments,"prior_direction":p.direction,
                "hint":"Previous position overlaps. Recheck the boundary. Counts are not additive. Never replay input."}))
        } else {
            None
        };
        position.save(root);
        previous
    }
}
#[test]
fn requires_same_instance_recent_and_overlap() {
    let make = |at, scope, lines| Position {
        at,
        scope,
        lines,
        views: 2,
        fragments: 1,
        direction: 1,
    };
    let p = make(1, 42, vec![1, 2, 3]);
    assert!(p.matches(&make(3, 42, vec![3, 2, 4])));
    assert!(!p.matches(&make(3, 42, vec![3, 4])));
    assert!(!p.matches(&make(3, 41, vec![1, 2, 3])));
    assert!(!p.matches(&make(7201, 42, vec![1, 2, 3])));
    let tmp = tempfile::tempdir().unwrap();
    assert!(p.save(tmp.path()).is_some());
    assert!(Position::load(tmp.path()).unwrap().matches(&p));
    std::fs::write(tmp.path().join(FILE), b"corrupt").unwrap();
    assert!(Position::load(tmp.path()).is_none());
}
