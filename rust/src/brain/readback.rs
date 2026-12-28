//! A transient read failure needs fresh evidence from the original window.
use serde_json::Value;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct ReadGaps(HashMap<String, Gap>);

#[derive(Default)]
struct Gap {
    image: Option<u64>,
    // A lost screenshot must be replaced by a full frame, never just controls.
    window: Option<String>,
    pending: Option<String>,
}

pub(super) fn transient_capture(code: &str) -> bool {
    matches!(
        code,
        "window_capture_busy"
            | "window_capture_timeout"
            | "window_capture_unavailable"
            | "window_capture_interrupted"
            | "interrupted"
    )
}

#[cfg(windows)]
pub(super) fn capture_failure(code: &str, window: Option<(isize, u32)>) -> Value {
    let mut v = serde_json::json!({"ok":false,"message":code});
    if code == "denied" {
        v["status"] = code.into();
    } else if let Some((hwnd, pid)) = window.filter(|_| transient_capture(code)) {
        v["status"] = code.into();
        v["hwnd"] = (hwnd as i64).into();
        v["pid"] = pid.into();
    }
    v
}

#[cfg(windows)]
pub(super) fn retryable_capture(result: &Value) -> bool {
    if result["ok"] != false
        || result["outcome_unknown"] == true
        || result["review_required"] == true
        || result["value_redacted"] == true
        || matches!(
            result["execution_status"].as_str(),
            Some("not_executed" | "partially_dispatched")
        )
    {
        return false;
    }
    match result["status"].as_str() {
        None | Some("crop_failed") => result["message"].as_str().is_some_and(transient_capture),
        Some(status) => transient_capture(status),
    }
}

#[derive(PartialEq, Eq, Debug)]
pub(super) enum Evidence {
    NoGap,
    Missing,
    WindowImage,
}

impl ReadGaps {
    #[cfg(windows)]
    pub(super) fn require_resume_image(&mut self) {
        self.0.insert("read_resume".into(), Gap::default());
    }

    #[cfg(windows)]
    pub(super) fn require_search_image(&mut self) {
        self.0.insert("search".into(), Gap::default());
    }

    // Return true only for recoverable read gaps. Policy failures must stay
    // in the ordinary tool-error list, even when a screenshot is available.
    pub fn inspect(&mut self, tool: &str, result: &Value) -> bool {
        if !matches!(tool, "desktop_inspect_html" | "desktop_capture_window")
            || result["outcome_unknown"] == true
            || result["review_required"] == true
            || result["value_redacted"] == true
            || result["execution_status"] == "partially_dispatched"
            || (result["execution_status"] == "not_executed"
                && result["status"] != "uia_slow_blacklisted")
        {
            return false;
        }
        let (Some(hwnd), Some(pid)) = (result["hwnd"].as_i64(), result["pid"].as_u64()) else {
            return false;
        };
        if hwnd == 0 || pid == 0 {
            return false;
        }
        let id = format!("{hwnd}:{pid}");
        if tool == "desktop_capture_window" {
            let Some(window) = result["failed_window_ref"]
                .as_str()
                .filter(|w| !w.is_empty())
            else {
                return false;
            };
            if result["ok"] != false || !result["status"].as_str().is_some_and(transient_capture) {
                return false;
            }
            let gap = self.0.entry(id).or_default();
            if gap.window.as_deref().is_some_and(|old| old != window) {
                return false;
            }
            *gap = Gap {
                window: Some(window.into()),
                ..Default::default()
            };
            return true;
        }
        if result["ok"] == false
            && matches!(
                result["status"].as_str(),
                Some("uia_timeout" | "uia_slow_blacklisted")
            )
        {
            let gap = self.0.entry(id).or_default();
            gap.image = None;
            gap.pending = None;
            return true;
        }
        if result["ok"] == true
            && result["node_count"].as_u64().is_some_and(|n| n > 0)
            && result["quality_score"].as_f64().is_some_and(|q| q >= 0.35)
            && self.0.get(&id).is_some_and(|gap| gap.window.is_none())
        {
            self.0.remove(&id);
        }
        false
    }

    pub fn candidate(
        &mut self,
        tool: &str,
        result: &Value,
        source: Option<&str>,
    ) -> Option<String> {
        let id = source?;
        let gap = self.0.get_mut(id)?;
        if tool != "desktop_capture_window"
            || result["ok"] != true
            || matches!(
                result["execution_status"].as_str(),
                Some("failed" | "not_executed" | "partially_dispatched")
            )
            || result["window"]["is_minimized"] != false
            || result["stable_observation"] == false
            || result["outcome_unknown"] == true
            || result["value_redacted"] == true
            || result["review_required"] == true
        {
            return None;
        }
        if let Some(window) = &gap.window {
            if result["window_ref"] != *window
                || result["evidence_kind"] != "window_image"
                || !result["subject_ref"].is_string()
            {
                return None;
            }
            // A later failure in the same tool batch invalidates this ticket
            // before the image is actually put into the next model request.
            let obs = result["observation_id"]
                .as_str()
                .filter(|s| !s.is_empty())?;
            gap.pending = Some(obs.to_owned());
            return Some(format!("{id}/{obs}"));
        }
        Some(id.to_owned())
    }

    pub fn attach(&mut self, id: &str, url: &str) {
        let (id, observation) = id
            .split_once('/')
            .map_or((id, None), |(id, obs)| (id, Some(obs)));
        if let Some(gap) = self.0.get_mut(id) {
            if gap.pending.as_deref() == observation
                && gap.window.is_some() == observation.is_some()
            {
                gap.image = Some(crate::hitl::hash(url));
            }
        }
    }

