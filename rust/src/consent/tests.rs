use super::*;
use crate::safety::{ActionGate, ActionRequest};
use std::fs;

#[test]
fn once_is_local_to_one_turn_and_does_not_change_the_profile() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let ks = KillSwitch::new(root);
    let mut turn = Turn::new("看微信");
    assert_eq!(ks.input_gate().control_mode, "observe");
    turn.authorize(root, &ks, || Choice::Once, || false)
        .unwrap();
    turn.authorize(root, &ks, || panic!("asked twice"), || false)
        .unwrap();
    turn.run(root, || {
        let gate = ks.input_gate();
        assert!(gate.check_control_mode("desktop_focus_window").is_none());
        let request = |a: &str| ActionRequest {
            action: a.into(),
            channel: "desktop".into(),
            origin_or_process: "Weixin.exe".into(),
            ..Default::default()
        };
        assert!(gate.evaluate(&request("focus_window"), false).allowed);
        for name in [
            "desktop_click",
            "desktop_type",
            "read_ui_tree",
            "send_message",
            "payment_confirm",
        ] {
            assert!(!gate.evaluate(&request(name), false).allowed);
        }
        std::thread::scope(|s| {
            s.spawn(|| assert_eq!(ActionGate::from_state_root(root).control_mode, "observe"));
        });
    });
    assert!(!root.join("hud_prefs.json").exists());
    assert_eq!(ks.input_gate().control_mode, "observe");
    assert_eq!(
        Turn::default().authorize(root, &ks, || Choice::Cancel, || false),
        Err("permission_cancelled")
    );
}
#[test]
fn remember_preserves_p22d_files_and_does_not_grant_external_overrides() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for file in [
        "models.json",
        "brain_config.json",
        "model_catalog_cache.json",
        "onboarding_seen",
        "habits.json",
    ] {
        fs::write(
            root.join(file),
            br#"{"supports_vision":false,"custom":"fixture"}"#,
        )
        .unwrap();
    }
    let path = root.join("hud_prefs.json");
    fs::write(&path,br#"{"wechat_mode":"readonly","browser_mode":"user_edge","control_mode":"observe","extension":[1,2]}"#).unwrap();
    let ks = KillSwitch::new(root);
    Turn::default()
        .authorize(root, &ks, || Choice::Remember, || false)
        .unwrap();
    Turn::default()
        .authorize(root, &ks, || panic!("already remembered"), || false)
        .unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(saved["extension"], json!([1, 2]));
    assert_eq!(saved["browser_mode"], "user_edge");
    assert_eq!(saved["wechat_mode"], "readonly");
    assert_eq!(saved["control_mode"], "copilot");
    for file in [
        "models.json",
        "brain_config.json",
        "model_catalog_cache.json",
        "onboarding_seen",
        "habits.json",
    ] {
        assert_eq!(
            fs::read(root.join(file)).unwrap(),
            br#"{"supports_vision":false,"custom":"fixture"}"#
        );
    }
    assert!(crate::safety::reject_external_grant(
        "desktop_focus_window",
        &json!({"human_confirmed":true})
    )
    .is_some());
    save_prefs_patch(root, json!({"control_mode":"observe"}).as_object().unwrap()).unwrap();
    assert_eq!(ks.input_gate().control_mode, "observe");
}
#[test]
fn interruption_and_unreadable_prefs_fail_closed() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let ks = KillSwitch::new(root);
    let path = root.join("hud_prefs.json");
    fs::write(&path, b"invalid").unwrap();
    assert_eq!(
        Turn::default().authorize(root, &ks, || Choice::Remember, || false),
        Err("permission_save_failed")
    );
    assert_eq!(fs::read(&path).unwrap(), b"invalid");
    let answer = Turn::default().authorize(
        root,
        &ks,
        || {
            ks.trigger("fixture").unwrap();
            Choice::Remember
        },
        || false,
    );
    assert_eq!(answer, Err("cancelled"));
    assert_eq!(fs::read(&path).unwrap(), b"invalid");
}
#[test]
fn teaching_and_screen_scope_are_derived_only_from_current_request() {
    assert!(Turn::new("教我怎么画图").teaching);
    assert!(!Turn::new("帮我执行").teaching);
    assert!(!Turn::new("查看微信，别截取整个屏幕").whole_screen);
    assert!(Turn::new("请帮我看看整个屏幕").whole_screen);
    assert!(!Turn::new("读取微信最新消息").whole_screen);
    for mode in ["observe", "tutor", "copilot", "auto"] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        save_prefs_patch(root, json!({"control_mode":mode}).as_object().unwrap()).unwrap();
        let ks = KillSwitch::new(root).for_teaching();
        assert_eq!(ks.input_gate().control_mode, "tutor");
        assert_eq!(load_prefs(root).control_mode, mode);
    }
}

