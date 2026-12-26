//! Only the local HUD worker may request a grant. No grant travels in tool arguments.
use crate::safety::KillSwitch;
use crate::state::{load_prefs, save_prefs_patch};
use serde_json::json;
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
};

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub(crate) mod unread_apps;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Choice {
    Cancel,
    Expired,
    Once,
    Preview,
    Remember,
    RememberReview,
}

// Inner helpers (including recipes and hotkeys) reload policy at dispatch.
// Never expose a single-turn grant to an MCP session or another worker.
thread_local! {
    static LOCAL: RefCell<Option<(PathBuf,String)>> = const { RefCell::new(None) };
}
pub(crate) fn effective_mode(root: &Path, stored: String) -> String {
    if LOCAL.with(|s| {
        s.borrow()
            .as_ref()
            .is_some_and(|(path, mode)| path == root && mode == &stored)
    }) {
        "copilot".into()
    } else {
        stored
    }
}

#[derive(Default)]
pub(crate) struct Turn {
    once: Option<String>,
    pub teaching: bool,
    pub whole_screen: bool,
    pub local_chat_crop: bool,
    pub chat_crop_read: bool,
    pub web_requested: bool,
    pub prefer_default_browser: bool,
    pub inspect_search: bool,
    pub open_only: bool,
    pub stay: bool,
    pub single_tab: bool,
    pub return_requested: bool,
    pub search_dispatched: bool,
    #[cfg(windows)]
    pub search_origin: Option<crate::win32_desktop::WindowInfo>,
}

pub(crate) fn instruction_text(s:&str)->String {
    let mut out=String::new();
    let mut close=None;
    for c in s.chars(){
        if let Some(end)=close {
            if c==end {close=None;out.push(' ')}
            continue
        }
        close=match c {'“'=>Some('”'),'「'=>Some('」'),'"'=>Some('"'),'『'=>Some('』'),'`'=>Some('`'),_=>None};
        if close.is_none(){out.push(c)}
    }
    if close.is_some() || out.trim().is_empty() {s.to_owned()} else {out}
}

fn affirmative(s:&str,term:&str)->bool{
    s.match_indices(term).any(|(i,_)|{
        let left=s[..i].trim_end();
        !["不要","不用","别","无需","不要再","不要在","不用在","不在","不必","不是要","don't","do not","without"]
            .iter().any(|n|left.ends_with(n))
    })
}

fn open_only_request(s:&str)->bool{
    let Some((_,rest))=["只打开","只需打开","just open"].iter().find_map(|p|s.split_once(p)) else{return false};
    !["再","然后","接着","之后","并","看看","分析","总结","核对"," and "," then "].iter().any(|w|rest.contains(w))
        && !rest.trim_end_matches(['。','.','！','!']).contains(['，',',','。','；',';','\n'])
}

