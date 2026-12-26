//! Chat-completions SSE assembly. Only a complete event stream can produce
//! tool calls. Progress callbacks carry counts, never raw tokens or arguments.
use serde_json::{json, Value};
use std::collections::BTreeMap;
const TOOL_NOTE: &str = "正在接收操作参数…";
const TEXT_NOTE: &str = "已收到首段回复…";

#[derive(Default)]
struct Call {
    id: String,
    name: String,
    arguments: String,
}
#[derive(Default)]
pub struct Stream {
    line: Vec<u8>,
    data: String,
    calls: BTreeMap<u64, Call>,
    content: String,
    continuation: Option<String>,
    model: Option<String>,
    usage: Option<Value>,
    done: bool,
    finished: bool,
    started: bool,
    plain_json: bool,
    responses: bool,
    terminal: Option<Value>,
    notified: bool,
    notified_tool: bool,
}

impl Stream {
    pub fn responses() -> Self {
        Self {
            responses: true,
            ..Self::default()
        }
    }
    // Only the terminal document is authoritative. Never assemble a runnable
    // tool from a delta, an output_item.done event or a disconnected stream.
    fn response_event(&mut self, v: Value, progress: &dyn Fn(String)) -> Result<(), String> {
        match v["type"].as_str() {
            Some("response.completed") if v["response"]["status"] == "completed" => {
                self.terminal = Some(v["response"].clone());
                self.done = true;
            }
            Some("response.function_call_arguments.delta") if !self.notified_tool => {
                self.notified_tool = true;
                progress(TOOL_NOTE.into());
            }
            Some("response.output_text.delta") if !self.notified => {
                self.notified = true;
                progress(TEXT_NOTE.into());
            }
            Some(
                "error"
                | "response.failed"
                | "response.cancelled"
                | "response.incomplete"
                | "response.completed",
            )
            | None => return Err("incomplete_stream".into()),
            _ => {}
        }
        Ok(())
    }

    pub fn push(&mut self, bytes: &[u8], progress: &dyn Fn(String)) -> Result<bool, String> {
        for &byte in bytes {
            if self.done || self.plain_json {
                break;
            }
            if !self.started && !byte.is_ascii_whitespace() {
                self.started = true;
                if byte == b'{' {
                    self.plain_json = true;
                    break;
                }
            }
            if byte != b'\n' {
                if self.line.len() >= 1024 * 1024 {
                    return Err("stream_line_too_large".into());
                }
                self.line.push(byte);
                continue;
            }
            let line = std::str::from_utf8(&self.line)
                .map_err(|_| "invalid_stream_utf8")?
                .trim_end_matches('\r');
            if line.is_empty() {
                if !self.data.is_empty() {
                    let event = std::mem::take(&mut self.data);
                    self.event(event.trim(), progress)?;
                }
            } else if let Some(s) = line.strip_prefix("data:") {
                self.data.push_str(s.trim_start());
                self.data.push('\n');
            }
            self.line.clear();
        }
        Ok(self.done)
    }

    fn event(&mut self, event: &str, progress: &dyn Fn(String)) -> Result<(), String> {
        if event == "[DONE]" {
            self.done = true;
            return Ok(());
        }
        let v: Value = serde_json::from_str(event).map_err(|_| "invalid_stream_event")?;
        if !v["error"].is_null() {
            return Err("stream_error".into());
        }
        if self.responses {
            return self.response_event(v, progress);
        }
        if let Some(model) = v["model"].as_str() {
            self.model = Some(model.to_owned());
        }
        if v["usage"].is_object() {
            self.usage = Some(v["usage"].clone());
        }
        let Some(choice) = v["choices"].as_array().and_then(|v| v.first()) else {
            return Ok(());
        };
        if self.finished || choice["index"].as_u64().unwrap_or(0) != 0 {
            return Err("unexpected_choice".into());
        }
        let delta = &choice["delta"];
        if let Some(part)=delta["reasoning_content"].as_str() {
            self.continuation.get_or_insert_with(String::new).push_str(part);
        }
        if let Some(text) = delta["content"].as_str() {
            self.content.push_str(text);
        }
        if let Some(calls) = delta["tool_calls"].as_array() {
            for item in calls {
                let i = item["index"]
                    .as_u64()
                    .filter(|i| *i < 32)
                    .ok_or("invalid_stream_index")?;
                let call = self.calls.entry(i).or_default();
                if let Some(id) = item["id"].as_str().filter(|id| !id.is_empty()) {
                    if !call.id.is_empty() && call.id != id {
                        return Err("conflicting_call_id".into());
                    }
                    call.id = id.into();
                }
                let f = &item["function"];
                call.name.push_str(f["name"].as_str().unwrap_or_default());
                call.arguments
                    .push_str(f["arguments"].as_str().unwrap_or_default());
            }
        }
        if !self.calls.is_empty() && !self.notified_tool {
            self.notified_tool = true;
            progress(TOOL_NOTE.into());
        } else if !self.notified && self.calls.is_empty() && !self.content.is_empty() {
            self.notified = true;
            progress(TEXT_NOTE.into());
        }
        if let Some(reason) = choice["finish_reason"].as_str() {
            if !(reason == "stop" && self.calls.is_empty()
                || reason == "tool_calls" && !self.calls.is_empty())
            {
                return Err("incomplete_stream_choice".into());
            }
            self.finished = true;
        }
        Ok(())
    }

