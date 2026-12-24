//! In-process fake desktop. Test builds only. When active every dispatch
//! is handled here, including unexpected requests (which panic).
use super::*;
use crate::consent::Choice;
use std::cell::Cell;

pub const ID: i64 = 707;
thread_local! {
    static GRANT:Cell<Option<Choice>>=const{Cell::new(None)};
    static OPENED:Cell<usize>=const{Cell::new(0)};
    static FIVE:Cell<bool>=const{Cell::new(false)};
}
pub fn active() -> bool {
    GRANT.get().is_some()
}
pub fn choice() -> Option<Choice> {
    GRANT.get()
}
pub fn window() -> WindowInfo {
    WindowInfo {
        hwnd: ID as isize,
        pid: 92,
        process_name: "fixture.exe".into(),
        title: "Synthetic inbox".into(),
        left: 0,
        top: 0,
        right: 1000,
        bottom: 800,
        is_minimized: false,
        is_foreground: true,
        is_elevated: false,
    }
}

pub fn dispatch(name: &str, args: &Value, gate: &ActionGate) -> Option<Value> {
    if !active() {
        return None;
    }
    assert_eq!(args["hwnd"], ID);
    let bodies = [
        "Alpha [2] / Beta [1] / Other [0]",
        "Alpha: routine archive; rescheduled to Friday",
        "Beta: action required by noon",
    ];
    let bodies: &[&str] = if FIVE.get() {
        &[
            "A [1] B [1] C [1] D [1] E [1] Other [0]",
            "A: visit",
            "B: news",
            "C: due 12:00",
            "D: review",
            "E: archive",
        ]
    } else {
        &bodies
    };
    Some(match name {
        "desktop_inspect_html" => {
            json!({"ok":true,"hwnd":ID,"pid":92,"node_count":3,"pseudo_html":format!("{}\n{}",bodies[OPENED.get()],sample(OPENED.get())),"quality_score":1.0})
        }
        "desktop_click" => {
            assert_eq!(choice(), Some(Choice::Once));
            assert!(gate.check_control_mode(name).is_none());
            OPENED.set(OPENED.get() + 1);
            assert_eq!(args["thread_index"], OPENED.get());
            json!({"ok":true,"execution_status":"dispatched"})
        }
        _ => panic!("unexpected synthetic action"),
    })
}

fn sample(n: usize) -> String {
    let mut html = String::new();
    let names: &[&str] = if FIVE.get() {
        &["AA", "BB", "CC", "DD", "EE"]
    } else {
        &["Alpha", "Beta"]
    };
    let texts: &[&str] = if FIVE.get() {
        &["visit", "news", "due1200", "review", "archive"]
    } else {
        &["routine archive", "action required by noon"]
    };
    for (idx, label) in names.iter().enumerate().skip(n) {
        let y = 200 + 100 * idx;
        html.push_str(&format!(
            "<item xy=\"130,{y}\">{label}</item>\n<badge xy=\"100,{y}\">1</badge>\n"
        ));
    }
    if n > 0 {
        html.push_str(&format!(
            "<title xy=\"410,56\">{}</title>\n<row xy=\"425,310\">{}</row>\n",
            names[n - 1],
            texts[n - 1]
        ));
        if !FIVE.get() && n == 1 {
            html.push_str("<row xy=\"430,400\">rescheduled to Friday</row>")
        }
    }
    html
}
fn plan() -> Value {
    json!({"hwnd":ID,"threads":[{"label":"Alpha","unread":2,"x_norm":130,"y_norm":200},{"label":"Beta","unread":1,"x_norm":130,"y_norm":300}]})
}
fn click(i: usize) -> Value {
    json!({"hwnd":ID,"thread_index":i,"x_norm":130,"y_norm":100+100*i})
}

