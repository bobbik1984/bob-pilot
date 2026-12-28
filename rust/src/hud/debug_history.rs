//! Short-lived local records. Only completed or interrupted turns reach the encrypted store.
use crate::brain::AgentReply;
use crate::recall::{now, snippet, Exchange};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, fmt::Write, sync::OnceLock};
mod vault;
const LIMIT: usize = 100;
const DAY: u64 = 86400;
const TEMP: u64 = 7200;

#[derive(Debug, Default)]
enum ReadTrace {
    Observed,
    Failed,
    Neutral,
    #[default]
    KeepWarning,
}

// Classify the typed callback once. Never parse translated UI copy, error
// messages or the model's prose to decide whether to suppress a warning.
#[derive(Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Step(String, #[serde(skip)] ReadTrace);
impl Step {
    // Neither tool arguments nor arbitrary supplier error strings belong in history.
    pub(super) fn new(name: &str, status: &str) -> Self {
        static NAMES: OnceLock<Vec<String>> = OnceLock::new();
        let names = NAMES.get_or_init(|| {
            crate::brain::agent_tools()
                .into_iter()
                .filter_map(|v| Some(v["function"]["name"].as_str()?.to_owned()))
                .collect()
        });
        let name = if matches!(
            name,
            "request_unread_review"
                | "plan_checks"
                | "verify_observation"
                | "model"
                | "result_check"
                | "focus_return"
        ) {
            name
        } else {
            names
                .iter()
                .find(|n| *n == name)
                .map(String::as_str)
                .unwrap_or("tool")
        };
        let status = match status {
            "confirmed"
            | "dispatched"
            | "partially_dispatched"
            | "unread_counts_only"
            | "unread_plan_missing"
            | "unread_plan_requested"
            | "unread_window_unverified"
            | "not_executed"
            | "failed"
            | "ok"
            | "focus_lost"
            | "session_locked"
            | "human_takeover"
            | "denied_sensitive_input"
            | "paused_user_busy"
            | "requires_human_confirm"
            | "privacy_blacklist"
            | "invalid_click_arguments"
            | "guide_requires_tutor"
            | "focus_not_confirmed"
            | "verification_required"
            | "retry_read"
            | "visual_fallback"
            | "missing_image"
            | "agent_gap"
            | "source_gap"
            | "selection_unverified"
            | "window_capture_busy"
            | "window_capture_timeout"
            | "window_capture_unavailable"
            | "window_capture_interrupted"
            | "interrupted"
            | "uia_error"
            | "uia_timeout"
            | "uia_slow_blacklisted"
            | "uia_forbidden_process"
            | "denied_browser_mode"
            | "activation_declined"
            | "focus_unverified"
            | "replay_blocked"
            | "target_changed"
            | "outside_cooperation"
            | "point_occluded"
            | "window_not_found"
            | "desktop_busy"
            | "HUMAN_EDITED"
            | "outside_review"
            | "invalid_taskbar_request"
            | "read_only_resume"
            | "anchor_unavailable"
            | "window_changed_or_minimized"
            | "denied"
            | "WAITING_FOR_HUMAN"
            | "skipped"
            | "steered" => status,
            _ => "—",
        };
        let signal = match (name, status) {
            ("model", "retry_read") | ("plan_checks", "confirmed") => ReadTrace::Neutral,
            (name, _) if !crate::brain::overview_tool(name) => ReadTrace::KeepWarning,
            ("desktop_list_windows", "confirmed" | "ok") => ReadTrace::Neutral,
            (_, "confirmed" | "ok") => ReadTrace::Observed,
            (_, "retry_read" | "visual_fallback") => ReadTrace::Neutral,
            (
                _,
                "failed"
                | "uia_error"
                | "uia_timeout"
                | "uia_slow_blacklisted"
                | "window_capture_timeout"
                | "window_capture_unavailable"
                | "window_capture_busy"
                | "window_capture_interrupted"
                | "interrupted"
                | "window_not_found"
                | "window_changed_or_minimized",
            ) => ReadTrace::Failed,
            _ => ReadTrace::KeepWarning,
        };
        Self(format!("{name} · {status}"), signal)
    }
}

