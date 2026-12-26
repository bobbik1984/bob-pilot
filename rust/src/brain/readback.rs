//! A UIA timeout is a gap in observation, not evidence of a failed write.
//! Only a later read of the same HWND and PID can fill that gap.
use serde_json::Value;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct ReadGaps(HashMap<String, Option<u64>>);

#[derive(PartialEq, Eq, Debug)]
pub(super) enum Evidence {
    NoGap,
    Missing,
    WindowImage,
}

impl ReadGaps {
    #[cfg(windows)]
    pub(super) fn require_resume_image(&mut self) {
        self.0.insert("read_resume".into(), None);
    }

    #[cfg(windows)]
    pub(super) fn require_search_image(&mut self) {
        self.0.insert("search".into(), None);
    }

    // Return true only for recoverable timeouts. Policy failures must stay
    // in the ordinary tool-error list, even when a screenshot is available.
    pub fn inspect(&mut self, tool: &str, result: &Value) -> bool {
        if tool != "desktop_inspect_html" {
            return false;
        }
        let (Some(hwnd), Some(pid)) = (result["hwnd"].as_i64(), result["pid"].as_u64()) else {
            return false;
        };
        if hwnd == 0 || pid == 0 {
            return false;
        }
        let id = format!("{hwnd}:{pid}");
        if result["ok"] == false
            && matches!(
                result["status"].as_str(),
                Some("uia_timeout" | "uia_slow_blacklisted")
            )
        {
            self.0.insert(id, None);
            return true;
        }
        if result["ok"] == true
            && result["node_count"].as_u64().is_some_and(|n| n > 0)
            && result["quality_score"].as_f64().is_some_and(|q| q >= 0.35)
        {
            self.0.remove(&id);
        }
        false
    }

    pub fn candidate(&self, tool: &str, result: &Value, source: Option<&str>) -> Option<String> {
        let id = source?;
        (tool == "desktop_capture_window"
            && result["ok"] == true
            && result["window"]["is_minimized"] == false
            && self.0.contains_key(id))
        .then(|| id.to_owned())
    }

    pub fn attach(&mut self, id: &str, url: &str) {
        if let Some(slot) = self.0.get_mut(id) {
            *slot = Some(crate::hitl::hash(url));
        }
    }

