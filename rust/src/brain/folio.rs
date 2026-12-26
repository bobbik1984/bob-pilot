//! Shared read receipts. No input, executable coordinates, saved pixels or model calls.
use super::evidence::{key, Coverage, Layout};
use crate::hitl::hash;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub(super) fn check(
    primary: &mut Coverage,
    second: &mut Coverage,
    lines: Option<Vec<String>>,
    panel: Option<&Vec<String>>,
    quotes: &[Value],
    expected: u32,
) -> bool {
    second.opened = primary.opened;
    second.matched = lines.is_some() && panel.is_some();
    primary.matched = lines.is_some();
    if let Some(lines) = lines {
        if let Some(panel) = panel {
            primary.short_lines(&lines, panel, quotes, expected);
            second.short_lines(&lines, panel, quotes, expected);
        }
        if primary.pages.empty() {
            primary.pages.observe(lines)
        }
        primary.corroborate(second, quotes, expected);
        second.corroborate(primary, quotes, expected);
    }
    primary.done(expected)
        || (second.done(expected)
            && primary.pages.progress()["continuous"] == true
            && second.pages.progress()["pages"] == primary.pages.progress()["pages"])
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Entry {
    id: u64,
    expected: u32,
    opened: bool,
    matched: bool,
    fragments: usize,
    continuous: bool,
    verified: bool,
}
impl Entry {
    pub fn new(id: u64, expected: u32, c: &Coverage, a: &Coverage, verified: bool) -> Self {
        Self {
            id,
            expected,
            opened: c.opened,
            matched: c.matched,
            fragments: c.anchors.len().max(a.anchors.len()),
            continuous: c.pages.progress()["continuous"] == true,
            verified,
        }
    }
    pub fn blocked(&self) -> bool {
        self.opened
    }
    fn state(&self) -> &'static str {
        if self.verified {
            "evidence_matched"
        } else if !self.opened {
            "unopened"
        } else if !self.matched {
            "title_unverified"
        } else if !self.continuous {
            "page_gap"
        } else if self.fragments == self.expected as usize {
            "check_boundary"
        } else {
            "missing_evidence"
        }
    }
}
pub(super) fn receipt(rows: &[Entry]) -> Value {
    let mut missing = vec![];
    let mut verified = 0;
    let items: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            if !r.verified {
                missing.push(i + 1)
            } else {
                verified += r.expected
            }
            json!({"index":i+1,"state":r.state(),"expected":r.expected,"anchors":r.fragments})
        })
        .collect();
    json!({"items":items,"needs_review":missing,"matched_units":verified})
}

// Resume is a negative filter only: a prior dispatch can prevent a replay,
// never mark today's task complete or grant control. One file per channel.
#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    at: u64,
    scope: u64,
    rows: Vec<Entry>,
}
pub(super) struct Journal {
    path: PathBuf,
    scope: u64,
    prior: Vec<Entry>,
}
impl Journal {
    pub fn open(root: &Path, scope: u64, host: bool, resume: bool) -> Self {
        let path = root.join(if host {
            "host-reading.dpapi"
        } else {
            "task-reading.dpapi"
        });
        let prior = if resume {
            Self::load(&path, scope).unwrap_or_default()
        } else {
            vec![]
        };
        Self { path, scope, prior }
    }
    fn load(path: &Path, scope: u64) -> Option<Vec<Entry>> {
        if path.metadata().ok()?.len() > 65536 {
            return None;
        }
        let mut buf = std::fs::read(path).ok()?;
        let data = crate::local_seal::transform(&mut buf, false).ok()?;
        let saved: Saved = serde_json::from_slice(&data).ok()?;
        (scope == saved.scope
            && (crate::state::now_unix_secs() as u64).checked_sub(saved.at)? < 7200
            && saved.rows.len() <= 64)
            .then_some(saved.rows)
    }
    pub fn prior(&self, id: u64) -> Option<&Entry> {
        self.prior.iter().find(|e| e.id == id)
    }
    pub fn save(&self, mut rows: Vec<Entry>) -> Option<()> {
        for r in &mut rows {
            if !r.opened {
                if let Some(p) = self.prior(r.id) {
                    *r = p.clone()
                }
            }
        }
        for old in &self.prior {
            if rows.len() < 64 && old.opened && !rows.iter().any(|r| r.id == old.id) {
                rows.push(old.clone())
            }
        }
        let saved = Saved {
            at: crate::state::now_unix_secs() as u64,
            scope: self.scope,
            rows,
        };
        let mut bytes = serde_json::to_vec(&saved).ok()?;
        let cipher = crate::local_seal::transform(&mut bytes, true).ok()?;
        let temp = self
            .path
            .with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&temp, cipher).ok()?;
        if std::fs::rename(&temp, &self.path).is_err() {
            let _ = std::fs::remove_file(temp);
            return None;
        }
        Some(())
    }
}