#[derive(Serialize, Deserialize)]
struct Turn {
    at: u64,
    sources: Vec<String>,
    had_source: bool,
    parent: Option<u64>,
    destination: String,
    seq: u64,
    prompt: String,
    answer: String,
    #[serde(default)]
    full_answer: bool,
    #[serde(default)]
    partial_read: bool,
    diagnostic: String,
    status: String,
    steps: Vec<Step>,
    resume: bool,
}

#[derive(Default)]
pub(crate) struct History {
    data: Records,
    store: vault::Store,
}
#[derive(Default, Serialize, Deserialize)]
struct Records {
    generation: u128,
    turns: VecDeque<Turn>,
}
impl Records {
    fn prune(&mut self, time: u64) -> bool {
        let n = self.turns.len();
        self.turns.retain(|t| t.at <= time && time - t.at < 7 * DAY);
        self.turns.truncate(LIMIT);
        let mut changed = n != self.turns.len();
        for t in &mut self.turns {
            if time - t.at >= TEMP && !t.sources.is_empty() {
                t.sources.clear();
                changed = true
            }
            if time - t.at >= DAY
                && (!t.steps.is_empty()
                    || !t.diagnostic.is_empty()
                    || t.status == "anchor_unavailable")
            {
                t.steps.clear();
                t.diagnostic.clear();
                if t.status == "anchor_unavailable" {
                    t.status = "paused".into();
                }
                changed = true;
            }
        }
        changed
    }
}
impl History {
    pub(crate) fn len(&self) -> usize {
        self.data.turns.len()
    }
    pub(super) fn last_seq(&self) -> u64 {
        self.data.turns.front().map_or(0, |t| t.seq)
    }
    pub(super) fn attach(&mut self, seq: u64, ex: Exchange) {
        if let Some(t) = self.active(seq) {
            t.destination = ex.destination;
            t.had_source = !ex.sources.is_empty();
            t.sources = ex.sources;
        }
    }
    pub(super) fn prepare(
        &mut self,
        seq: u64,
        prompt: &str,
        resume: bool,
        en: bool,
    ) -> Result<Exchange, String> {
        self.refresh(true);
        let mut ex = Exchange {
            enabled: true,
            ..Default::default()
        };
        let mut parent = None;
        let text = prompt.trim().to_lowercase();
        let explicit = text
            .strip_prefix('#')
            .and_then(|s| s.split_whitespace().next()?.parse::<u64>().ok());
        let related = [
            "刚才",
            "刚刚",
            "之前那",
            "上面那",
            "上一条",
            "上一个",
            "里面提到",
            "哪几条",
            "那几个",
            "哪些需要我",
            "刚读到",
            "这些未读",
            "这些消息里",
            "上次读到",
            "按紧急程度排",
            "那几条",
            "具体说说",
            "具体内容",
            "再详细",
            "原文呢",
            "那他",
            "那她",
            "那是什么意思",
            "换算成",
            "总共多少",
            "相差多少",
            "比较一下这",
            "你提到",
            "差多少",
            "这几条",
            "那条消息",
            "前面说",
            "what about ",
            "those messages",
            "just now",
            "previous answer",
        ]
        .iter()
        .any(|k| {
            text.trim_start_matches("请")
                .trim_start_matches("帮我")
                .trim_start()
                .starts_with(k)
        });
        let action = [
            "看看",
            "看一下",
            "查看",
            "读取",
            "去查",
            "查一下",
            "现在",
            "当前",
            "最新",
            "刷新",
            "check ",
            "read ",
            "重新",
            "再打开",
            "点击",
            "发给",
            "发消息",
            "发送",
            "回复他",
            "再看一下",
            "再读",
            "搜索",
            "再查",
            "再操作",
            "再试",
            "打开",
            "open ",
            "send ",
            "search ",
        ]
        .iter()
        .any(|k| text.contains(k));
        if !resume
            && (explicit.is_some()
                || (!self.data.turns.is_empty() && related && !action && !text.starts_with('/')))
        {
            let unavailable = || {
                if en {
                    "No accessible record. Request a fresh read."
                } else {
                    "找不到可用记录。需要核对时请重新指定读取范围。"
                }
                .to_owned()
            };
            let t = self
                .data
                .turns
                .iter()
                .find(|t| explicit.is_none_or(|id| id == t.seq))
                .ok_or_else(unavailable)?;
            let base = if let Some(id) = t.parent {
                self.data
                    .turns
                    .iter()
                    .find(|s| s.seq == id)
                    .ok_or_else(unavailable)?
            } else {
                t
            };
            let partial =
                base.status == "review" && !base.sources.is_empty() && now() < base.at + TEMP;
            if self.store.error
                || base.destination.is_empty()
                || (base.status != "ok" && !partial)
                || (t.status != "ok" && !(partial && t.seq == base.seq))
            {
                return Err(unavailable());
            }
            let expired = now() >= base.at + TEMP;
            let available = !expired && !base.sources.is_empty();
            if !available
                && (text.contains("原文") || text.contains("逐字") || text.contains("verbatim"))
            {
                return Err(if en {
                    "Source expired or unavailable. Request a fresh read."
                } else {
                    "原始资料已过期或未取得。请指定范围重新读取，已有对话仍可在历史中查看。"
                }
                .into());
            }
            ex.source_expired = expired && base.had_source;
            ex.reference = Some(
                serde_json::json!({
                    "turn":base.seq,"question":base.prompt,"answer":base.context_answer(),
                    "last_followup":t.parent.map(|_|(&t.prompt,t.context_answer())),
                    "unverified_excerpts":if available {&base.sources[..]}else{&[]},
                    "source_available":available,"incomplete_task":partial,
                })
                .to_string(),
            );
            ex.expires = base.at + if available { TEMP } else { 7 * DAY };
            ex.destination = base.destination.clone();
            parent = Some(base.seq);
        }
        self.begin(seq, prompt, resume);
        self.data.turns.front_mut().unwrap().parent = parent;
        Ok(ex)
    }
    pub(super) fn begin(&mut self, seq: u64, prompt: &str, resume: bool) {
        if self.data.turns.len() == LIMIT {
            self.data.turns.pop_back();
        }
        self.data.turns.push_front(Turn {
            at: now(),
            had_source: false,
            sources: vec![],
            parent: None,
            destination: String::new(),
            seq,
            prompt: snippet(prompt, 600),
            answer: String::new(),
            full_answer: true,
            partial_read: false,
            diagnostic: String::new(),
            status: "running".into(),
            steps: vec![],
            resume,
        });
    }
    fn active(&mut self, seq: u64) -> Option<&mut Turn> {
        self.data
            .turns
            .front_mut()
            .filter(|t| t.seq == seq && t.status == "running")
    }
    pub(super) fn steer(&mut self, seq: u64, text: &str) {
        if let Some(t) = self.active(seq) {
            t.prompt = snippet(&format!("{}\n+ {}", t.prompt, text), 900);
        }
    }
    pub(super) fn step(&mut self, seq: u64, step: Step) {
        if let Some(t) = self.active(seq) {
            if t.steps.len() < 60 {
                t.steps.push(step);
            }
        }
    }
    pub(super) fn interrupt(&mut self, seq: u64, stop: bool) {
        if let Some(t) = self.active(seq) {
            t.status = if stop { "stopped" } else { "paused" }.into();
            self.save();
        }
    }
    pub(super) fn finish(&mut self, seq: u64, r: &AgentReply) {
        let Some(t) = self.active(seq) else { return };
        t.status = if r.paused_for_user && r.reply.contains("anchor_unavailable") {
            "anchor_unavailable"
        } else if r.status == "WAITING_FOR_HUMAN" {
            "waiting"
        } else if r.paused_for_user || r.status == "paused_user_busy" {
            "paused"
        } else if r.ok {
            "ok"
        } else {
            "review"
        }
        .into();
        if t.status == "ok" {
            t.answer = snippet(&r.reply, usize::MAX);
        } else {
            t.diagnostic = snippet(&r.reply, 1200);
            if t.status == "review" {
                if let Some(summary) = unverified_summary(&r.reply) {
                    let body = summary.split_once('\n').map(|(_, body)| body).unwrap_or("");
                    t.partial_read = !body.trim().is_empty()
                        && r.status == "incomplete_after_tool_error"
                        && t.passive_read_with_result(r);
                    t.answer = snippet(if t.partial_read { body } else { summary }, usize::MAX);
                }
            }
        }
        if t.steps.is_empty() {
            t.steps
                .extend(r.steps.iter().take(60).map(|n| Step::new(n, "")));
        }
        self.save();
    }