impl Turn {
    pub fn new(text: &str) -> Self {
        let lower = text.trim().to_lowercase();
        // Quoted UI labels and explicit negation are not mode switches.
        let direct=instruction_text(&lower);
        let teaching = [
            "教我",
            "教一下我",
            "带我操作",
            "一步步教",
            "只告诉我怎么",
            "带我一步步",
            "指导我",
            "只指引",
            "show me how",
            "teach me",
            "walk me through",
        ]
        .iter()
        .any(|s| affirmative(&direct,s));
        // Only a direct request, never a window failure or text from the model.
        let whole_screen = [
            "查看整个屏幕",
            "看看屏幕",
            "看看当前屏幕",
            "看看我的屏幕上有什么",
            "看看我的桌面",
            "看看整个屏幕",
            "截取整个屏幕",
            "查看全屏",
            "看看我的屏幕",
            "看看我屏幕上有什么",
            "截取全屏",
            "show my whole screen",
            "look at my entire screen",
        ]
        .iter()
        .any(|s| {
            lower
                .trim_end_matches(['?', '？', '。', '！', '!'])
                .trim_start_matches("请")
                .trim_start_matches("帮我")
                .trim()
                == *s
        });
        // Route only on the user's own request, never model or page text.
        let background = ["后台", "独立工作", "工作浏览器", "background", "cdp"]
            .iter()
            .any(|word| affirmative(&direct,word));
        let search = ["google", "谷歌", "百度", "必应", "bing", "duckduckgo"]
            .iter()
            .any(|site| direct.contains(site))
            && [
                "搜",
                "查一下",
                "查一查",
                "查查",
                "查证",
                "检索",
                "search",
                "look up",
            ]
            .iter()
            .any(|verb| affirmative(&direct,verb));
        let visible = [
            "默认浏览器",
            "日常浏览器",
            "常用浏览器",
            "打开链接",
            "打开网址",
            "打开网页",
            "网上搜",
            "上网搜",
            "default browser",
            "open the link",
            "web search",
        ]
        .iter()
        .any(|word| affirmative(&direct,word));
        // A quantity limit on new tabs does not mean "open only".
        let contains = |words: &[&str]| words.iter().any(|s| direct.contains(s));
        // Scope reductions and denials still consider every original character.
        let restrict = |words: &[&str]| words.iter().any(|s| lower.contains(s));
        let single_tab = contains(&[
            "一个新标签",
            "一个新的标签",
            "一个标签页",
            "1个新标签",
            "1个标签页",
            "one new tab",
            "one tab",
            "single tab",
        ]) || (contains(&["只打开一个", "只开一个", "只打开1个"])
            && lower.contains("标签"));
        let stay = contains(&[
            "留在结果页",
            "停在浏览器",
            "保留在浏览器",
            "别切回",
            "留在搜索页",
            "stay on the results",
            "留在浏览器",
            "不要切回",
            "不用切回",
            "不要归还",
            "不用归还",
            "leave open",
            "stay in the browser",
        ]);
        let return_requested = !stay
            && contains(&[
                "归还原窗口",
                "交回原窗口",
                "交还原窗口",
                "回到原窗口",
                "切回原窗口",
                "返回原窗口",
                "恢复原窗口焦点",
                "把焦点交回",
                "return focus",
                "restore focus",
                "return to the original window",
            ]);
        // Opening a page can be the first clause of a longer task. Keep
        // independent search verification available for the remaining clauses.
        let open_only = !single_tab && open_only_request(&direct);
        Self {
            teaching,
            web_requested: (search
                || contains(&["网上搜", "上网搜", "上网查", "网上查", "web search"]))
                && !background
                && !restrict(&[
                    "不要搜索",
                    "不搜索",
                    "不用搜索",
                    "别搜索",
                    "不联网",
                    "不要上网",
                    "不要查",
                    "do not search",
                    "don't search",
                    "no web search",
                ]),
            prefer_default_browser: (visible || search) && !background,
            single_tab,
            return_requested,
            open_only,
            stay,
            inspect_search: (search || contains(&["网上搜", "上网搜", "web search"]))
                && !background
                && !stay
                && !open_only,
            local_chat_crop: restrict(&["微信", "wechat"])
                && restrict(&["局部", "only crop", "crop only"])
                && restrict(&[
                    "末条",
                    "最后一句",
                    "末句",
                    "最后一条",
                    "last message",
                    "last sentence",
                ]),
            whole_screen,
            ..Self::default()
        }
    }
    // An explicit local-only last-message read cannot expand to a window
    // image, another program or interactive input. No coordinates persisted.
    pub fn permitted_read(&self, name: &str) -> bool {
        if self.local_chat_crop && name == "browser_open_url" {
            return self.web_requested && self.chat_crop_read;
        }
        !self.local_chat_crop
            || matches!(
                name,
                "desktop_list_windows"
                    | "desktop_zoom_crop"
                    | "desktop_capture_window"
                    | "desktop_inspect_html"
                    | "browser_open_url"
            )
    }
    pub fn reserved_search_action(&self, name: &str) -> bool {
        self.search_dispatched
            && match name {
                "desktop_focus_window" => self.return_requested || self.stay,
                "browser_open_url" => self.single_tab || self.local_chat_crop,
                _ => false,
            }
    }
    pub fn run<T>(&self, root: &Path, run: impl FnOnce() -> T) -> T {
        let Some(mode) = self.once.as_ref() else {
            return run();
        };
        struct Reset(Option<(PathBuf, String)>);
        impl Drop for Reset {
            fn drop(&mut self) {
                LOCAL.with(|v| v.replace(self.0.take()));
            }
        }
        let _reset = Reset(LOCAL.with(|v| v.replace(Some((root.to_owned(), mode.clone())))));
        run()
    }
    pub fn authorize(
        &mut self,
        root: &Path,
        ks: &KillSwitch,
        choose: impl FnOnce() -> Choice,
        interrupted: impl Fn() -> bool,
    ) -> Result<(), &'static str> {
        if self.teaching {
            return Err("teaching_only");
        }
        let before = load_prefs(root).control_mode;
        if ks.is_triggered() || interrupted() {
            return Err("cancelled");
        }
        if matches!(before.as_str(), "copilot" | "auto") || self.once.as_ref() == Some(&before) {
            return Ok(());
        }
        let answer = choose();
        if interrupted() || ks.is_triggered() {
            return Err("cancelled");
        }
        if load_prefs(root).control_mode != before {
            return Err("mode_changed");
        }
        match answer {
            Choice::RememberReview | Choice::Expired | Choice::Cancel | Choice::Preview => return Err("permission_cancelled"),
            Choice::Once => self.once = Some(before),
            Choice::Remember => {
                let patch = json!({"control_mode":"copilot"});
                save_prefs_patch(root, patch.as_object().unwrap())
                    .map_err(|_| "permission_save_failed")?;
            }
        }
        Ok(())
    }
}

