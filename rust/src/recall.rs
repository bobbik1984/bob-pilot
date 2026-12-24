//! A single, bounded text exchange. Images, tool arguments and credentials never enter this type.
use serde_json::Value;
use std::sync::OnceLock;

pub(crate) fn snippet(s: &str, max: usize) -> String {
    static PRIVATE: OnceLock<regex::Regex> = OnceLock::new();
    let re = PRIVATE.get_or_init(|| regex::Regex::new(
        r"(?i)密码|口令|验证码|密钥|令牌|password|passcode|api[ _-]?key|secret|token|bearer|cookie|authorization|\botp\b|data:image/|[a-z0-9_-]{32,}"
    ).unwrap());
    static NUM: OnceLock<regex::Regex> = OnceLock::new();
    let numbers = NUM.get_or_init(|| regex::Regex::new(r"\b[0-9]{4,8}\b").unwrap());
    let safe = crate::state::sanitize_text(s);
    let mut out = String::new();
    for line in safe.lines() {
        if !out.is_empty() {
            out.push('\n');
        }
        if re.is_match(line) {
            out.push_str("[•••]");
        } else {
            // Preserve the rest of a filename or sentence containing a date.
            out.extend(
                numbers
                    .replace_all(line, "••••")
                    .chars()
                    .filter(|c| !c.is_control()),
            );
        }
    }
    let mut chars = out.chars();
    let mut result: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}

#[derive(Default)]
pub struct Exchange {
    pub reference: Option<String>,
    pub destination: String,
    pub expires: u64,
    pub source_expired: bool,
    pub sources: Vec<String>,
    pub enabled: bool,
}

pub fn now() -> u64 {
    crate::state::now_unix_secs() as u64
}

impl Exchange {
    pub fn collecting(&self, prompt: &str) -> bool {
        self.enabled && self.reference.is_none() && self.sources.len() < 6 && Self::message_read(prompt, false)
    }

    pub(crate) fn message_read(prompt: &str, for_resume: bool) -> bool {
        // Sender is a noun. It is not an instruction to send a message.
        let t = prompt
            .to_ascii_lowercase()
            .replace("发送者", "")
            .replace("发送人", "");
        (["未读", "聊天", "对话", "消息", "unread", "messages", "chat"]
                .iter()
                .any(|x| t.contains(x)) || for_resume && t.contains("读取信息"))
            && ![
                "搜索", "search", "登录", "验证", "密码", "password", "login", "发送", "转发",
            ]
            .iter()
            .any(|x| t.contains(x))
    }

    pub fn observe(&mut self, name: &str, args: &Value, result: &Value) {
        if args["hwnd"].as_i64().unwrap_or_default() <= 0
            || result["hwnd"] != args["hwnd"]
            || result["ok"] != true
            || result["redacted"] == true
            || result["message_frames"]["possible_clipping"] == true
        {
            return;
        }
        let text = match name {
            "desktop_zoom_crop" if result["ocr"]["status"] == "ok" => {
                result["ocr"]["text"].as_str()
            }
            "desktop_inspect_html" => result["pseudo_html"]
                .as_str()
                .filter(|s| !s.contains("<password")),
            _ => None,
        };
        if let Some(value) = text {
            // A date, numeric identifier or redaction on one OCR line must not
            // erase unrelated paragraphs. Credential-bearing captures still fail closed.
            static BLOCK: OnceLock<regex::Regex> = OnceLock::new();
            if BLOCK.get_or_init(||regex::Regex::new(
                r"(?i)密\s*码|口\s*令|验\s*证\s*码|密\s*钥|令\s*牌|password|passcode|api[ _-]?key|secret|token|bearer|cookie|authorization|\botp\b|data:image/|\[REDACTED\]"
            ).unwrap()).is_match(value) {return}
            let safe = snippet(value.trim(), 2000)
                .lines()
                .filter(|line| !line.contains("[•••]"))
                .collect::<Vec<_>>()
                .join("\n");
            if !safe.is_empty()
                && !safe.contains("[•••]")
                && !safe.contains("[REDACTED]")
                && !self.sources.contains(&safe)
                && self.sources.len() < 6
            {
                self.sources.push(safe)
            }
        }
    }
}