    // The live reply, hover card and restart history share the same short body.
    // Without a visible status header, retain the inline warning.
    pub(super) fn card_reply(&self, seq: u64, r: &AgentReply) -> String {
        if !self.unavailable() {
            if let Some(t) = self
                .data
                .turns
                .front()
                .filter(|t| t.seq == seq && t.partial_read)
            {
                return t.visible_answer().to_owned();
            }
        }
        user_reply(r)
    }
    // Diagnostics are fetched separately. Never send chat text, failure messages,
    // model inputs or temporary excerpts into the settings WebView.
    pub(crate) fn diagnostics(&self) -> String {
        let mut out = String::new();
        let time = now();
        for t in self
            .data
            .turns
            .iter()
            .filter(|t| time.saturating_sub(t.at) < DAY)
            .take(12)
        {
            let _ = writeln!(
                out,
                "#{} · {} · {}m",
                t.seq,
                t.status,
                time.saturating_sub(t.at) / 60
            );
            for step in &t.steps {
                let _ = writeln!(out, "  {}", step.0);
            }
        }
        out
    }
    pub(super) fn entries(&self, query: &str, en: bool) -> Vec<Entry> {
        let key = query.trim().to_lowercase();
        self.data
            .turns
            .iter()
            .filter(|t| {
                if let Some(n) = key.strip_prefix('#') {
                    return n.parse::<u64>().ok() == Some(t.seq);
                }
                key.is_empty()
                    || t.prompt.to_lowercase().contains(&key)
                    || t.visible_answer().to_lowercase().contains(&key)
            })
            .map(|t| Entry {
                seq: t.seq,
                at: t.at,
                question: t.prompt.clone(),
                state: t.label(en),
                excerpt: !t.full_answer && t.visible_answer().ends_with('…'),
            })
            .collect()
    }

