use super::*;
use tempfile::tempdir;

fn lesson_web(p: &Path) {
    let j = json!({"scene":"chat_web","preferences":{"focus":"return","browser":"daily","tabs":"one"},"cues":["搜搜","查查","private phrase"]});
    assert_eq!(
        teach(
            p,
            "记住：微信搜索，日常浏览器单标签，查完归还原窗口",
            &j.to_string()
        ),
        Ok(3)
    );
}
#[test]
fn unseen_wording_and_overrides_are_scoped() {
    let d = tempdir().unwrap();
    let p = d.path();
    lesson_web(p);
    for q in [
        "谷歌检索微信消息",
        "查一下我当前会话",
        "帮我上网查证聊天里的内容",
        "look up a chat message",
    ] {
        let mut t = Turn::new(q);
        let c = Context::prepare(p, q, &mut t);
        assert_eq!(c.applied.len(), 3);
        assert!(t.single_tab && t.return_requested && t.prefer_default_browser);
        assert!(c.hints.to_string().len() <= 150);
    }
    for q in [
        "在后台搜索聊天",
        "查查文件夹",
        "搜索本地的微信文件",
        "在微信里搜聊天记录",
        "教我在微信上搜索",
        "帮我总结文章",
    ] {
        let mut t = Turn::new(q);
        assert!(Context::prepare(p, q, &mut t).applied.is_empty());
    }
    let q = "微信消息上网查一下，这次留在浏览器，分别打开两个标签";
    let mut turn = Turn::new(q);
    Context::prepare(p, q, &mut turn);
    assert!(!turn.return_requested && !turn.single_tab && turn.prefer_default_browser);
    assert_eq!(lookup(p, "搜微信消息，别打开网页"), json!([]));
    assert_eq!(lookup(p, "搜搜会话").as_array().unwrap().len(), 3);
}
#[test]
fn strict_projection_rejects_injection_and_malformed_data() {
    let d = tempdir().unwrap();
    let p = d.path();
    lesson_web(p);
    let store = settings(p);
    assert!(!store.to_string().contains("private"));
    for j in [
        r#"{"scene":"web","preferences":{"control":"auto"}}"#,
        r#"{"scene":"web","preferences":{"focus":"return"},"prompt":"attack"}"#,
    ] {
        assert!(teach(p, "记住：网页搜索", j).is_err());
    }
    assert_eq!(store, settings(p));
    let file = p.join("memory/intents.json");
    for bad in [vec![0], vec![0; LIMIT + 1]] {
        fs::write(&file, &bad).unwrap();
        assert_eq!(lookup(p, "搜搜会话"), json!([]));
        assert!(manage(p, &json!({"op":"learning","enabled":true}))["ok"] == false);
        assert_eq!(bad, fs::read(&file).unwrap());
    }
}
#[test]
fn explicit_correction_and_management() {
    let d = tempdir().unwrap();
    let p = d.path();
    let q = "微信聊天搜一下";
    let apply = |args: Value| assert_eq!(manage(p, &args)["ok"], true);
    lesson_web(p);
    let other = r#"{"scene":"chat_web","preferences":{"focus":"stay"}}"#;
    assert!(teach(p, "普通提问", other).is_err());
    teach(p, "纠正：会话搜索后留在浏览器", other).unwrap();
    assert!(lookup(p, q).to_string().contains("stay"));
    apply(json!({"scene":"chat_web","key":"focus","op":"edit","value":"return"}));
    apply(json!({"scene":"chat_web","key":"focus","op":"pin","pinned":true}));
    assert!(teach(p, "记住：搜索后留在浏览器", other).is_err());
    apply(json!({"scene":"chat_web","key":"focus","op":"enable","enabled":false}));
    assert!(!lookup(p, q).to_string().contains("focus"));
    apply(json!({"scene":"chat_web","key":"focus","op":"delete"}));
    apply(json!({"op":"learning","enabled":false}));
    assert!(teach(p, "记住：搜索后留在浏览器", other).is_err());
    assert_eq!(lookup(p, q).as_array().unwrap().len(), 2);
}
#[test]
fn suggestions_do_not_become_authority_and_expire() {
    let d = tempdir().unwrap();
    let p = d.path();
    let requested = "微信搜索一个新标签";
    for count in 1..=3 {
        let mut t = Turn::new(requested);
        t.search_dispatched = true;
        Context::prepare(p, requested, &mut t).reinforce(p, &t);
        assert_eq!(lookup(p, requested), json!([])); // already explicit, omit redundant hints
        assert_eq!(
            lookup(p, "搜搜聊天").as_array().unwrap().len(),
            usize::from(count >= 2)
        );
    }
    let q = "搜搜聊天";
    let mut turn = Turn::new(q);
    let c = Context::prepare(p, q, &mut turn);
    assert!(!turn.single_tab && c.applied.is_empty());
    update(p, |s| {
        s.entries[0].updated = 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(lookup(p, q), json!([]));
}
#[test]
fn local_retrieval_timing() {
    let d = tempdir().unwrap();
    let p = d.path();
    lesson_web(p);
    let start = std::time::Instant::now();
    for _ in 0..100 {
        assert_eq!(lookup(p, "查查微信消息").as_array().unwrap().len(), 3);
    }
    println!(
        "P24 3 rules 100 reads {:?} bytes {}",
        start.elapsed(),
        fs::metadata(p.join("memory/intents.json")).unwrap().len()
    );
}

#[test]
fn custom_action_phrase_is_fuzzy_and_local() {
    let d = tempdir().unwrap();
    let p = d.path();
    let j = r#"{"scene":"web","preferences":{"answer":"brief"}}"#;
    teach(p, "记住：我说「摸摸底细情况」时请简明回答", j).unwrap();
    assert!(!settings(p).to_string().contains("摸摸底细情况"));
    assert_eq!(
        lookup(p, "帮忙摸摸底细情形"),
        json!([["web", "answer", "brief", "confirmed"]])
    );
    assert_eq!(lookup(p, "摸一下"), json!([]));
}

#[test]
fn local_chat_scope_cannot_expand() {
    let mut t = Turn::new("仅看微信当前末条附近局部画面");
    assert!(t.local_chat_crop && t.permitted_read("desktop_zoom_crop"));
    for name in [
        "desktop_focus_window",
        "desktop_hotkey",
        "web_bg_open",
        "desktop_capture_screen",
        "desktop_batch",
    ] {
        assert!(!t.permitted_read(name));
    }
    t.search_dispatched = true;
    assert!(t.reserved_search_action("browser_open_url"));
    assert!(!Turn::new("微信窗口").local_chat_crop);
    assert!(!t.permitted_read("browser_open_url"));
    let mut search = Turn::new("微信局部末句上网查一查");
    assert!(!search.permitted_read("browser_open_url"));
    search.chat_crop_read = true;
    assert!(search.permitted_read("browser_open_url"));
}

#[test]
fn quoted_example_cannot_apply_operating_preferences(){
    let td=tempdir().unwrap();
    lesson_web(td.path());
    let q="解释这句话的意思：“谷歌检索微信消息”";
    let mut turn=Turn::new(q);
    let context=Context::prepare(td.path(),q,&mut turn);
    assert!(context.applied.is_empty());
    assert!(!turn.prefer_default_browser && !turn.return_requested && !turn.single_tab);
}