#[test]
fn restored_without_foreground_allows_a_bound_read_only() {
    let mut r = json!({"ok":false,"status":"focus_not_confirmed","restore_requested":true,
        "window_restored":true,"next_action":"read_same_window_only"});
    assert!(can_read_restored(&r));
    for code in [
        "denied",
        "target_changed",
        "paused_user_busy",
        "focus_lost",
        "emergency_stopped",
    ] {
        r["status"] = json!(code);
        assert!(!can_read_restored(&r));
    }
    r["status"] = json!("focus_not_confirmed");
    r["window_restored"] = json!(false);
    assert!(!can_read_restored(&r));
}

#[test]
fn visible_search_does_not_require_a_work_browser() {
    assert!(Turn::new("去 Google 搜索这句话").prefer_default_browser);
    assert!(Turn::new("打开链接").prefer_default_browser);
    assert!(Turn::new("请在 Google 搜索一下，看看能发现什么").inspect_search);
    assert!(!Turn::new("只打开 Google 搜索页面").inspect_search);
    assert!(!Turn::new("后台用 Google 搜索").inspect_search);
    assert!(!Turn::new("打开链接").inspect_search);
    assert!(!Turn::new("在后台用 Google 搜索").prefer_default_browser);
    assert!(!Turn::new("搜索本地文件").prefer_default_browser);
    assert!(!Turn::new("给 Google Sheets 新增一列").prefer_default_browser);
    assert!(Turn::new("请到 Bing 搜索").prefer_default_browser);
}

#[test]
fn one_tab_search_reserves_return_for_runtime() {
    let mut turn = Turn::new("去 Google 搜索一下看能发现什么。只打开一个新的 Google 搜索标签页，完成后把焦点交回原窗口。");
    assert!(turn.inspect_search && turn.return_requested && turn.single_tab);
    assert!(!turn.reserved_search_action("desktop_focus_window"));
    assert!(!turn.reserved_search_action("browser_open_url"));
    turn.search_dispatched = true;
    assert!(turn.reserved_search_action("desktop_focus_window"));
    assert!(turn.reserved_search_action("browser_open_url"));
    assert!(!turn.reserved_search_action("desktop_zoom_crop"));
    assert!(!Turn::new("只打开 Google 搜索页面").inspect_search);
    assert!(!Turn::new("Google 搜索，只打开一个新标签，留在浏览器").inspect_search);
    assert!(!Turn::new("Google 搜索，不要切回原窗口").return_requested);
    assert!(Turn::new("Google search in just one new tab and return focus").inspect_search);
}

#[test]
fn compound_and_quoted_instructions_do_not_drop_the_goal() {
    assert!(!Turn::new("请查找“教我操作”这个按钮").teaching);
    assert!(Turn::new("教我查找“搜索”按钮").teaching);
    assert!(!Turn::new("在文档中找「去Google搜索」").web_requested);
    assert!(!Turn::new("只打开谷歌首页，然后搜索示例并总结").open_only);
    assert!(Turn::new("只打开 Google 搜索页面").open_only);
    assert!(!Turn::new("不要在后台，请使用日常浏览器谷歌搜索").open_only);
    assert!(Turn::new("不要在后台，请使用日常浏览器谷歌搜索").prefer_default_browser);
    assert!(!Turn::new("查找“看看整个屏幕”").whole_screen);
    assert!(!Turn::new("微信局部末条，不要搜索").web_requested);
}