    pub(super) fn answer(&self, seq: u64) -> Option<&str> {
        self.data
            .turns
            .iter()
            .find(|t| t.seq == seq)
            .map(Turn::visible_answer)
    }

    // A historical pause is not a live checkpoint. Do not resurface an older
    // success as the outcome of a newer, stopped or unresolved task.
    pub(super) fn latest_answer(&self) -> Option<(u64, &str)> {
        if self.store.error {
            return None;
        }
        let t = self.data.turns.front()?;
        let text = t.visible_answer();
        (!text.is_empty()).then_some((t.seq, text))
    }

    pub(super) fn unavailable(&self) -> bool {
        self.store.error
    }
}

pub(super) struct Entry {
    pub seq: u64,
    pub at: u64,
    pub question: String,
    pub state: &'static str,
    pub excerpt: bool,
}

impl Turn {
    // Only compact a mixed read result. A window list, a confident model
    // answer, or an unknown step alone is not evidence of a successful read.
    fn passive_read_with_result(&self, r: &AgentReply) -> bool {
        if self.steps.len() >= 60
            || r.steps.is_empty()
            || !r.steps.iter().all(|name| crate::brain::overview_tool(name))
        {
            return false;
        }
        let mut observed = false;
        let mut failed = false;
        for step in &self.steps {
            match step.1 {
                ReadTrace::Observed => observed = true,
                ReadTrace::Failed => failed = true,
                ReadTrace::Neutral => {}
                ReadTrace::KeepWarning => return false,
            }
        }
        observed && failed
    }

    fn visible_answer(&self) -> &str {
        match self.status.as_str() {
            "ok" => &self.answer,
            "review" if !self.answer.is_empty() => &self.answer,
            "review" => unverified_summary(&self.diagnostic).unwrap_or_default(),
            _ => "",
        }
    }
    fn context_answer(&self) -> String {
        // Local retention must not expand the context sent to a provider.
        if self.status == "ok" {
            snippet(&self.answer, 2400)
        } else {
            String::new()
        }
    }
    fn label(&self, en: bool) -> &'static str {
        let (zh, english) = match self.status.as_str() {
            "running" => ("执行中", "In progress"),
            "paused" => ("已暂停", "Paused"),
            "waiting" => ("等待处理", "Waiting"),
            "stopped" => ("已停止", "Stopped"),
            "ok" if self.resume => ("已继续", "Resumed"),
            "ok" => ("已回复", "Answered"),
            "review" if self.partial_read => ("部分内容待核实", "Partly unverified"),
            "anchor_unavailable" => ("暂停 · 无法核对原窗口", "Paused · Window unavailable"),
            _ => ("待核对", "Unverified"),
        };
        if en {
            english
        } else {
            zh
        }
    }
}

