//! In-process fake desktop. Test builds only. When active every dispatch
//! is handled here, including unexpected requests (which panic).
use super::*;
use crate::consent::Choice;
use std::cell::Cell;

pub const ID: i64 = 707;
thread_local! {
    static WEB_GRANT:Cell<Option<Choice>>=const{Cell::new(None)};
    static GRANT:Cell<Option<Choice>>=const{Cell::new(None)};
    static OPENED:Cell<usize>=const{Cell::new(0)};
    static FIVE:Cell<bool>=const{Cell::new(false)};
}
pub fn active() -> bool {
    GRANT.get().is_some()
}
pub fn choice() -> Option<Choice> {
    GRANT.get().or(WEB_GRANT.get())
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

pub fn dispatch(name: &str, args: &Value, gate: &ActionGate, ks:&KillSwitch) -> Option<Value> {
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
            assert!(choice()==Some(Choice::Once) || ks.review_file.as_ref().is_some_and(|p|p.is_file()));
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
    let shell=session.focus_args(true);
    assert_eq!(shell,json!({"hwnd":ID,"temporary":true,"taskbar_fallback":true}));
    assert_eq!(session.focus_args(false)["taskbar_fallback"],false);
    assert!(session.check("desktop_focus_window",&shell,&w));
    assert!(!session.check("desktop_focus_window",&json!({"hwnd":ID,"taskbar_only":true}),&w));
    assert!(!session.check("desktop_focus_window",&json!({"hwnd":ID+1,"taskbar_fallback":true}),&w));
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
        session.verify(&json!({"thread_index":1,"boundary":true,"quotes":["archive"]}))["ok"],
        false
    );
    assert_eq!(
        session.verify(&json!({"thread_index":1,"boundary":true,"quotes":["Friday"]}))["ok"],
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
                json!({"thread_index":1,"boundary":true,"quotes":["routine","Friday"]}),
            ),
            7 => action("desktop_click", click(2)),
            8 => inspect(),
            9 => action(
                "verify_observation",
                json!({"thread_index":2,"boundary":true,"quotes":["action"]}),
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
        for decision in [Choice::Cancel, Choice::Expired, Choice::Preview, Choice::Once] {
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
                Choice::Expired => assert_eq!(reply.status,"review_expired"),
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
                    json!({"thread_index":i+1,"boundary":true,"quotes":[(["visit","news","due1200","review","archive"][i])]}),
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
fn badge_gap_is_not_zero_unread() {
    for en in [true,false] {
        let report=counts(Some(6),0,en);
        assert!(report.contains('6') && report.contains('0') && !report.contains("outcome"));
        assert!(report.contains(if en{"differ"}else{"差额"}));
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

#[test]
fn explicit_gap_after_unstable_frame_requires_a_new_read() {
    let w=window();
    let mut v=Visit::new(w.clone(),Plan::parse(&plan(),&w).unwrap());
    v.observed(true,Some(evidence::Layout::structured(&sample(0))));
    v.dispatched("desktop_click",&click(1));
    v.observed(false,None);
    let mut next=click(2);
    next["previous"]=json!({"thread_index":2,"incomplete":true});
    assert_ne!(v.previous(&mut next).unwrap()["may_continue"],true);
    assert!(v.pending());
    next["previous"]=json!({"thread_index":1,"incomplete":true,"boundary":true,"quotes":["routine","Friday"]});
    let result=v.previous(&mut next).unwrap();
    assert_eq!(result["may_continue"],false);
    assert_eq!(result["status"],"incomplete_reobserve");
    assert!(!v.pending());
    assert!(!v.check("desktop_click",&next,&w));
    assert_eq!(v.totals("test")["anchors"],0);
    v.observed(true,Some(evidence::Layout::structured(&sample(1))));
    assert!(!v.check("desktop_click",&click(1),&w));
    assert!(v.check("desktop_click",&next,&w));
    assert!(!v.complete());
}
#[test]
fn combined_review_cannot_skip_a_pending_body() {
    let w=window();
    let mut v=Visit::new(w.clone(),Plan::parse(&plan(), &w).unwrap());
    v.observed(true,Some(evidence::Layout::structured(&sample(0))));
    assert_eq!(v.ready(),vec![1,2]);
    v.dispatched("desktop_click",&click(1));
    let mut next=click(2);
    let quotes=json!({"thread_index":1,"boundary":true,"quotes":["routine","Friday"]});
    next["previous"]=quotes.clone();
    assert_ne!(v.previous(&mut next).unwrap()["may_continue"],true);
    v.observed(true,Some(evidence::Layout::structured(&sample(1))));
    next["previous"]=json!({"thread_index":1,"boundary":true,"quotes":["invented"]});
    assert_eq!(v.previous(&mut next).unwrap()["may_continue"],false);
    assert!(!v.check("desktop_click",&next,&w));
    next["previous"]=quotes.clone();
    assert_eq!(v.previous(&mut next).unwrap()["may_continue"],true);
    assert!(next.get("previous").is_none());
    assert!(v.check("desktop_click",&next,&w));
    assert_eq!(v.ready(),vec![2]);
    next["previous"]=quotes;
    assert_ne!(v.previous(&mut next).unwrap()["may_continue"],true);
    assert!(!v.complete());
}

#[test]
fn compact_name_is_exact_quoted_and_read_only() {
    let w=window();
    let mut args=plan();
    args["threads"].as_array_mut().unwrap().truncate(1);
    args["threads"][0]["label"]=json!("演示");
    let text=format!("{} 「演示」 2",w.process_name);
    args["inspect_only"]=json!(true);
    assert!(Plan::parse(&args,&w).is_none());
    args["continue_open"]=json!(true);
    let p=Plan::parse(&args,&w).unwrap();
    assert!(p.named_continuation(&w,&text));
    assert!(!p.named_continuation(&w,&text.replace("「演示」","演示")));
    assert!(!p.named_continuation(&w,&text.replace("演示","演示组")));
    assert!(!p.named_continuation(&w,&text.replace("演示","演示…")));
    let mut v=Visit::new(w.clone(),p);
    v.pin(&evidence::Layout::default());
    assert!(v.tools().iter().all(|t|matches!(t["function"]["name"].as_str(),Some("desktop_capture_window"|"verify_observation"))));
    let o=v.offered(&v.tools()).unwrap();
    assert_eq!(o.len(),1);
    assert_eq!(o[0]["function"]["name"],"desktop_capture_window");
    v.observed(true,Some(evidence::Layout::default()));
    let o=v.offered(&v.tools()).unwrap();
    assert_eq!(o.len(),1);
    assert_eq!(o[0]["function"]["name"],"verify_observation");
    v.verify(&json!({"thread_index":1,"boundary":true,"quotes":[],"incomplete":true}));
    assert!(v.offered(&v.tools()).unwrap().is_empty());
    for name in ["desktop_click","desktop_scroll","desktop_focus_window","desktop_type"]{
        assert!(!v.check(name,&click(1),&w));
    }
    args["inspect_only"]=json!(false);
    assert!(!Plan::parse(&args,&w).unwrap().named_continuation(&w,&text));
}
#[test]
fn continuation_is_single_named_and_cannot_click() {
    let w=window();
    let mut args=plan();
    args["threads"].as_array_mut().unwrap().truncate(1);
    args["threads"][0]["label"]=json!("ExampleTeam…");
    args["continue_open"]=json!(true);
    let p=Plan::parse(&args,&w).unwrap();
    assert!(!p.named_continuation(&w,"ExampleTeam 2"));
    assert!(!p.named_continuation(&w,&format!("{} OtherTeam 2",w.process_name)));
    assert!(p.named_continuation(&w,&format!("{} ExampleTeam 2",w.process_name)));
    assert!(p.named_continuation(&w,&format!("{} 「ExampleTeam...」 2",w.process_name)));
    for bad in ["「ExampleTeam… 2」","2 「ExampleTeam extra」","2 「ExampleTeam…」「Other」"] {
        assert!(!p.named_continuation(&w,&format!("{} {bad}",w.process_name)));
    }
    let mut v=Visit::new(w.clone(),p);
    v.observed(true,Some(evidence::Layout::structured(&sample(1))));
    assert!(!v.title_matched());
    assert!(!v.check("desktop_click",&click(1),&w));
    assert!(!v.tools().iter().any(|t|t["function"]["name"]=="desktop_click"));
    assert!(!v.check("desktop_scroll",&json!({"hwnd":ID,"dy":240,"x_norm":650,"y_norm":520}),&w));
}

#[test]
fn page_receipts_are_local_and_stop_on_stall() {
    let w=window();
    let mut v=Visit::new(w.clone(),Plan::parse(&plan(),&w).unwrap());
    v.observed(true,Some(evidence::Layout::structured(&sample(0))));
    v.dispatched("desktop_click",&click(1));
    v.observed(true,Some(evidence::Layout::structured(&sample(1))));
    let mut args=json!({"hwnd":ID,"dy":-960,"x_norm":660,"y_norm":380,"previous":{"thread_index":2,"boundary":true,"quotes":["routine"]}});
    assert_eq!(v.before_scroll(&mut args).unwrap()["status"],"wrong_page");
    assert_eq!(v.reading()["body_anchors"],0);
    args["previous"]=json!({"thread_index":1,"boundary":true,"quotes":["routine"]});
    assert!(v.before_scroll(&mut args).is_none());
    assert_eq!(args["dy"],-360);
    assert!(args.get("previous").is_none());
    assert_eq!(v.reading()["body_anchors"],1);
    v.dispatched("desktop_scroll",&args);
    assert!(!v.check("desktop_scroll",&args,&w));
    v.observed(true,Some(evidence::Layout::structured(&sample(1))));
    assert_eq!(v.before_scroll(&mut args).unwrap()["status"],"unchanged_or_limit");
    args["dy"]=json!(240);
    assert!(v.before_scroll(&mut args).is_none());
    v.dispatched("desktop_scroll",&args);
    v.observed(true,Some(evidence::Layout::structured(&sample(1).replace("routine archive","rescheduled to Friday").replace("400\">rescheduled to Friday","400\">new information"))));
    args["previous"]=json!({"thread_index":1,"boundary":true,"quotes":["information"]});
    assert_eq!(v.before_scroll(&mut args).unwrap()["ok"],true);
    assert!(!v.pending());
}

#[test]
fn unsafe_scroll_never_advances_a_thread() {
    let clean=Visit::new(window(),Plan::parse(&plan(),&window()).unwrap());
    assert_eq!(clean.scroll_gap()["status"],"list_scroll_blocked");
    assert!(!clean.pending());
    let w=window();
    let mut v=Visit::new(w.clone(),Plan::parse(&plan(), &w).unwrap());
    v.observed(true,Some(evidence::Layout::structured(&sample(0))));
    v.dispatched("desktop_click",&click(1));
    let mut args=json!({"hwnd":ID,"dy":-240,"x_norm":660,"y_norm":380});
    v.observed(true,Some(evidence::Layout::structured(&sample(2))));
    assert!(!v.check("desktop_scroll",&args,&w));
    assert_eq!(v.scroll_gap()["title_matched"],false);
    assert!(v.pending());
    v.observed(true,Some(evidence::Layout::structured(&sample(1))));
    assert!(v.check("desktop_scroll",&args,&w));
    args["x_norm"]=json!(130);
    assert!(!v.check("desktop_scroll",&args,&w));
    assert_eq!(v.scroll_gap()["execution_status"],"not_executed");
    assert_eq!(v.verify(&json!({"thread_index":1,"boundary":true,"quotes":[],"incomplete":true}))["ok"],false);
    assert!(v.check("desktop_click",&click(2),&w));
    assert!(!v.complete());
}

#[cfg(windows)]
#[test]
fn remembered_app_reuses_only_the_bounded_review_until_revoked() {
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
    let _reset=Reset;
    let run=|decision,question:&str,prompt,opens| {
        GRANT.set(Some(decision));
        OPENED.set(0);
        let mock=Model{stage:Mutex::new(0)};
        let cues=Mutex::new(Vec::new());
        let reply=run_agent_turn(root,question,&mut vec![],&Arc::new(AtomicBool::new(false)),&Default::default(),&mock,&|s|cues.lock().unwrap().push(s));
        let prefs=load_prefs(root);
        assert_eq!(cues.into_inner().unwrap().iter().any(|s|s==progress::Activity::ReviewConsent.label(&prefs.lang)),prompt);
        assert_eq!(OPENED.get(),opens,"{}",reply.status);
        assert_eq!(reply.ok,opens==2);
        assert_eq!(prefs.control_mode,"observe");
    };
    run(Choice::RememberReview,"Review unread items in fixture",true,2);
    // If the remembered path were not taken, the fixture would cancel.
    run(Choice::Cancel,"Prioritize unread messages",false,2);
    let entries=crate::consent::unread_apps::list(root);
    assert_eq!(entries.len(),1);
    let mut stop=KillSwitch::new(root);
    let app=crate::consent::unread_apps::App::identify(&window()).unwrap();
    stop.review_file=Some(app.file(root));
    assert!(!stop.is_triggered());
    assert!(crate::consent::unread_apps::revoke(root,entries[0]["id"].as_str().unwrap()));
    assert!(stop.is_triggered());
    run(Choice::Cancel,"Review unread items in fixture",true,0);
}

#[test]
fn independent_panel_pass_and_exact_reuse() {
    let w=window();
    let mut v=Visit::new(w.clone(),Plan::parse(&plan(),&w).unwrap());
    v.observed(true,Some(evidence::Layout::structured(&sample(0))));
    v.dispatched("desktop_click",&click(1));
    let (page,reused)=v.frame(&[1,2],|_|{
        let mut l=evidence::Layout::structured(&sample(1));
        l.alternate=Some(vec!["precisecardtitle".into(),"clientmeeting".into()]);
        Some(l)
    });
    assert!(!reused);
    v.observed(true,page);
    let (page,reused)=v.frame(&[1,2],|_|panic!("duplicate OCR"));
    assert!(reused);
    v.observed(true,page);
    assert!(v.offered(&v.tools()).unwrap().iter().all(|t|t["function"]["name"]!="desktop_capture_window"));
    let result=v.verify(&json!({"thread_index":1,"boundary":true,"quotes":["routine","client"]}));
    assert_eq!(result["body_anchors"],1);
    assert_eq!(result["ok"],false);
    let result=v.verify(&json!({"thread_index":1,"boundary":true,"quotes":["precise","client"]}));
    assert_eq!(result["ok"],true);
    assert_eq!(v.totals("test")["secondary_verified"],1);
    v.dispatched("desktop_click",&click(2));
    assert!(!v.frame(&[1,2],|_|None).1);
    assert!(!v.frame(&[1,3],|_|None).1);
}
#[test]
fn panel_evidence_never_rescues_wrong_title_or_duplicate(){
    for wrong in [true,false] {
        let w=window();
        let mut v=Visit::new(w.clone(),Plan::parse(&plan(),&w).unwrap());
        v.observed(true,Some(evidence::Layout::structured(&sample(0))));
        v.dispatched("desktop_click",&click(1));
        let mut layout=evidence::Layout::structured(&sample(if wrong{2}else{1}));
        let mut lines=vec!["routine".into(),"friday".into()];
        if !wrong {lines.push("routine".into());}
        layout.alternate=Some(lines);
        v.observed(true,Some(layout));
        assert_eq!(v.verify(&json!({"thread_index":1,"boundary":true,"quotes":["routine","Friday"]}))["ok"],false);
    }
}

#[test]
fn scope_needs_approved_list_and_stops_at_edge() {
    let w=window();
    let mut args=json!({"hwnd":ID,"threads":[],"expected_total":3});
    assert!(Plan::parse(&args,&w).is_none());
    args["list_region"]=json!([80,110,800,980]);
    assert!(Plan::parse(&args,&w).is_none());
    args["list_region"]=json!([80,110,320,980]);
    let mut v=Visit::new(w.clone(),Plan::parse(&args,&w).unwrap());
    let page=evidence::Layout::structured("<item xy=\"130,205\">first</item>\n<item xy=\"130,304\">second</item>\n<item xy=\"130,403\">third</item>");
    let mut roll=json!({"hwnd":ID,"area":"list","dy":900,"x_norm":888,"y_norm":500});
    assert!(!v.check("desktop_scroll",&roll,&w));
    v.observed(true,Some(page.clone()));
    assert!(!v.complete());
    assert!(v.check("desktop_scroll",&roll,&w));
    v.before_scroll(&mut roll);
    assert_eq!(roll["dy"],240);
    assert_eq!(roll["x_norm"],200);
    v.dispatched("desktop_scroll",&roll);
    v.observed(true,Some(page));
    assert!(!v.check("desktop_scroll",&roll,&w));
    assert!(v.list_hint().contains("dy=-120 up"));
    roll["dy"]=json!(-240);
    assert!(v.check("desktop_scroll",&roll,&w));
    roll["pages"]=json!(2);
    assert!(!v.check("desktop_scroll",&roll,&w));
    assert!(!v.tools().iter().any(|t|t["function"]["name"]=="desktop_click"));
}

#[test]
fn multi_page_scope_never_promotes_partial_read() {
    let w=window();
    let mut v=Visit::new(w.clone(),Plan::parse(&json!({"hwnd":ID,"threads":[],"expected_total":4,"list_region":[70,110,320,980]}),&w).unwrap());
    let page=evidence::Layout::structured("<item xy=\"130,200\">Alpha</item>\n<badge xy=\"100,200\">2</badge>\n<item xy=\"130,300\">Beta</item>\n<badge xy=\"100,300\">1</badge>\n<item xy=\"130,400\">Gamma</item>");
    v.observed(true,Some(page));
    assert_eq!(v.register(&plan())["new_indices"],json!([1,2]));
    assert_eq!(v.register(&plan())["ok"],false);
    assert!(v.needs_focus(false));
    assert!(!v.needs_focus(true));
    assert_eq!(v.scope()["unlocated"],1);
    let mut extra=json!({"hwnd":ID,"threads":[{"label":"Gamma","unread":1,"x_norm":130,"y_norm":400}]});
    assert_eq!(v.register(&extra)["ok"],false);
    v.dispatched("desktop_click",&json!({"hwnd":ID,"thread_index":1,"x_norm":130,"y_norm":200}));
    v.observed(true,Some(evidence::Layout::structured("<title xy=\"410,56\">Alpha</title>\n<row xy=\"425,310\">archive routine</row>\n<row xy=\"425,400\">revised schedule</row>")));
    assert_eq!(v.register(&extra)["ok"],false);
    assert_eq!(v.verify(&json!({"thread_index":1,"boundary":true,"quotes":["archive","schedule"]}))["ok"],true);
    assert_eq!(v.scope()["verified_messages"],2);
    assert!(!v.complete());
    v.observed(true,Some(evidence::Layout::structured("<item xy=\"130,400\">Gamma</item>\n<badge xy=\"100,400\">1</badge>")));
    extra["threads"][0]["unread"]=json!(2);
    assert_eq!(v.register(&extra)["ok"],false);
    extra["threads"][0]["unread"]=json!(1);
    assert_eq!(v.register(&extra)["new_indices"],json!([3]));
    assert!(!v.discovery());
    assert!(!v.complete());
    assert_eq!(v.scope()["verified_messages"],2);
}

#[test]
fn already_open_requires_matching_header_and_live_badge(){
    let mut args=plan();
    args["threads"].as_array_mut().unwrap().truncate(1);
    let w=window();
    let mut v=Visit::new(w.clone(),Plan::parse(&args,&w).unwrap());
    let list="<item xy=\"130,200\">Alpha</item>\n<badge xy=\"100,200\">2</badge>";
    v.observed(true,Some(evidence::Layout::structured(list)));
    assert!(!v.adopt_visible());
    let title="<title xy=\"410,56\">Alpha</title>";
    v.observed(true,Some(evidence::Layout::structured(title)));
    assert!(!v.adopt_visible());
    v.observed(true,Some(evidence::Layout::structured(&format!("{list}\n{title}"))));
    assert!(v.adopt_visible());
    assert!(v.pending());
    assert!(!v.check("desktop_click",&click(1),&w));
}

#[test]
fn fresh_rebind(){
    let w=window();
    let mut args=plan();
    args["expected_total"]=json!(4);
    args["list_region"]=json!([70,110,320,980]);
    let mut v=Visit::new(w.clone(),Plan::parse(&args,&w).unwrap());
    v.observed(true,Some(evidence::Layout::default()));
    assert!(v.ready().is_empty());
    let moved=sample(0).replace(",200",",430");
    v.observed(true,Some(evidence::Layout::structured(&moved)));
    let mut a=click(1);
    assert!(v.locate(&mut a));
    assert_eq!(a["y_norm"],430);
    v.observed(true,Some(evidence::Layout::structured(&(moved+"\n<item xy=\"130,500\">Alpha</item>"))));
    assert!(!v.locate(&mut a));
}
#[test]
fn resume_no_replay(){
    let w=window();
    let mut v=Visit::new(w.clone(),Plan::parse(&plan(),&w).unwrap());
    let root=std::env::temp_dir().join(format!("bp-resume-{}",std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    v.journal=Some(folio::Journal::open(&root,77,false,false));
    v.observed(true,Some(evidence::Layout::structured(&sample(0))));
    v.dispatched("desktop_click",&click(1));v.checkpoint();
    let mut next=Visit::new(w.clone(),Plan::parse(&plan(),&w).unwrap());
    next.journal=Some(folio::Journal::open(&root,77,false,true));
    next.observed(true,Some(evidence::Layout::structured(&sample(0))));
    assert_eq!(next.ready(),vec![2]);
    assert!(!next.locate(&mut click(1)));
    assert!(!next.check("desktop_click",&click(1),&w));
    assert_eq!(next.scope()["verified_messages"],0);
    std::fs::remove_file(root.join("task-reading.dpapi")).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn proposal_center_is_not_a_live_label_anchor(){
    let w=window();
    let mut proposed=plan();
    proposed["threads"][0]["x_norm"]=json!(213);
    let mut v=Visit::new(w.clone(),Plan::parse(&proposed,&w).unwrap());
    v.observed(true,Some(evidence::Layout::structured(&sample(0))));
    assert_eq!(v.ready(),vec![1,2]);
    let mut a=click(1);
    assert!(v.locate(&mut a));
    assert_eq!(a["x_norm"],136);
    // Once bound, a lateral displacement to a different list is unsafe.
    v.observed(true,Some(evidence::Layout::structured(&sample(0).replace("130,200","190,200"))));
    assert!(!v.locate(&mut a));
    let mut b=Visit::new(w.clone(),Plan::parse(&proposed,&w).unwrap());
    b.observed(true,Some(evidence::Layout::default()));
    assert!(b.ready().is_empty());
    b.observed(true,Some(evidence::Layout::structured(&sample(0))));
    assert_eq!(b.ready(),vec![1,2]);
}

#[test]
fn sweep_distinguishes_proposed_rows_and_shrinks_steps_after_a_gap() {
    let w = window();
    let args = json!({"hwnd":ID,"threads":[],"expected_total":3,"list_region":[80,110,320,980]});
    let mut v = Visit::new(w.clone(),Plan::parse(&args,&w).unwrap());
    assert!(!v.summary(false).contains("0/0"));
    let page = |prefix:&str| evidence::Layout::structured(&format!("<item xy=\"130,205\">{prefix}one</item>\n<item xy=\"130,304\">{prefix}two</item>\n<item xy=\"130,403\">{prefix}three</item>"));
    v.observed(true,Some(page("first")));
    let mut roll=json!({"hwnd":ID,"area":"list","dy":-480});
    v.before_scroll(&mut roll);
    assert_eq!(roll["dy"],-240);
    v.dispatched("desktop_scroll",&roll);
    v.observed(true,Some(page("second")));
    assert_eq!(v.scope()["list_gap"],true);
    v.before_scroll(&mut roll);
    assert_eq!(roll["dy"],-120);
    assert!(v.list_hint().contains("overlap"));
    let mut v=Visit::new(w.clone(),Plan::parse(&plan(),&w).unwrap());
    v.observed(true,Some(evidence::Layout::default()));
    assert_eq!(v.scope()["unbound_messages"],v.scope()["registered_messages"]);
    assert!(v.summary(true).contains("row unconfirmed"));
}

// Explicitly invoked only by check_review_turn.py against its own isolated blank tab.
// No consent injection code is compiled into a candidate or a release.
#[test]
#[ignore = "requires a disposable local CDP tab"]
fn rc5_web_review_turn() {
    struct Stub { stage:Mutex<usize>, target:String, choice:Choice }
    impl ChatTransport for Stub {
        fn post_chat(&self,_:&BrainConfig,payload:&Value)->Result<Value,String>{
            let stage=*self.stage.lock().unwrap();
            let offered=|name:&str|payload["tools"].as_array().is_some_and(|a|a.iter().any(|t|t["function"]["name"]==name));
            let tool=|name:&str,args:Value| {
                assert!(offered(name),"missing {name} at {stage}");
                json!({"role":"assistant","content":"","tool_calls":[{"id":format!("w{stage}"),"type":"function","function":{"name":name,"arguments":args.to_string()}}]})
            };
            let snap=||tool("web_bg_snapshot",json!({}));
            let msg=match stage {
                0=>{assert!(!offered("web_bg_click"));snap()}
                1=>{
                    let text=payload["messages"].to_string();
                    assert!(text.contains(&self.target) && !offered("web_bg_click"));
                    tool("web_bg_review",json!({"target_id":self.target,"review_ids":["b2","b3"]}))
                }
                2 if self.choice==Choice::Preview=>snap(),
                3 if self.choice==Choice::Preview=>{
                    assert!(!offered("web_bg_review") && !offered("web_bg_click"));
                    json!({"role":"assistant","content":"Two visible unread rows."})
                }
                2|4=>{
                    assert_eq!(self.choice,Choice::Once);
                    assert!(!offered("desktop_click") && !offered("web_bg_type"));
                    tool("web_bg_click",json!({"target_id":self.target,"element_id":if stage==2{"b2"}else{"b3"}}))
                }
                3|5=>snap(),
                6..=8=>json!({"role":"assistant","content":"会务组 1 条 EQ29，出库组 2 条 PK91、PK83。"}),
                _=>panic!("unexpected step {stage}")
            };
            *self.stage.lock().unwrap()=stage+1;
            Ok(json!({"choices":[{"message":msg}]}))
        }
    }
    let target=std::env::var("BOB_TEST_TAB_ID").unwrap();
    assert!(target.len()==32 && target.bytes().all(|c|c.is_ascii_hexdigit()));
    for choice in [Choice::Cancel,Choice::Preview,Choice::Once] {
        let dir=tempfile::tempdir().unwrap();
        let root=dir.path();
        fs::write(root.join("brain_config.json"),json!({"provider":"fixture","model":"fixture","base_url":"http://127.0.0.1","api_key":"mock","max_steps":18}).to_string()).unwrap();
        fs::write(root.join("hud_prefs.json"),json!({"browser_mode":"cdp_edge","control_mode":"observe"}).to_string()).unwrap();
        crate::hitl::install(Default::default());
        WEB_GRANT.set(Some(choice));
        let stub=Stub{stage:Mutex::new(0),target:target.clone(),choice};
        let reply=run_agent_turn(root,"仅用后台网页逐个打开未读消息，列出每组取件号，不回复。",&mut Vec::new(),&Arc::new(AtomicBool::new(false)),&Default::default(),&stub,&|_|{});
        WEB_GRANT.set(None);
        eprintln!("Choice {choice:?}, stage {}, status {}, steps {:?}",*stub.stage.lock().unwrap(),reply.status,reply.steps);
        assert_eq!(load_prefs(root).control_mode,"observe");
        match choice {
            Choice::Cancel=>assert!(!reply.ok && *stub.stage.lock().unwrap()==2),
            Choice::Preview=>assert_eq!(reply.status,"web_preview"),
            _=>assert!(reply.ok && reply.steps.iter().filter(|n|*n=="web_bg_click").count()==2 && reply.status=="ok"),
        }
    }
}