    // A retention hint, never a replacement for evidence() on the final payload.
    pub fn needs(&self, url: &str) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let key = crate::hitl::hash(url);
        self.0.values().any(|v| *v == Some(key))
    }

    // Check the actual request that elicited the answer. A dropped image,
    // text-only retry, crop or model's claim is not a substitute for a frame.
    pub fn evidence(&self, payload: &Value, vision: bool) -> Evidence {
        if self.0.is_empty() {
            return Evidence::NoGap;
        }
        if !vision || self.0.values().any(Option::is_none) {
            return Evidence::Missing;
        }
        let mut images = Vec::new();
        for entry in payload["messages"]
            .as_array()
            .or_else(|| payload["input"].as_array())
            .into_iter()
            .flatten()
        {
            if entry["role"] != "user" {
                continue;
            }
            for part in entry["content"].as_array().into_iter().flatten() {
                let url = match part["type"].as_str() {
                    Some("image_url") => part["image_url"]["url"].as_str(),
                    Some("input_image") => part["image_url"].as_str(),
                    _ => None,
                };
                if let Some(src) =
                    url.filter(|s| s.starts_with("data:image/png;base64,") && s.len() > 22)
                {
                    images.push(crate::hitl::hash(src));
                }
            }
        }
        if self
            .0
            .values()
            .all(|v| v.is_some_and(|key| images.contains(&key)))
        {
            Evidence::WindowImage
        } else {
            Evidence::Missing
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    #[cfg(windows)]
    fn resume_needs_a_fresh_image_in_the_actual_request() {
        let mut gaps = ReadGaps::default();
        gaps.require_resume_image();
        let url = "data:image/png;base64,AA==";
        let payload =
            json!({"input":[{"role":"user","content":[{"type":"input_image","image_url":url}]}]});
        assert_eq!(gaps.evidence(&payload, true), Evidence::Missing);
        gaps.attach("read_resume", url);
        assert_eq!(gaps.evidence(&payload, true), Evidence::WindowImage);
        assert_eq!(gaps.evidence(&payload, false), Evidence::Missing);
        assert_eq!(
            gaps.evidence(&json!({"messages":[]}), true),
            Evidence::Missing
        );
    }

    #[test]
    fn timeout_needs_a_later_same_window_image_in_the_answer_request() {
        let mut gaps = ReadGaps::default();
        let timeout = json!({"ok":false,"hwnd":11,"pid":4,"status":"uia_timeout"});
        let capture = json!({"ok":true,"window":{"hwnd":11,"pid":4,"is_minimized":false}});
        let url = "data:image/png;base64,AA==";
        let chat = json!({"messages":[{"role":"user","content":[{"type":"image_url","image_url":{"url":url}}]}]});
        let responses =
            json!({"input":[{"role":"user","content":[{"type":"input_image","image_url":url}]}]});
        let tool = "desktop_capture_window";
        let source = crate::frames::surface(tool, &json!({}), &capture);
        assert!(gaps.candidate(tool, &capture, source.as_deref()).is_none());
        assert!(gaps.inspect("desktop_inspect_html", &timeout));
        for wrong in ["11:5", "55:4", "screen"] {
            assert!(gaps.candidate(tool, &capture, Some(wrong)).is_none())
        }
        assert!(gaps
            .candidate("desktop_zoom_crop", &capture, source.as_deref())
            .is_none());
        assert_eq!(gaps.evidence(&chat, true), Evidence::Missing);
        let id = gaps.candidate(tool, &capture, source.as_deref()).unwrap();
        gaps.attach(&id, url);
        assert_eq!(gaps.evidence(&chat, true), Evidence::WindowImage);
        assert_eq!(gaps.evidence(&responses, true), Evidence::WindowImage);
        assert_eq!(gaps.evidence(&chat, false), Evidence::Missing);
        assert_eq!(
            gaps.evidence(&json!({"messages":[]}), true),
            Evidence::Missing
        );
        let mut changed = chat.clone();
        changed["messages"][0]["content"][0]["image_url"]["url"] =
            json!("data:image/png;base64,BB==");
        assert_eq!(gaps.evidence(&changed, true), Evidence::Missing);
        assert!(gaps.inspect(
            "desktop_inspect_html",
            &json!({"hwnd":12,"pid":4,"ok":false,"status":"uia_slow_blacklisted"})
        ));
        assert_eq!(gaps.evidence(&chat, true), Evidence::Missing);
    }
    #[cfg(windows)]
    #[test]
    fn visible_search_requires_the_bound_frame_in_the_final_request() {
        let mut required = ReadGaps::default();
        let frame = "data:image/png;base64,QQ==";
        let payload = json!({"messages":[{"role":"user","content":[{"type":"image_url","image_url":{"url":frame}}]}]});
        required.require_search_image();
        assert_eq!(required.evidence(&payload, true), Evidence::Missing);
        required.attach("search", frame);
        assert_eq!(required.evidence(&payload, true), Evidence::WindowImage);
        assert_eq!(required.evidence(&payload, false), Evidence::Missing);
        assert_eq!(required.evidence(&json!({}), true), Evidence::Missing);
        required.require_search_image();
        assert_eq!(required.evidence(&payload, true), Evidence::Missing);
    }

    #[test]
    fn policy_and_write_failures_are_never_downgraded() {
        let mut gaps = ReadGaps::default();
        for status in [
            "uia_forbidden_process",
            "privacy_blacklist",
            "denied",
            "emergency_stopped",
            "uia_error",
        ] {
            assert!(!gaps.inspect(
                "desktop_inspect_html",
                &json!({"ok":false,"hwnd":1,"pid":2,"status":status})
            ));
        }
        let fail = json!({"ok":false,"hwnd":1,"pid":2,"status":"uia_timeout"});
        assert!(!gaps.inspect("desktop_click", &fail));
        assert!(!gaps.inspect(
            "desktop_inspect_html",
            &json!({"ok":false,"status":"uia_timeout"})
        ));
        assert!(gaps.inspect("desktop_inspect_html", &fail));
        let mut ok = json!({"ok":true,"hwnd":1,"pid":2,"quality_score":0.8,"node_count":0});
        gaps.inspect("desktop_inspect_html", &ok);
        assert_eq!(gaps.evidence(&Value::Null, true), Evidence::Missing);
        ok["node_count"] = json!(2);
        gaps.inspect("desktop_inspect_html", &ok);
        assert_eq!(gaps.evidence(&Value::Null, true), Evidence::NoGap);
    }
}