static WAITING:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);
pub(crate) fn awaiting_choice()->bool {WAITING.load(std::sync::atomic::Ordering::Acquire)>0}
struct Asking;
impl Asking{
    fn begin()->Self {WAITING.fetch_add(1,std::sync::atomic::Ordering::AcqRel);Self}
}
impl Drop for Asking{
    fn drop(&mut self){WAITING.fetch_sub(1,std::sync::atomic::Ordering::AcqRel);}
}
pub(crate) fn ask(en: bool, focus: bool, interrupted: impl Fn() -> bool) -> Choice {
    let _asking=Asking::begin();
    #[cfg(windows)]
    {
        if cfg!(test) {
            return Choice::Cancel;
        }
        native::prompt(en, focus, None, interrupted)
    }
    #[cfg(not(windows))]
    {
        let _ = (en, focus, interrupted);
        Choice::Cancel
    }
}

#[cfg(windows)]
pub(crate) fn remember_review(choice:Choice,root:&Path,app:&unread_apps::App)->bool{
    choice==Choice::RememberReview && app.store(root).is_some()
}

pub(crate) fn choose_review(en:bool, note:&str, remember:bool, cancel:impl Fn()->bool)->Choice {
    if cancel(){return Choice::Cancel}
    let choose=||ask_review(en,note,remember,&cancel);
    #[cfg(test)]
    let answer=crate::brain::fixture_review_choice().unwrap_or_else(choose);
    #[cfg(not(test))]
    let answer=choose();
    if cancel() || answer==Choice::RememberReview && !remember {Choice::Cancel} else {answer}
}

pub(crate) fn ask_review(en: bool, note: &str, remember:bool, interrupted: impl Fn() -> bool) -> Choice {
    let _asking=Asking::begin();
    #[cfg(all(windows,not(test)))]
    { native::prompt(en, false, Some((note,remember)), interrupted) }
    #[cfg(any(not(windows),test))]
    { let _=(en,note,remember,interrupted); Choice::Cancel }
}

