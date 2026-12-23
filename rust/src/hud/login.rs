use crate::hitl::LoginChoice::{self, Guest, Prompt, SignIn};

pub fn message(choice: LoginChoice, en: bool) -> &'static str {
    match (choice, en) {
        (Prompt, false) => "页面提示需要登录，任务已暂停。\n请在网页上操作，别在这里输入密码或验证码。",
        (SignIn, false) => "请在原页面登录。完成后点「继续」，或点麦克风说“继续”。",
        (Guest, false) => "仅浏览公开内容。请先在原页面关闭登录提示，再点或说“继续”。若必须登录，可停止任务。",
        (Prompt, true) => "Sign-in requested. Task paused.\nEnter credentials only on the original page.",
        (SignIn, true) => "Sign in on the original page. Then click Resume or tap the mic and say “continue”.",
        (Guest, true) => "Public content only. Dismiss the prompt on the page, then click Resume or say “continue”. Stop if sign-in is mandatory.",
    }
}

pub fn labels(choice: LoginChoice, en: bool) -> [&'static str; 2] {
    let (sign_in, guest, resume) = if en {
        ("I'll sign in", "Use as guest", "Resume")
    } else {
        ("我来登录", "不用登录", "继续")
    };
    match choice {
        Prompt => [sign_in, guest],
        SignIn => [resume, guest],
        Guest => [resume, sign_in],
    }
}

// None means recheck the bound page, never dismiss a dialog for the user.
pub fn action(choice: LoginChoice, index: usize) -> Option<LoginChoice> {
    match (choice, index) {
        (Prompt, 0) | (Guest, 1) => Some(SignIn),
        (_, 1) => Some(Guest),
        _ => None,
    }
}

pub fn command(text: &str) -> Option<LoginChoice> {
    match text {
        "我来登录" | "我来登陆" | "需要登录" | "需要登陆" | "sign in" => Some(SignIn),
        "不用登录" | "不用登陆" | "不登录" | "不登陆" | "guest" | "skip login" => Some(Guest),
        _ => None,
    }
}

pub fn rects(w: i32, h: i32, scale: f32) -> [[i32; 4]; 2] {
    let px = |v: f32| (v * scale).round() as i32;
    let (top, bottom) = (h - px(44.), h - px(12.));
    [
        [px(16.), top, w / 2 - px(4.), bottom],
        [w / 2 + px(4.), top, w - px(16.), bottom],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn login_choices_match_actions_and_stay_separate() {
        assert_eq!(command("不用登陆"), Some(Guest));
        assert_eq!(command("登录码"), None);
        assert_eq!(action(Prompt, 0), Some(SignIn));
        assert_eq!(action(Prompt, 1), Some(Guest));
        for c in [SignIn, Guest] {
            assert_eq!(labels(c, false)[0], "继续");
            assert_eq!(action(c, 0), None);
        }
        for s in [1., 1.25, 1.5, 1.75, 2.] {
            let [a, b] = rects((350. * s) as i32, (128. * s) as i32, s);
            assert!(a[2] < b[0] && a[3] - a[1] >= 32);
        }
    }
}