#[test]
fn restored_frame_must_be_visible_and_keep_identity() {
    let mut old = window();
    old.left = -31989;
    old.is_minimized = true;
    let mut now = window();
    assert!(!same(&old, &now) && restored(&old, &now));
    assert!(!restored(&old, &old));
    now.is_elevated = true;
    assert!(!restored(&old, &now));
    now.is_elevated = false;
    now.pid += 1;
    assert!(!restored(&old, &now));
}

#[test]
fn visit_is_bounded_and_never_replays() {
    let w = window();
    let mut session = Visit::new(w.clone(), Plan::parse(&plan(), &w).unwrap());
    let ok = |v: &Visit, i| v.check("desktop_click", &click(i), &w);
    assert!(!ok(&session, 1));
    session.observed(true, Some(evidence::Layout::structured(&sample(0))));
    assert!(ok(&session, 1));
    let mut moved = w.clone();
    moved.pid += 1;
    assert!(!session.check("desktop_click", &click(1), &moved));
    let mut elsewhere = click(1);
    elsewhere["x_norm"] = json!(680);
    assert!(!session.check("desktop_click", &elsewhere, &w));
    assert!(!session.check("desktop_type", &click(1), &w));
    session.dispatched("desktop_click", &click(1));
    assert!(!ok(&session, 2));
    session.observed(false, None);
    assert!(!ok(&session, 2));
    session.observed(true, Some(evidence::Layout::structured(&sample(1))));
    assert!(!ok(&session, 2));
    assert_eq!(
        session.verify(&json!({"thread_index":1,"quotes":["archive"]}))["ok"],
        false
    );
    assert_eq!(
        session.verify(&json!({"thread_index":1,"quotes":["Friday"]}))["ok"],
        true
    );
    assert!(!ok(&session, 1) && ok(&session, 2) && !ok(&session, 3));
    assert!(!session.complete());
    let mut malformed = plan();
    malformed["threads"][0]["unread"] = json!(0);
    assert!(Plan::parse(&malformed, &w).is_none());
    assert!(Plan::parse(&json!({"hwnd":ID,"threads":[],"approved":true}), &w).is_none());
}

struct Model {
    stage: Mutex<usize>,
}
impl ChatTransport for Model {
    fn post_chat(&self, _: &BrainConfig, payload: &Value) -> Result<Value, String> {
        let mut stage = self.stage.lock().unwrap();
        let available = |name: &str| {
            payload["tools"]
                .as_array()
                .is_some_and(|a| a.iter().any(|t| t["function"]["name"] == name))
        };
        let action = |name: &str, args: Value| json!({"role":"assistant","content":"","tool_calls":[{"id":format!("step{}",*stage),"type":"function","function":{"name":name,"arguments":args.to_string()}}]});
        let inspect = || action("desktop_inspect_html", json!({"hwnd":ID}));
        let msg = match *stage {
            0 => {
                assert!(!available("desktop_click") && !available(REQUEST));
                inspect()
            }
            1 => {
                assert!(available(REQUEST) && !available("desktop_click"));
                assert!(payload["messages"].to_string().contains("Alpha [2]"));
                json!({"role":"assistant","content":"Only previews. Can I open these?"})
            }
            2 => {
                assert!(payload["messages"].to_string().contains(RECHECK));
                action(REQUEST, plan())
            }
            3 => {
                assert!(
                    available("desktop_click")
                        && !available("desktop_hotkey")
                        && !available("desktop_type")
                        && !available(REQUEST)
                );
                inspect()
            }
            4 => action("desktop_click", click(1)),
            5 => inspect(),
            6 => action(
                "verify_observation",
                json!({"thread_index":1,"quotes":["routine","Friday"]}),
            ),
            7 => action("desktop_click", click(2)),
            8 => inspect(),
            9 => action(
                "verify_observation",
                json!({"thread_index":2,"quotes":["action"]}),
            ),
            10 => {
                let data = payload["messages"].to_string();
                assert!(
                    data.contains("routine archive") && data.contains("action required by noon")
                );
                json!({"role":"assistant","content":"Beta 1: due by noon. Alpha 2: archive and Friday schedule."})
            }
            _ => panic!("unexpected turn"),
        };
        *stage += 1;
        Ok(json!({"choices":[{"message":msg}]}))
    }
}