// Older turns store incomplete results together with technical details.
// Only recover the explicitly labelled model response, preserving its warning.
fn unverified_summary(text: &str) -> Option<&str> {
    let (_, tail) = text.split_once("\n\n")?;
    (tail.starts_with("模型补充（待核实）\n")
        || tail.starts_with("Model response (unverified)\n")
        || tail.starts_with("以下内容尚未核实\n")
        || tail.starts_with("Unverified response\n"))
    .then_some(tail)
}

pub(super) fn user_reply(r: &AgentReply) -> String {
    if r.status == "incomplete_after_tool_error" && r.reply.contains("\n• ") {
        let lead = r.reply.lines().next().unwrap_or_default();
        return match unverified_summary(&r.reply) {
            Some(summary) => format!("{lead}\n\n{summary}"),
            None => lead.to_owned(),
        };
    }
    if r.paused_for_user {
        if let Some((body, code)) = r.reply.rsplit_once(" (") {
            if matches!(
                code,
                "anchor_unavailable)"
                    | "paused_user_busy)"
                    | "focus_lost)"
                    | "session_locked)"
                    | "human_takeover)"
                    | "capture_pending)"
                    | "target_changed)"
                    | "WAITING_FOR_HUMAN)"
            ) {
                return body.to_owned();
            }
        }
    }
    r.reply.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_only_bounded_newest_first_and_no_stale_completion() {
        let mut h = History::default();
        for i in 1..=13 {
            h.begin(i, &format!("turn-{i}."), false);
            h.interrupt(i, true);
        }
        let entries = h.entries("", true);
        assert_eq!(entries.len(), 13);
        assert_eq!((entries[0].seq, entries[12].seq), (13, 1));
        h.begin(14, "resume", true);
        h.finish(13, &crate::brain::handoff_reply(false));
        assert_eq!(h.entries("", true)[0].state, "In progress");
        h = History::default();
        h.finish(14, &crate::brain::handoff_reply(false));
        assert!(h.entries("", false).is_empty());
    }
    fn answered(h: &mut History, id: u64) {
        h.begin(id, "read messages", false);
        h.step(id, Step::new("desktop_zoom_crop", "ok"));
        let mut ex = Exchange {
            enabled: true,
            destination: "fixture".into(),
            ..Default::default()
        };
        ex.observe(
            "desktop_zoom_crop",
            &serde_json::json!({"hwnd":1}),
            &serde_json::json!({"hwnd":1,"ok":true,"ocr":{"status":"ok","text":"source-A 12 vs 15"}}),
        );
        h.attach(id, ex);
        let mut reply = crate::brain::handoff_reply(false);
        reply.ok = true;
        reply.status = "ok".into();
        reply.paused_for_user = false;
        reply.reply = "fixture-response".into();
        h.finish(id, &reply);
    }
    #[test]
    fn chat_and_diagnostics_do_not_echo_each_other() {
        let mut h = History::default();
        answered(&mut h, 1);
        h.begin(2, "second query", false);
        h.step(2, Step::new("desktop_click", "not_executed"));
        let mut r = crate::brain::handoff_reply(false);
        r.ok = false;
        r.paused_for_user = false;
        r.status = "incomplete_after_tool_error".into();
        r.reply =
            "Check result\n• desktop_click: blocked\n\nModel response (unverified)\nPartial answer"
                .into();
        h.finish(2, &r);
        assert_eq!(h.answer(1), Some("fixture-response"));
        assert_eq!(
            h.entries("Partial answer", true)[0].question,
            "second query"
        );
        assert!(h.entries("blocked", true).is_empty());
        assert_eq!(h.entries("#2", false).len(), 1);
        for content in [h.answer(2).unwrap(), &user_reply(&r)] {
            assert!(content.contains("Model response (unverified)"));
            assert!(!content.contains("desktop_") && !content.contains("not_executed"));
        }
        let log = h.diagnostics();
        assert!(log.contains("desktop_zoom_crop") && log.contains("desktop_click"));
        for private in [
            "read messages",
            "fixture-response",
            "second query",
            "Partial answer",
            "source-A",
            "blocked",
        ] {
            assert!(!log.contains(private));
        }
    }
    #[test]
    fn passive_partial_answer_keeps_one_warning_across_restart() {
        let td = tempfile::tempdir().unwrap();
        let mut history = History::open(td.path());
        let mut r = crate::brain::handoff_reply(false);
        r.ok = false;
        r.paused_for_user = false;
        r.status = "incomplete_after_tool_error".into();
        r.steps = vec![
            "desktop_inspect_html".into(),
            "desktop_capture_window".into(),
        ];
        let body = "可以看到当前页。\n\n仅能核对画面内的信息。";
        r.reply = format!("部分步骤失败或被拦截，请先核对结果再决定是否重试。\n• desktop_inspect_html: uia_error\n\n模型补充（待核实）\n{body}");
        history.begin(1, "能看到当前页面吗", false);
        history.step(1, Step::new(&r.steps[0], "uia_error"));
        history.step(1, Step::new(&r.steps[1], "ok"));
        history.finish(1, &r);
        assert_eq!(history.card_reply(1, &r), body);
        assert_eq!(
            serde_json::to_value(&history.data.turns[0].steps[0]).unwrap(),
            "desktop_inspect_html · uia_error"
        );
        let mut h = History::open(td.path());
        assert_eq!(h.latest_answer(), Some((1, body)));
        assert_eq!(h.entries("", false)[0].state, "部分内容待核实");
        assert!(h.diagnostics().contains("desktop_inspect_html · uia_error"));
        assert!(!h.diagnostics().contains(body));
        assert_eq!(h.data.turns[0].status, "review");
        assert!(h.data.turns[0].context_answer().is_empty());
        h.data.turns[0].at = now() - DAY;
        h.data.prune(now());
        assert_eq!(h.answer(1), Some(body));
        assert_eq!(h.entries("", true)[0].state, "Partly unverified");
        assert!(h.diagnostics().is_empty());
    }

    #[test]
    fn a_read_cannot_hide_a_denied_action_or_missing_evidence() {
        let mut r = crate::brain::handoff_reply(false);
        r.ok = false;
        r.paused_for_user = false;
        r.status = "incomplete_after_tool_error".into();
        r.reply = "Check result\n• step: failed\n\nModel response (unverified)\nDone!".into();
        for (first, status, last) in [
            ("desktop_click", "failed", "desktop_capture_window"),
            ("desktop_type", "failed", "desktop_inspect_html"),
            ("desktop_capture_window", "denied", "desktop_capture_window"),
            (
                "desktop_inspect_html",
                "uia_forbidden_process",
                "desktop_capture_window",
            ),
            ("web_bg_snapshot", "not_executed", "desktop_capture_window"),
            ("desktop_inspect_html", "failed", "desktop_list_windows"),
            ("unknown", "failed", "desktop_capture_window"),
        ] {
            let mut h = History::default();
            h.begin(1, "test", false);
            r.steps = vec![first.into(), last.into()];
            h.step(1, Step::new(first, status));
            h.step(1, Step::new(last, "ok"));
            h.finish(1, &r);
            assert!(h.card_reply(1, &r).starts_with("Check result"));
            assert!(h
                .answer(1)
                .unwrap()
                .starts_with("Model response (unverified)"));
        }
    }

    #[test]
    fn full_answers_survive_restart_without_enlarging_followups() {
        let td = tempfile::tempdir().unwrap();
        let mut h = History::open(td.path());
        let mut r = crate::brain::handoff_reply(false);
        r.ok = true;
        r.status = "ok".into();
        r.paused_for_user = false;
        r.reply = format!(
            "{}\n验证码 123456\n结尾 END",
            "完整的长回答 🏡。\n".repeat(1100)
        );
        h.begin(1, "长文测试", false);
        h.attach(
            1,
            Exchange {
                destination: "fixture".into(),
                ..Default::default()
            },
        );
        h.finish(1, &r);
        drop(h);
        let raw = std::fs::read(td.path().join("memory/history.dat")).unwrap();
        assert!(!raw.windows(6).any(|s| s == "结尾".as_bytes()));
        let mut h = History::open(td.path());
        let (id, body) = h.latest_answer().unwrap();
        assert_eq!(id, 1);
        assert!(body.ends_with("结尾 END") && !body.contains("123456"));
        assert_eq!(body.matches("🏡").count(), 1100);
        assert_eq!(h.entries("结尾", false).len(), 1);
        let compact = h
            .prepare(2, "#1 compare", false, true)
            .unwrap()
            .reference
            .unwrap();
        assert!(!compact.contains("结尾 END"));
        h.interrupt(2, true);
        assert!(History::open(td.path()).latest_answer().is_none());
        History::clear(td.path()).unwrap();
        h.refresh(true);
        assert!(h.latest_answer().is_none() && h.entries("", false).is_empty());
    }

    #[test]
    fn legacy_turn_and_capacity_keep_whole_answers() {
        let mut h = History::default();
        answered(&mut h, 1);
        let mut legacy = serde_json::to_value(&h.data.turns[0]).unwrap();
        legacy.as_object_mut().unwrap().remove("full_answer");
        legacy["answer"] = serde_json::json!("old text…");
        h.data.turns[0] = serde_json::from_value(legacy).unwrap();
        assert!(h.entries("", true)[0].excerpt);
        assert_eq!(h.latest_answer(), Some((1, "old text…")));
        answered(&mut h, 2);
        let budget = serde_json::to_vec(&h.data.turns[0]).unwrap().len() as u64 + 1;
        assert!(vault::fit_records(&mut h.data, budget - 1).is_err());
        assert_eq!(h.len(), 2);
        vault::fit_records(&mut h.data, budget).unwrap();
        assert_eq!(h.len(), 1);
        assert_eq!(h.latest_answer(), Some((2, "fixture-response")));
    }

    #[test]
    fn fresh_requests_do_not_inherit_incidental_history() {
        let td = tempfile::tempdir().unwrap();
        let mut h = History::open(td.path());
        answered(&mut h, 1);
        assert!(h
            .prepare(
                2,
                "看一下润工作还有哪几条未读，哪些需要我处理",
                false,
                false
            )
            .unwrap()
            .reference
            .is_none());
        assert!(h
            .prepare(3, "刚才说的列表，再查看当前未读", false, false)
            .unwrap()
            .reference
            .is_none());
        assert!(h
            .prepare(4, "#1 再看看具体内容", false, false)
            .unwrap()
            .reference
            .is_some());
    }

    #[test]
    fn encrypted_restart_and_independent_expiry() {
        let td = tempfile::tempdir().unwrap();
        let root = td.path();
        let mut h = History::open(root);
        answered(&mut h, 1);
        let raw = std::fs::read(root.join("memory/history.dat")).unwrap();
        for private in [
            "source-A",
            "fixture-response",
            "read messages",
            "desktop_zoom_crop",
        ] {
            assert!(!raw.windows(private.len()).any(|w| w == private.as_bytes()));
        }
        let mut h = History::open(root);
        assert_eq!(h.entries("response", false)[0].question, "read messages");
        assert!(h.entries("source-A", false).is_empty());
        let ex = h.prepare(2, "刚才差多少", false, false).unwrap();
        assert!(ex.reference.unwrap().contains("source-A"));
        h.interrupt(2, true);
        let mut h = History::open(root);
        assert!(h
            .prepare(3, "calendar", false, false)
            .unwrap()
            .reference
            .is_none());
        assert!(h
            .prepare(4, "#1 compare", false, false)
            .unwrap()
            .reference
            .unwrap()
            .contains("source-A"));
        let mut h = History::open(root);
        for (age, count, steps) in [(TEMP, 2, true), (DAY, 2, false), (7 * DAY, 1, false)] {
            h.data.turns.back_mut().unwrap().at = now() - age;
            h.save();
            h = History::open(root);
            assert_eq!(h.len(), count);
            assert_eq!(h.diagnostics().contains("desktop_zoom_crop"), steps);
            assert!(h.data.turns.iter().all(|v| v.sources.is_empty()));
            assert!(h.prepare(7, "#1 原文", false, false).is_err());
            if age < 7 * DAY {
                let mut reader = History::open(root);
                let summary = reader.prepare(7, "#1 总结", false, false).unwrap();
                assert!(summary.source_expired);
                let data = summary.reference.unwrap();
                assert!(data.contains("fixture-response") && !data.contains("source-A"));
            }
        }
    }
    #[test]
    fn clear_wins_inflight_and_corruption_is_not_overwritten() {
        let td = tempfile::tempdir().unwrap();
        let root = td.path();
        let mut h = History::open(root);
        answered(&mut h, 1);
        h.begin(2, "inflight", false);
        crate::state::clear_recent_chat(root).unwrap();
        h.finish(2, &crate::brain::handoff_reply(false));
        assert_eq!(History::open(root).len(), 0);
        let path = root.join("memory/history.dat");
        std::fs::write(&path, b"corrupt").unwrap();
        let mut h = History::open(root);
        assert!(h.store.error);
        answered(&mut h, 3);
        assert_eq!(std::fs::read(path).unwrap(), b"corrupt");
        assert!(h.prepare(4, "#3 query", false, true).is_err());
    }
    #[test]
    fn partial_reads_expire_without_upgrading_to_success() {
        let td = tempfile::tempdir().unwrap();
        let mut h = History::open(td.path());
        h.begin(1, "read messages", false);
        let mut ex = Exchange {
            enabled: true,
            destination: "fixture".into(),
            ..Default::default()
        };
        let observe = |ex: &mut Exchange, text: &str| {
            ex.observe(
                "desktop_zoom_crop",
                &serde_json::json!({"hwnd":1}),
                &serde_json::json!({"hwnd":1,"ok":true,"ocr":{"status":"ok","text":text}}),
            )
        };
        observe(&mut ex, "验证码\nsensitive text");
        assert!(ex.sources.is_empty());
        observe(&mut ex, "memo\n2026-05-06\ncost 12");
        assert_eq!(ex.sources, vec!["memo\n••••-05-06\ncost 12"]);
        assert!(ex.collecting("列出未读消息的发送者、时间和内容"));
        assert!(!ex.collecting("把消息发送给同事"));
        assert_eq!(
            snippet("report-2026-update.ppt", 100),
            "report-••••-update.ppt"
        );
        h.attach(1, ex);
        let mut reply = crate::brain::handoff_reply(false);
        reply.paused_for_user = false;
        reply.status = "review_limit_reached".into();
        reply.ok = false;
        h.finish(1, &reply);
        let mut h = History::open(td.path());
        let ex = h.prepare(2, "#1 已读到什么", false, false).unwrap();
        let data: serde_json::Value = serde_json::from_str(&ex.reference.unwrap()).unwrap();
        assert_eq!(data["incomplete_task"], true);
        assert!(data.to_string().contains("cost 12"));
        h.data.turns.back_mut().unwrap().at = now() - TEMP;
        h.save();
        assert!(History::open(td.path())
            .prepare(3, "#1 之前", false, false)
            .is_err());
    }
    #[test]
    fn refuses_unscoped_and_sensitive_material() {
        let mut ex = Exchange {
            enabled: true,
            ..Default::default()
        };
        assert!(ex.collecting("读未读消息"));
        assert!(!ex.collecting("搜索刚才的消息"));
        for (name, hwnd, text) in [
            ("desktop_zoom_crop", 0, "unknown"),
            ("desktop_zoom_crop", 1, "验证码 123456"),
            ("clipboard_read", 1, "private"),
        ] {
            ex.observe(
                name,
                &serde_json::json!({"hwnd":hwnd}),
                &serde_json::json!({"hwnd":1,"ok":true,"ocr":{"status":"ok","text":text}}),
            );
        }
        assert!(ex.sources.is_empty());
    }
    #[test]
    fn masks_credentials_and_never_accepts_untrusted_steps() {
        let mut h = History::default();
        h.begin(1, "query\n密码 测试秘密\napi_key=fixture", true);
        h.step(1, Step::new("desktop_click", "not_executed"));
        h.step(1, Step::new("raw-argument", "raw-error"));
        h.steer(1, "验证码 123456");
        let mut reply = crate::brain::handoff_reply(false);
        reply
            .reply
            .push_str(" (anchor_unavailable)\nBearer something-private");
        h.finish(1, &reply);
        let entry = &h.entries("", false)[0];
        let s = format!(
            "{} {} {}",
            entry.state,
            entry.question,
            h.answer(1).unwrap()
        );
        assert!(s.contains("无法核对原窗口") && !s.contains("desktop_click"));
        assert!(h.diagnostics().contains("desktop_click · not_executed"));
        for key in ["测试秘密", "fixture", "raw-", "123456", "something-private"] {
            assert!(!s.contains(key));
        }
    }
}