    // A retention hint, never a replacement for evidence() on the final payload.
    pub fn needs(&self, url: &str) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let key = crate::hitl::hash(url);
        self.0.values().any(|v| v.image == Some(key))
    }

    pub fn requires_capture(&self) -> bool {
        self.0.values().any(|gap| gap.window.is_some())
    }

    // Check the actual request that elicited the answer. A dropped image,
    // text-only retry, crop or model's claim is not a substitute for a frame.
    pub fn evidence(&self, payload: &Value, vision: bool) -> Evidence {
        if self.0.is_empty() {
            return Evidence::NoGap;
        }
        if !vision || self.0.values().any(|gap| gap.image.is_none()) {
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
            .all(|v| v.image.is_some_and(|key| images.contains(&key)))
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

    #[cfg(windows)]
    #[test]
    fn capture_error_keeps_the_code_without_minting_read_evidence() {
        let code = "window_capture_timeout";
        let mut raw = capture_failure(code, Some((11, 4)));
        assert_eq!(raw["status"], code);
        assert_eq!(raw["message"], code);
        assert_eq!(raw["hwnd"], 11);
        assert_eq!(raw["pid"], 4);
        assert!(raw["observation_id"].is_null());
        assert!(retryable_capture(&raw));
        assert!(retryable_capture(
            &json!({"ok":false,"status":"crop_failed","message":code})
        ));
        raw["status"] = json!("denied");
        assert!(!retryable_capture(&raw));
        assert_eq!(capture_failure("denied", Some((11, 4)))["status"], "denied");
        assert!(capture_failure(code, None)["hwnd"].is_null());
    }

    #[test]
    fn transient_capture_needs_a_bound_full_frame_in_the_answer_request() {
        let tool = "desktop_capture_window";
        let mut gaps = ReadGaps::default();
        let mut failure = json!({"ok":false,"execution_status":"failed","hwnd":11,"pid":4,"failed_window_ref":"w1"});
        let frame = json!({"ok":true,"window_ref":"w1","subject_ref":"s1","observation_id":"o1",
            "evidence_kind":"window_image","window":{"hwnd":11,"pid":4,"is_minimized":false}});
        let source = crate::frames::surface(tool, &Value::Null, &frame);
        let url = "data:image/png;base64,AA==";
        let payload = json!({"messages":[{"role":"user","content":[{"type":"image_url","image_url":{"url":url}}]}]});
        for code in [
            "window_capture_timeout",
            "window_capture_busy",
            "window_capture_unavailable",
            "window_capture_interrupted",
        ] {
            failure["status"] = json!(code);
            assert!(gaps.inspect(tool, &failure));
        }
        gaps.inspect(
            "desktop_inspect_html",
            &json!({"ok":true,"pid":4,"hwnd":11,"node_count":9,"quality_score":1.0}),
        );
        assert_eq!(gaps.evidence(&payload, true), Evidence::Missing);
        for (field, bad) in [
            ("window_ref", json!("w2")),
            ("stable_observation", json!(false)),
            ("observation_id", Value::Null),
            ("evidence_kind", json!("controls")),
            ("outcome_unknown", json!(true)),
            ("value_redacted", json!(true)),
        ] {
            let mut wrong = frame.clone();
            wrong[field] = bad;
            assert!(gaps.candidate(tool, &wrong, source.as_deref()).is_none());
        }
        assert!(gaps
            .candidate("desktop_zoom_crop", &frame, source.as_deref())
            .is_none());
        assert!(gaps.candidate(tool, &frame, Some("11:5")).is_none());
        let old = gaps.candidate(tool, &frame, source.as_deref()).unwrap();
        assert!(gaps.inspect(tool, &failure));
        gaps.attach(&old, url);
        assert_eq!(gaps.evidence(&payload, true), Evidence::Missing);
        let fresh = gaps.candidate(tool, &frame, source.as_deref()).unwrap();
        gaps.attach(&fresh, url);
        assert_eq!(gaps.evidence(&payload, true), Evidence::WindowImage);
        assert_eq!(gaps.evidence(&payload, false), Evidence::Missing);
        assert_eq!(
            gaps.evidence(&json!({"messages":[]}), true),
            Evidence::Missing
        );
    }

    #[test]
    fn capture_gap_never_accepts_denials_actions_or_unbound_errors() {
        let mut gaps = ReadGaps::default();
        let mut fail = json!({"ok":false,"status":"window_capture_busy",
            "message":"window_capture_busy","hwnd":11,"pid":4});
        assert!(!gaps.inspect("desktop_capture_window", &fail));
        fail["failed_window_ref"] = json!("w1");
        for tool in [
            "desktop_click",
            "desktop_zoom_crop",
            "desktop_capture_screen",
        ] {
            assert!(!gaps.inspect(tool, &fail));
        }
        for code in [
            "denied",
            "target_changed",
            "privacy_blacklist",
            "window_minimized",
            "human_takeover",
        ] {
            fail["status"] = json!(code);
            assert!(!gaps.inspect("desktop_capture_window", &fail));
        }
        fail["status"] = json!("window_capture_timeout");
        fail["execution_status"] = json!("not_executed");
        assert!(!gaps.inspect("desktop_capture_window", &fail));
        assert_eq!(gaps.evidence(&Value::Null, true), Evidence::NoGap);
    }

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