pub(crate) fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,
    "description":"Optional local reading check. Use one batch id and ordered manifest for a list/detail window. Index is 1-based. Supply short unique non-sensitive body quotes. boundary=true only after checking item boundaries and no clipped/image gaps. delta returns changed pixels only. Resume hints confer no authority.",
    "required":["batch","items","index","column"],"properties":{
     "batch":{"type":"string","maxLength":64},"column":{"type":"integer","minimum":0,"maximum":500,"description":"List column x in whole-window 0..1000 coordinates."},
     "items":{"type":"array","minItems":1,"maxItems":64,"items":{"type":"object","additionalProperties":false,"required":["label","expected"],"properties":{"label":{"type":"string","maxLength":100},"expected":{"type":"integer","minimum":1,"maximum":9999}}}},
     "index":{"type":"integer","minimum":1,"maximum":64},"quotes":{"type":"array","items":{"type":"string","maxLength":80},"maxItems":64},
     "boundary":{"type":"boolean"},"delta":{"type":"boolean"},"resume":{"type":"boolean"}
    }})
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    label: String,
    expected: u32,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    batch: String,
    items: Vec<Item>,
    index: usize,
    column: u32,
    #[serde(default)]
    quotes: Vec<String>,
    #[serde(default)]
    boundary: bool,
    #[serde(default)]
    delta: bool,
    #[serde(default)]
    resume: bool,
}
impl Request {
    fn parse(v: &Value) -> Option<Self> {
        let r: Self = serde_json::from_value(v.clone()).ok()?;
        let mut names = std::collections::HashSet::new();
        if !(1..=64).contains(&r.items.len())
            || !(1..=r.items.len()).contains(&r.index)
            || r.column > 500
            || r.batch.trim().is_empty()
            || r.batch.len() > 64
            || r.quotes.len() > 64
            || r.quotes.iter().any(|q| q.chars().count() > 80)
            || r.items.iter().any(|i| {
                !(1..=9999).contains(&i.expected)
                    || i.label.chars().count() > 100
                    || key(&i.label).chars().count() < 2
                    || !names.insert(key(&i.label))
            })
        {
            return None;
        }
        Some(r)
    }
    fn id(&self, window: u64) -> u64 {
        hash((
            window,
            &self.batch,
            self.column,
            self.items
                .iter()
                .map(|i| (&i.label, i.expected))
                .collect::<Vec<_>>(),
        ))
    }
}
#[derive(Default)]
struct Record {
    a: Coverage,
    b: Coverage,
    ok: bool,
}
struct Session {
    key: u64,
    records: Vec<Record>,
    frames: crate::frames::FrameCache,
    last_layout: Option<(usize, Vec<u8>, Layout)>,
    journal: Journal,
    last: u64,
}
impl Session {
    fn observe(&mut self, r: &Request, page: &Layout) -> Value {
        let i = r.index - 1;
        let item = &r.items[i];
        let v = &mut self.records[i];
        let body = page.body(&item.label, r.column);
        if let Some(lines) = &body {
            v.a.opened = true;
            v.a.pages.observe(lines.clone());
            if let Some(lines) = &page.alternate {
                v.b.pages.observe(lines.clone())
            }
        }
        let quotes: Vec<_> = r.quotes.iter().cloned().map(Value::String).collect();
        v.ok = check(
            &mut v.a,
            &mut v.b,
            body,
            page.alternate.as_ref(),
            &quotes,
            item.expected,
        ) && r.boundary;
        let rows: Vec<_> = self
            .records
            .iter()
            .zip(&r.items)
            .map(|(v, item)| Entry::new(hash(&item.label), item.expected, &v.a, &v.b, v.ok))
            .collect();
        let mut result = receipt(&rows);
        result["pages"] = self.records[i].a.pages.progress();
        result["title_matched"] = json!(self.records[i].a.matched);
        result["target"] = json!(page.bind_label(&item.label, r.column, None));
        if r.resume {
            result["prior_observed"] = json!(rows
                .iter()
                .enumerate()
                .filter_map(|(i, row)| self
                    .journal
                    .prior(row.id)
                    .filter(|p| p.blocked())
                    .map(|_| i + 1))
                .collect::<Vec<_>>());
            result["checkpoint_saved"] = json!(self.journal.save(rows).is_some());
        }
        result
    }
}
thread_local! {static SESSION:std::cell::RefCell<Option<Session>>=const{std::cell::RefCell::new(None)};}
#[cfg(windows)]
pub(crate) fn capture(
    root: &Path,
    window: u64,
    options: &Value,
    png: Vec<u8>,
) -> Option<(Value, Option<Vec<u8>>)> {
    let r = Request::parse(options)?;
    let k = r.id(window);
    let item = &r.items[r.index - 1];
    SESSION.with(|slot| {
        let mut slot = slot.borrow_mut();
        let now = crate::state::now_unix_secs() as u64;
        if slot
            .as_ref()
            .is_none_or(|v| v.key != k || !now.checked_sub(v.last).is_some_and(|t| t < 7200))
        {
            *slot = Some(Session {
                key: k,
                records: r.items.iter().map(|_| Record::default()).collect(),
                frames: Default::default(),
                last_layout: None,
                journal: Journal::open(root, k, true, r.resume),
                last: now,
            });
        }
        let session = slot.as_mut()?;
        session.last = now;
        let (page, reused) = if let Some((_, _, prior)) = session
            .last_layout
            .as_ref()
            .filter(|(i, p, _)| *i == r.index && p == &png)
        {
            (prior.clone(), true)
        } else {
            let mut page = Layout::image(&png)?;
            page.recover_heading(&png, &item.label, r.column);
            page.reread_body(&png, &item.label, r.column);
            session.last_layout =
                (png.len() <= 8 * 1024 * 1024).then(|| (r.index, png.clone(), page.clone()));
            (page, false)
        };
        let mut result = session.observe(&r, &page);
        result["ocr_reused"] = json!(reused);
        if !r.delta || result["title_matched"] != true {
            session.frames = Default::default()
        }
        match session.frames.next(Some(r.index.to_string()), png) {
            crate::frames::Frame::Same => {
                result["image"] = json!("unchanged");
                Some((result, None))
            }
            crate::frames::Frame::Image(note, data) => {
                result["image"] = json!(note);
                Some((result, Some(data)))
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::evidence::Pages;
    use super::*;
    #[test]
    fn ordered_overlap() {
        let lines = |s: &str| s.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert!(!Pages::overlap(
            &lines("other repeatedfooter"),
            &lines("new repeatedfooter")
        ));
        assert!(!Pages::overlap(
            &lines("heading text1"),
            &lines("heading text2")
        ));
        assert!(Pages::overlap(
            &lines("first 收到 复核"),
            &lines("收到 复核 last")
        ));
        assert!(!Pages::overlap(
            &lines("first 收到 复核"),
            &lines("复核 收到 last")
        ));
        assert!(!Pages::overlap(
            &lines("first repeat repeat"),
            &lines("repeat last")
        ));
    }
    #[test]
    fn body_boundary() {
        let mut c = Coverage {
            opened: true,
            matched: true,
            ..Default::default()
        };
        c.pages
            .observe(vec!["completeone".into(), "beforefriday".into()]);
        c.record_pages(&[json!("onebefore")], 1);
        assert!(c.done(1));
        c.record_pages(&[json!("complete"),json!("friday")],2);
        assert_eq!(c.anchors.len(),1);
        let mut d = Coverage {
            opened: true,
            matched: true,
            ..Default::default()
        };
        d.pages.observe(vec!["completeone".into()]);
        d.pages.observe(vec!["beforefriday".into()]);
        d.record_pages(&[json!("onebefore")], 1);
        assert!(d.anchors.is_empty());
    }
    #[test]
    fn manifest_and_gaps() {
        let mut args = json!({"batch":"demo","column":120,"index":1,"items":[{"label":"Alpha","expected":1},{"label":"Beta","expected":2}],"quotes":["deliver"]});
        let mut r = Request::parse(&args).unwrap();
        let mut s = Session {
            key: r.id(1),
            records: vec![Record::default(), Record::default()],
            frames: Default::default(),
            last_layout: None,
            journal: Journal::open(Path::new("."), 1, true, false),
            last: 0,
        };
        let l = Layout::structured(
            "<title xy=\"415,58\">Alpha</title>\n<item xy=\"420,300\">deliver this</item>",
        );
        assert_eq!(s.observe(&r, &l)["matched_units"], 0);
        r.boundary = true;
        let result = s.observe(&r, &l);
        assert_eq!(result["needs_review"], json!([2]));
        assert!(!result.to_string().contains("deliver"));
        r.index = 2;
        assert_eq!(s.observe(&r, &l)["title_matched"], false);
        assert_ne!(s.key, r.id(2));
        args["items"][1]["label"] = json!("ALPHA");
        assert!(Request::parse(&args).is_none());
    }
    #[test]
    fn sealed_resume() {
        let root = std::env::temp_dir().join(format!("bp-folio-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let j = Journal::open(&root, 4, true, false);
        j.save(vec![Entry::new(
            7,
            2,
            &Coverage {
                opened: true,
                ..Default::default()
            },
            &Coverage::default(),
            false,
        )])
        .unwrap();
        assert!(Journal::open(&root, 4, true, true)
            .prior(7)
            .unwrap()
            .blocked());
        assert!(Journal::open(&root, 4, false, true).prior(7).is_none());
        assert!(Journal::open(&root, 9, true, true).prior(7).is_none());
        assert!(Journal::open(&root, 4, true, false).prior(7).is_none());
        std::fs::write(&j.path, b"invalid").unwrap();
        assert!(Journal::open(&root, 4, true, true).prior(7).is_none());
        std::fs::remove_file(j.path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