    pub fn finish(self, raw: &str) -> Result<Value, String> {
        if self.responses && !self.plain_json {
            return self.terminal.ok_or_else(|| "incomplete_stream".into());
        }
        if self.plain_json {
            return serde_json::from_str(raw).map_err(|_| "invalid_json_response".into());
        }
        if !self.done || !self.finished {
            return Err("incomplete_stream".into());
        }
        let mut msg = json!({"role":"assistant","content":self.content});
        if let Some(part)=self.continuation {msg["reasoning_content"]=json!(part);}
        let mut calls = Vec::new();
        for (index, c) in self.calls {
            if index != calls.len() as u64
                || c.id.is_empty()
                || c.name.is_empty()
                || !serde_json::from_str::<Value>(&c.arguments).is_ok_and(|v| v.is_object())
            {
                return Err("invalid_stream_tool_call".into());
            }
            calls.push(json!({"type":"function","id":c.id,"function":{"name":c.name,"arguments":c.arguments}}));
        }
        if !calls.is_empty() {
            msg["tool_calls"] = json!(calls);
        }
        Ok(json!({"model":self.model,"usage":self.usage,"choices":[{"message":msg}]}))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rc3_continuation_is_not_visible_text(){
        let mut s=Stream::default();
        for part in ["one","two"]{
            let event=json!({"choices":[{"delta":{"reasoning_content":part}}]});
            s.event(&event.to_string(),&|_|panic!("unexpected progress")).unwrap();
        }
        s.event(&json!({"choices":[{"delta":{"content":"visible"},"finish_reason":"stop"}]}).to_string(),&|_|{}).unwrap();
        s.event("[DONE]",&|_|{}).unwrap();
        let out=s.finish("").unwrap();
        assert_eq!(out["choices"][0]["message"]["content"],"visible");
        assert_eq!(out["choices"][0]["message"]["reasoning_content"],"onetwo");
    }
    #[test]
    fn split_utf8_and_tool_arguments_only_dispatch_at_done() {
        let events = [
            json!({"model":"local","choices":[{"delta":{"content":"你好"}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"t0","function":{"name":"desktop_","arguments":"{\"hw"}}]}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"name":"capture_window","arguments":"nd\":1}"}}]},"finish_reason":"tool_calls"}]}),
            json!({"usage":{"completion_tokens":3},"choices":[]}),
        ];
        let mut s = Stream::default();
        let notes = std::cell::RefCell::new(Vec::new());
        for v in events {
            for b in format!("data: {v}\r\n\r\n").bytes() {
                assert!(!s.push(&[b], &|p| notes.borrow_mut().push(p)).unwrap());
            }
        }
        assert_eq!(notes.borrow().len(), 2);
        assert!(s.push(b"data: [DONE]\n\n", &|_| {}).unwrap());
        let v = s.finish("").unwrap();
        assert_eq!(v["usage"]["completion_tokens"], 3);
        let msg = &v["choices"][0]["message"];
        assert_eq!(msg["content"], "你好");
        assert_eq!(
            msg["tool_calls"][0]["function"]["name"],
            "desktop_capture_window"
        );
        assert_eq!(
            msg["tool_calls"][0]["function"]["arguments"],
            "{\"hwnd\":1}"
        );
    }
    #[test]
    fn truncated_or_bad_tool_stream_is_never_actionable() {
        assert!(Stream::default().push(b"data: \xff\n\n", &|_| {}).is_err());
        let mut s = Stream::default();
        s.push(
            b"data: {\"choices\":[{\"finish_reason\":\"stop\"}]}\n\n",
            &|_| {},
        )
        .unwrap();
        assert!(s.finish("").is_err());
        let mut s = Stream::default();
        let v = json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"t1","function":{"name":"desktop_click","arguments":"{"}}]},"finish_reason":"tool_calls"}]});
        s.push(format!("data: {v}\n\ndata: [DONE]\n\n").as_bytes(), &|_| {})
            .unwrap();
        assert!(s.finish("").is_err());
        let mut s = Stream::default();
        let raw = r#"{"choices":[{"message":{"content":"ok"}}]}"#;
        s.push(raw.as_bytes(), &|_| {}).unwrap();
        assert_eq!(
            s.finish(raw).unwrap()["choices"][0]["message"]["content"],
            "ok"
        );
    }
}

#[test]
fn responses_waits_for_complete_document() {
    let mut stream = Stream::responses();
    let delta = json!({"type":"response.function_call_arguments.delta","delta":"private_fragment"});
    let bytes = format!("data: {delta}\r\n\r\n");
    let notify = |s: String| assert!(!s.contains("private_fragment"));
    for b in bytes.as_bytes() {
        assert!(!stream.push(&[*b], &notify).unwrap());
    }
    assert!(stream.finish("").is_err());
    for kind in ["response.incomplete", "response.failed", "error"] {
        assert!(Stream::responses()
            .push(
                format!("data: {{\"type\":\"{kind}\"}}\n\n").as_bytes(),
                &notify
            )
            .is_err());
    }
    let response = json!({"status":"completed","output":[],"usage":{"total_tokens":10}});
    let event = json!({"type":"response.completed","response":response});
    let mut stream = Stream::responses();
    assert!(stream
        .push(format!("data: {event}\n\n").as_bytes(), &notify)
        .unwrap());
    assert_eq!(stream.finish("").unwrap(), response);
}