#[test]
fn compound_unread_request_continues_only_on_local_choice() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    fs::write(root.join("brain_config.json"),json!({"provider":"fixture","model":"fixture","base_url":"http://127.0.0.1","api_key":"mock","max_steps":20}).to_string()).unwrap();
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            GRANT.set(None);
            OPENED.set(0)
        }
    }
    for query in [
        "看一下润工作有没有未读信息，帮我看看哪些重要",
        "哪些未读需要我今天处理？",
        "Check my unread messages and prioritize them.",
    ] {
        for decision in [Choice::Cancel, Choice::Preview, Choice::Once] {
            let _reset = Reset;
            GRANT.set(Some(decision));
            let mock = Model {
                stage: Mutex::new(0),
            };
            let cues = Mutex::new(Vec::new());
            let reply = run_agent_turn(
                root,
                query,
                &mut Vec::new(),
                &Arc::new(AtomicBool::new(false)),
                &Default::default(),
                &mock,
                &|s| cues.lock().unwrap().push(s),
            );
            let cues = cues.into_inner().unwrap();
            let lang = load_prefs(root).lang;
            let showed = |a: progress::Activity| cues.iter().any(|s| s == a.label(&lang));
            assert!(showed(progress::Activity::Thinking));
            assert!(showed(progress::Activity::Viewing));
            assert!(showed(progress::Activity::Analyzing));
            assert!(showed(progress::Activity::ReviewConsent));
            assert_eq!(showed(progress::Activity::Acting), decision == Choice::Once);
            assert!(cues.iter().all(|s| !s.contains('_')));
            assert_eq!(
                OPENED.get(),
                if decision == Choice::Once { 2 } else { 0 },
                "{}",
                reply.status
            );
            match decision {
                Choice::Once => assert!(
                    reply.ok && reply.reply.contains("due by noon"),
                    "{}",
                    reply.status
                ),
                Choice::Preview => assert!(
                    reply.ok && reply.reply.contains("Alpha") && !reply.reply.contains("Other")
                ),
                _ => assert_eq!(reply.status, "review_cancelled"),
            }
            assert_eq!(load_prefs(root).control_mode, "observe");
        }
    }
}

