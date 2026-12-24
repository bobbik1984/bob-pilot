//! Only fixed, localized phases cross into the live indicator. Tool names and
//! parameters stay on the separate trace path, including unknown model output.
use super::{is_mutating_tool, unread};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Activity {
    Thinking,
    Viewing,
    Analyzing,
    Acting,
    Adjusting,
    Fallback,
    ReviewConsent,
}

impl Activity {
    pub(crate) fn for_tool(name: &str) -> Self {
        match name {
            unread::REQUEST => Self::ReviewConsent,
            // The clipboard shortcut still uses the full physical-write gate.
            "sheet_read_tsv" => Self::Viewing,
            _ if is_mutating_tool(name) => Self::Acting,
            _ => Self::Viewing,
        }
    }

    pub(crate) fn label(self, lang: &str) -> &'static str {
        let (zh, en) = match self {
            Self::Thinking => ("思考中…", "Thinking…"),
            Self::Viewing => ("查看中…", "Checking…"),
            Self::Analyzing => ("分析中…", "Analyzing…"),
            Self::Acting => ("执行中…", "Working…"),
            Self::Adjusting => ("调整中…", "Adjusting…"),
            Self::Fallback => ("切换备用模型…", "Switching to backup…"),
            Self::ReviewConsent => ("请确认是否打开未读会话", "Confirm unread review"),
        };
        if lang.starts_with("en") {
            en
        } else {
            zh
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_labels_do_not_expose_tools_or_model_output() {
        for tool in super::super::agent_tools() {
            let name = tool["function"]["name"].as_str().unwrap();
            for lang in ["zh-CN", "en-US"] {
                let label = Activity::for_tool(name).label(lang);
                assert!(!label.contains(name) && !label.contains('_'));
                assert!(label.chars().count() <= 10);
            }
        }
        assert_eq!(
            Activity::for_tool("desktop_capture_window").label("zh"),
            "查看中…"
        );
        assert_eq!(Activity::for_tool("desktop_click").label("en"), "Working…");
        assert_eq!(Activity::for_tool("untrusted_method"), Activity::Viewing);
        assert_eq!(Activity::for_tool(unread::REQUEST), Activity::ReviewConsent);
        assert_eq!(Activity::for_tool("sheet_read_tsv"), Activity::Viewing);
        assert!(is_mutating_tool("sheet_read_tsv"));
    }
}