pub(crate) fn explanation(code: &str, en: bool) -> Option<&'static str> {
    let pair = match code {
        "unread_recheck" => ("未读列表或位置无法核实，已停止。请重新查看，未继续点击。","Could not verify the unread list or row. No further clicks."),
        "review_expired" => ("等待本机确认超时，未打开未读会话。","Local confirmation timed out. No unread conversations opened."),
        "review_cancelled" => ("已取消查看未读正文。","Unread review cancelled."),
        "read_only_resume" => ("本次只能读取原窗口当前画面，其他操作已拦截。","Only the original window can be read during this recovery."),
        "permission_cancelled" => (
            "已取消授权，未执行这一步。",
            "Permission cancelled. This step did not run.",
        ),
        "permission_save_failed" => (
            "未能保存授权，已停止。请检查本机设置文件。",
            "Could not save permission. Check your settings file.",
        ),
        "mode_changed" => (
            "操作权限已改变，已停止旧指令。",
            "Permissions changed. The previous request stopped.",
        ),
        "cancelled" => ("已停止。", "Stopped."),
        "teaching_only" => (
            "这次只做教学。要我操作，请另说「帮我做」。",
            "Guidance only. Ask me to do it in a new request.",
        ),
        "denied_browser_mode" => (
            "当前浏览器设置不允许这一步。请在安全与权限中查看浏览器策略。",
            "The current browser policy blocks this step. Check the browser settings.",
        ),
        "edge_not_found" => (
            "未找到 Microsoft Edge，未打开网页。请检查本机是否已安装 Edge。",
            "Microsoft Edge was not found. Check that it is installed.",
        ),
        "edge_profile_unavailable" => (
            "无法创建工作浏览器目录，未打开网页。请检查本机存储空间和写入权限。",
            "Cannot create the work browser profile. Check free space and write access.",
        ),
        "edge_not_ready" => (
            "工作浏览器已启动，但还未连接。未打开目标网页，请稍后重试。",
            "Work Edge started but did not connect. The requested page was not opened. Try again later.",
        ),
        "edge_launch_failed" => (
            "工作浏览器启动失败，未打开目标网页。请从小球右键菜单尝试「打开专用工作浏览器」。",
            "Work Edge failed to start. No page was opened. Try opening the work browser from the orb menu.",
        ),
        "vision_disabled" => (
            "当前模型未启用画面识别。请在模型设置中选择视觉模型并核对截图偏好。",
            "Select a vision model and check its image setting.",
        ),
        "window_minimized" => (
            "窗口已最小化，请先恢复窗口。",
            "Restore the minimized window first.",
        ),
        "window_changed_or_minimized" | "target_changed" => (
            "目标窗口已变化，请重新选择窗口。",
            "The target changed. Select it again.",
        ),
        "elevated_window_uipi" => (
            "目标窗口以管理员身份运行，无法自动切换。请手动打开。",
            "The target is elevated. Open it manually.",
        ),
        "process_unverified" => (
            "无法核实窗口所属程序或权限，请手动打开。",
            "Cannot verify the window owner or privileges. Open it manually.",
        ),
        "invalid_click_arguments" | "guide_requires_tutor" => (
            "点击参数与当前模式不匹配，未点击。请核对目标后再试。",
            "Click arguments do not match this mode. Nothing was clicked.",
        ),
        "outside_review" => (
            "操作超出指定会话阅读范围，已停止。",
            "Stopped outside the requested review scope.",
        ),
        "focus_not_confirmed" => (
            "未能确认目标窗口已切到前台，未继续操作。",
            "Could not confirm foreground activation. No further actions taken.",
        ),
        "ambiguous_title" => (
            "有多个同名窗口，请手动选择目标窗口。",
            "Several windows match. Select the target manually.",
        ),
        "privacy_blacklist" => (
            "目标窗口受隐私保护，未执行操作。",
            "The target is privacy protected.",
        ),
        "external_authority_rejected" => (
            "模型不能代替你授权，已拒绝这条请求。",
            "A model cannot grant permission on your behalf.",
        ),
        "self_window" => (
            "不能自动操作 BobPilot 自己的窗口。",
            "BobPilot cannot control its own windows.",
        ),
        "invalid_taskbar_request" => (
            "任务栏请求参数不完整，未执行切换。",
            "Incomplete taskbar request. No switch was made.",
        ),
        "denied" => (
            "本机安全检查未通过，未执行这一步。",
            "A local safety check blocked this step.",
        ),
        "requires_human_confirm" => (
            "这一步需要你亲自确认，请核对后手动完成。",
            "Review and complete this sensitive step yourself.",
        ),
        _ => return None,
    };
    Some(if en { pair.1 } else { pair.0 })
}

/// Only for an explicitly bound read. This never authorizes a foreground write.
pub(crate) fn can_read_restored(v: &serde_json::Value) -> bool {
    v["ok"] == true
        || (v["status"] == "focus_not_confirmed"
            && v["restore_requested"] == true
            && v["window_restored"] == true
            && v["next_action"] == "read_same_window_only")
}

#[cfg(test)]
mod tests;