// Simulate a provider that can inspect windows but will not use the consent function.
struct PlainModel {
    calls: Mutex<usize>,
    extraction: String,
}
impl ChatTransport for PlainModel {
    fn post_chat(&self, _: &BrainConfig, payload: &Value) -> Result<Value, String> {
        let mut calls = self.calls.lock().unwrap();
        let n = *calls;
        *calls += 1;
        let prose = |s: &str| json!({"role":"assistant","content":s});
        let action = |name, args: Value| {
            json!({"role":"assistant","content":"","tool_calls":[{
            "id":format!("call{n}"),"type":"function","function":{"name":name,"arguments":args.to_string()}}]})
        };
        let msg = match n {
            0 | 4 | 6 | 9 | 12 | 15 | 18 => action("desktop_inspect_html", json!({"hwnd":ID})),
            1 | 2 => {
                assert!(!payload["tools"].to_string().contains("desktop_click"));
                prose("Only previews. unrelated-read-chat. Choose which ones to open.")
            }
            3 => {
                assert!(payload.get("tools").is_none());
                assert!(payload["messages"].to_string().contains("A [1] B [1]"));
                assert!(!payload["messages"]
                    .to_string()
                    .contains("unrelated-read-chat"));
                prose(&self.extraction)
            }
            5 | 8 | 11 | 14 | 17 => {
                assert!(payload["tools"].to_string().contains("desktop_click"));
                action("desktop_click", click((n - 2) / 3))
            }
            7 | 10 | 13 | 16 | 19 => {
                let i = (n - 7) / 3;
                action(
                    "verify_observation",
                    json!({"thread_index":i+1,"quotes":[(["visit","news","due1200","review","archive"][i])]}),
                )
            }
            20 => {
                let m = payload["messages"].to_string();
                assert!(m.contains("C: due 12:00") && m.contains("E: archive"));
                prose("C: due 12:00. A: visit. B: news. D: review. E: archive.")
            }
            _ => panic!("unbounded review"),
        };
        Ok(json!({"choices":[{"message":msg}]}))
    }
}
fn five_rows() -> Value {
    let rows:Vec<_> = ["AA","BB","CC","DD","EE"].into_iter().enumerate().map(|(i,name)|
        json!({"label":name,"unread":1,"x_norm":130,"y_norm":200+100*i,"preview":"snippet"})).collect();
    json!({"outcome":"review","hwnd":ID,"threads":rows})
}
fn simulate(extraction: String, decision: Choice, query: &str) -> (AgentReply, usize) {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    fs::write(root.join("brain_config.json"),json!({"provider":"fixture","model":"fixture","base_url":"http://127.0.0.1","api_key":"mock","max_steps":30}).to_string()).unwrap();
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            GRANT.set(None);
            FIVE.set(false);
            OPENED.set(0);
        }
    }
    let _reset = Reset;
    GRANT.set(Some(decision));
    FIVE.set(true);
    let mut history = Vec::new();
    let model = PlainModel {
        calls: Mutex::new(0),
        extraction,
    };
    let result = run_agent_turn(
        root,
        query,
        &mut history,
        &Arc::new(AtomicBool::new(false)),
        &Default::default(),
        &model,
        &|_| {},
    );
    assert!(!result.reply.contains("unrelated-read-chat"));
    assert!(!history.last().unwrap().1.contains("unrelated-read-chat"));
    assert_eq!(load_prefs(root).control_mode, "observe");
    (result, OPENED.get())
}
const QUERY: &str = "看一下润工作有没有未读信息，帮我看看哪些重要";
#[test]
fn five_badges_without_native_review_call() {
    let (answer, n) = simulate(five_rows().to_string(), Choice::Once, QUERY);
    assert_eq!(n, 5, "{}", answer.status);
    assert!(answer.ok && answer.reply.contains("12:00"));
    let (preview, n) = simulate(five_rows().to_string(), Choice::Preview, QUERY);
    assert_eq!(n, 0);
    assert_eq!(preview.reply.matches("snippet").count(), 5);
    assert!(!preview.reply.contains("Other"));
    let (cancel, n) = simulate(five_rows().to_string(), Choice::Cancel, QUERY);
    assert_eq!(n, 0);
    assert_eq!(cancel.status, "review_cancelled");
}
#[test]
fn refusing_or_invalid_model_cannot_finish_or_act() {
    let mut unsafe_plan = five_rows();
    unsafe_plan["threads"][0]["unread"] = json!(0);
    let mut wrong = five_rows();
    wrong["hwnd"] = json!(ID + 1);
    for text in [
        "Choose which ones to open.".into(),
        unsafe_plan.to_string(),
        wrong.to_string(),
        json!({"outcome":"review","approved":true,"threads":[],"hwnd":ID}).to_string(),
        json!({"outcome":"count","visible":5,"other":"unrelated-read-chat"}).to_string(),
    ] {
        let (answer, n) = simulate(text, Choice::Once, QUERY);
        assert_eq!(n, 0);
        assert!(
            !answer.ok
                && matches!(
                    answer.status.as_str(),
                    "unread_recheck" | "unread_plan_missing"
                ),
            "{}",
            answer.status
        );
    }
}
#[test]
fn count_only_is_not_a_body_report() {
    for n in [0, 5] {
        let (answer, clicked) = simulate(
            json!({"outcome":"count","visible":n,"badge":n}).to_string(),
            Choice::Once,
            "有几条未读？",
        );
        assert_eq!(clicked, 0);
        assert_eq!(answer.status, "unread_counts_only");
        assert!(answer.reply.contains(&n.to_string()));
    }
}
