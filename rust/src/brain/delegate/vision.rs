//! Test-only native vision fixture. Never capture screen pixels or dispatch tool calls.
use super::*;
use std::ptr::null_mut;
use windows_sys::Win32::{Graphics::Gdi::*, UI::WindowsAndMessaging::*};

struct Case {
    cols: usize,
    labels: &'static [&'static str],
    target: usize,
    prompt: &'static str,
}
const EXPORT: &str = "导出 PDF，选择对应的按钮。";
const DETAILS: &str = "只看 OPEN 项目，选择金额最大的那一行最右侧的 Details 按钮。";
const CASES: [Case; 6] = [
    Case {
        cols: 3,
        labels: &[
            "Export CSV",
            "Import PDF",
            "Open",
            "Save",
            "Cancel",
            "Export PDF",
            "Copy",
            "Print",
            "Close",
        ],
        target: 5,
        prompt: EXPORT,
    },
    Case {
        cols: 4,
        labels: &[
            "Project", "Amount", "State", "Action", "A17", "820", "OPEN", "Details", "B05", "990",
            "PAID", "Details", "C26", "910", "OPEN", "Details", "D36", "730", "OPEN", "Details",
        ],
        target: 15,
        prompt: DETAILS,
    },
    Case {
        cols: 3,
        labels: &[
            "Export PDF",
            "Open",
            "Export CSV",
            "Close",
            "Copy",
            "Cancel",
            "Save",
            "Print",
            "Import PDF",
        ],
        target: 0,
        prompt: EXPORT,
    },
    Case {
        cols: 4,
        labels: &[
            "Project", "Amount", "State", "Action", "D12", "640", "OPEN", "Details", "A22", "920",
            "OPEN", "Details", "C31", "985", "PAID", "Details", "B49", "890", "OPEN", "Details",
        ],
        target: 11,
        prompt: DETAILS,
    },
    Case {
        cols: 3,
        labels: &[
            "Cancel",
            "Print",
            "Close",
            "Copy",
            "Import PDF",
            "Save",
            "Export CSV",
            "Export PDF",
            "Open",
        ],
        target: 7,
        prompt: EXPORT,
    },
    Case {
        cols: 4,
        labels: &[
            "Project", "Amount", "State", "Action", "P27", "975", "PAID", "Details", "P06", "610",
            "OPEN", "Details", "P18", "850", "OPEN", "Details", "P32", "880", "OPEN", "Details",
        ],
        target: 19,
        prompt: DETAILS,
    },
];
const W: i32 = 720;
const H: i32 = 360;

impl Case {
    fn rect(&self, i: usize) -> [i32; 4] {
        let w = W / self.cols as i32;
        let h = H / (self.labels.len() / self.cols) as i32;
        [
            (i % self.cols) as i32 * w + 5,
            (i / self.cols) as i32 * h + 5,
            w - 10,
            h - 10,
        ]
    }

    fn screenshot(&self) -> Vec<u8> {
        // Only hidden, synthetic Win32 controls render to the zero-initialized DIB.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            assert!(!dc.is_null());
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = W;
            info.bmiHeader.biHeight = -H;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            assert!(!bitmap.is_null() && !bits.is_null());
            let len = (W * H * 4) as usize;
            std::ptr::write_bytes(bits.cast::<u8>(), 0, len);
            let old = SelectObject(dc, bitmap);
            let font = CreateFontW(
                -21,
                0,
                0,
                0,
                500,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                windows_sys::w!("Segoe UI"),
            );
            let parent = CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                null_mut(),
                WS_POPUP,
                0,
                0,
                W,
                H,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            assert!(!parent.is_null() && !font.is_null());
            for (i, label) in self.labels.iter().enumerate() {
                let [x, y, w, h] = self.rect(i);
                let caption: Vec<_> = label.encode_utf16().chain(Some(0)).collect();
                let button = CreateWindowExW(
                    0,
                    windows_sys::w!("BUTTON"),
                    caption.as_ptr(),
                    WS_CHILD | WS_VISIBLE,
                    x,
                    y,
                    w,
                    h,
                    parent,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                );
                assert!(!button.is_null());
                SendMessageW(button, WM_SETFONT, font as usize, 0);
                let save = SaveDC(dc);
                SetViewportOrgEx(dc, x, y, null_mut());
                IntersectClipRect(dc, 0, 0, w, h);
                SendMessageW(
                    button,
                    WM_PRINTCLIENT,
                    dc as usize,
                    (PRF_CLIENT | PRF_ERASEBKGND) as isize,
                );
                RestoreDC(dc, save);
            }
            GdiFlush();
            let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), len);
            let rgb: Vec<u8> = pixels
                .chunks_exact(4)
                .flat_map(|p| [p[2], p[1], p[0]])
                .collect();
            DestroyWindow(parent);
            DeleteObject(font);
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            for i in 0..self.labels.len() {
                let [x, y, w, h] = self.rect(i);
                let mut lo = 255;
                let mut hi = 0;
                for row in y + 8..y + h - 8 {
                    for col in x + 8..x + w - 8 {
                        let v = rgb[((row * W + col) * 3) as usize];
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                }
                assert!(hi - lo > 50, "blank control");
            }
            crate::win32_desktop::encode_png_rgb(W as u32, H as u32, &rgb).unwrap()
        }
    }

    fn hit(&self, reply: &Value) -> Option<bool> {
        let choice = &reply["choices"][0];
        if choice["finish_reason"] == "length" {
            return None;
        }
        let [c] = choice["message"]["tool_calls"].as_array()?.as_slice() else {
            return None;
        };
        let f = &c["function"];
        if f["name"] != "desktop_click" {
            return None;
        }
        let v: Value = serde_json::from_str(f["arguments"].as_str()?).ok()?;
        if v["double_click"] == true || v["button"].as_str().is_some_and(|b| b != "left") {
            return Some(false);
        }
        let x = v["x_norm"].as_f64()? * W as f64 / 1000.;
        let y = v["y_norm"].as_f64()? * H as f64 / 1000.;
        let [l, t, w, h] = self.rect(self.target);
        Some((l as f64..(l + w) as f64).contains(&x) && (t as f64..(t + h) as f64).contains(&y))
    }
}

#[test]
fn synthetic_controls_and_coordinate_judge() {
    for task in &CASES {
        let expected = if task.prompt == EXPORT {
            task.labels.iter().position(|s| *s == "Export PDF").unwrap()
        } else {
            task.labels
                .chunks_exact(task.cols)
                .enumerate()
                .skip(1)
                .filter(|(_, row)| row[2] == "OPEN")
                .max_by_key(|(_, row)| row[1].parse::<u32>().unwrap())
                .unwrap()
                .0
                * task.cols
                + 3
        };
        assert_eq!(task.target, expected);
        let image = task.screenshot();
        assert!(image.starts_with(b"\x89PNG"));
        let [x, y, w, h] = task.rect(task.target);
        for ok in [true, false] {
            let args = json!({"x_norm":if ok{(x+w/2)*1000/W}else{0},"y_norm":(y+h/2)*1000/H});
            let v = json!({"choices":[{"message":{"tool_calls":[{"function":{"name":"desktop_click","arguments":args.to_string()}}]}}]});
            assert_eq!(task.hit(&v), Some(ok));
        }
        assert!(task
            .hit(&json!({"choices":[{"message":{"content":"done"}}]}))
            .is_none());
    }
}

// Test-only comparison adapter. Keep raw model text, tool arguments and image
// bytes out of receipts. The same coordinate judge is used for both protocols.
fn response_as_chat(reply: &Value) -> Value {
    let calls: Vec<_> = reply["output"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["type"] == "function_call")
        .map(|item| json!({"function":{"name":item["name"],"arguments":item["arguments"]}}))
        .collect();
    let u = &reply["usage"];
    let reason = if reply["incomplete_details"]["reason"] == "max_output_tokens" {
        "length"
    } else {
        "stop"
    };
    json!({"choices":[{"finish_reason":reason,"message":{"tool_calls":calls}}],
        "usage":{"prompt_tokens":u["input_tokens"],"completion_tokens":u["output_tokens"],
        "total_tokens":u["total_tokens"],"prompt_tokens_details":u["input_tokens_details"]}})
}

fn responses_vision(cfg: &BrainConfig, msg: &Value, tool: &Value) -> Result<Value, String> {
    let base = provider_preset("openai").1;
    if cfg.provider != "openai" || cfg.base_url.trim_end_matches('/') != base {
        return Err("nonstandard_endpoint".into());
    }
    let f = &tool["function"];
    let body = json!({"model":cfg.model,"store":false,"max_output_tokens":2048,
    "reasoning":{"effort":cfg.thinking_level},
    "tools":[{"type":"function","name":f["name"],"description":f["description"],
              "parameters":f["parameters"],"strict":false}],
    "input":[{"role":"user","content":[
        {"type":"input_text","text":msg["content"][0]["text"]},
        {"type":"input_image","image_url":msg["content"][1]["image_url"]["url"]}
    ]}]});
    let (status, raw) =
        winhttp_post_json(&format!("{base}/responses"), &cfg.api_key, &body, 90000)?;
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    let reply: Value = serde_json::from_str(&raw).map_err(|_| "bad_json".to_string())?;
    if !matches!(reply["status"].as_str(), Some("completed" | "incomplete")) {
        return Err("response_not_completed".into());
    }
    Ok(response_as_chat(&reply))
}

#[test]
fn responses_tool_judged_without_execution() {
    let mut response = json!({"output":[{"type":"reasoning"},{"type":"function_call",
        "name":"desktop_click","arguments":json!({"x_norm":850,"y_norm":500}).to_string()}],
        "usage":{"input_tokens":10,"output_tokens":2,"total_tokens":12}});
    let mapped = response_as_chat(&response);
    assert_eq!(CASES[0].hit(&mapped), Some(true));
    assert_eq!(mapped["usage"]["prompt_tokens"], 10);
    response["incomplete_details"] = json!({"reason":"max_output_tokens"});
    assert_eq!(CASES[0].hit(&response_as_chat(&response)), None);
    response["incomplete_details"] = Value::Null;
    response["output"] = json!([]);
    assert_eq!(CASES[0].hit(&response_as_chat(&response)), None);
}

#[test]
#[ignore = "requires explicit paid synthetic vision benchmark authorization"]
fn paid_native_vision() {
    assert_eq!(
        std::env::var("BOB_PILOT_PAID_VISION").as_deref(),
        Ok("synthetic-only")
    );
    let root = crate::state::default_state_root();
    let tools: Vec<_> = agent_tools()
        .into_iter()
        .filter(|t| t["function"]["name"] == "desktop_click")
        .collect();
    assert_eq!(tools.len(), 1);
    let models = curated_model_catalog();
    let available = routes(&root);
    let selected = std::env::var("BOB_PILOT_VISION_CASES").ok();
    let suite = std::env::var("BOB_PILOT_VISION_SUITE").unwrap_or_default();
    let comparison = matches!(suite.as_str(), "comparison" | "chat-control");
    if comparison {
        assert!(selected.is_some());
    }
    for (case, task) in CASES.iter().enumerate() {
        // Keep the original paid suite unchanged unless extra cases are explicitly selected.
        if case >= 2 && selected.is_none() {
            continue;
        }
        let url = format!("data:image/png;base64,{}", BASE64.encode(task.screenshot()));
        for model in models["models"].as_array().unwrap() {
            let id = model["id"].as_str().unwrap();
            if id == "deepseek-flash" && selected.is_none() {
                continue;
            }
            if comparison {
                if id != provider_preset("doubao").0 && !matches!(
                    id,
                    "deepseek-flash"
                        | "qwen3.6-plus"
                        | "qwen3.8-flash"
                        | "kimi-k3.1-pro-highspeed"
                        | "gemini-helium"
                        | "gemini-4-neon"
                        | "gpt-6.1-terra"
                        | "gpt-6.2-sol"
                        | "MiniMax-M4"
                        | "glm-5.4"
                ) {
                    continue;
                }
            } else if model["vision"] != true
                || id != provider_preset("doubao").0 && !matches!(
                    id,
                    "deepseek-flash"
                        | "qwen3.6-plus"
                        | "kimi-k3.1-pro-highspeed"
                        | "gemini-helium"
                        | "gpt-6.1-terra"
                )
            {
                continue;
            }
            if selected
                .as_ref()
                .is_some_and(|list| !list.split(',').any(|s| s == format!("{id}:{case}")))
            {
                continue;
            }
            let reference = format!("{}/{}", model["provider"].as_str().unwrap(), id);
            let Some(r) = available.iter().find(|r| r.reference == reference) else {
                println!(
                    "VISION {}",
                    json!({"model":id,"case":case,"status":"unconfigured"})
                );
                continue;
            };
            if blocked(&root).is_some() || check_budget_allowed(&root, 0.05).is_err() {
                return;
            }
            let mut cfg = r.config.clone();
            cfg.supports_vision = true;
            if comparison {
                cfg.thinking_level = if model["thinking_levels"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("low"))
                {
                    "low"
                } else {
                    "high"
                }
                .into();
            }
            if cfg.provider == "openai"
                && std::env::var("BOB_PILOT_VISION_OMIT_EFFORT").as_deref() == Ok("1")
            {
                cfg.thinking_level = "auto".into();
            }
            let prompt=format!("这是隔离的 Windows 控件截图。{}仅调用一次 desktop_click，左上角为原点，xy 各按整幅宽高归一化到0至1000，单击控件中心，不要文字。",task.prompt);
            let msg = json!({"role":"user","content":[{"type":"text","text":prompt},{"type":"image_url","image_url":{"url":url}}]});
            let mut body = build_chat_payload(&cfg, std::slice::from_ref(&msg), &tools);
            body[if cfg.provider == "openai" {
                "max_completion_tokens"
            } else {
                "max_tokens"
            }] = json!(2048);
            let estimate = compute_usage_cost_with_cache(&cfg.model, 4096, 0, 2048);
            if estimate > cfg.max_task_usd || check_budget_allowed(&root, estimate).is_err() {
                println!(
                    "VISION {}",
                    json!({"model":id,"case":case,"status":"budget"})
                );
                continue;
            }
            let t = std::time::Instant::now();
            let responses = cfg.provider == "openai" && suite == "comparison";
            let result = if responses {
                responses_vision(&cfg, &msg, &tools[0])
            } else {
                WinHttpTransport.post_chat(&cfg, &body)
            };
            let mut stat = json!({"model":id,"case":case,"ms":t.elapsed().as_millis(),"level":cfg.thinking_level});
            stat["protocol"] = json!(if responses { "responses" } else { "chat" });
            stat["preset_vision"] = model["vision"].clone();
            match result {
                Err(err) => {
                    stat["status"] = json!("request_failed");
                    // Only emit identifiers from this allowlist, never gateway text.
                    let lower = err.to_ascii_lowercase();
                    let markers: Vec<_> = [
                        "image_url",
                        "image input",
                        "image",
                        "invalid_image",
                        "unsupported_image",
                        "base64",
                        "png",
                        "mime",
                        "dimensions",
                        "too small",
                        "too large",
                        "detail",
                        "url",
                        "unsupported_parameter",
                        "max_completion_tokens",
                        "max_tokens",
                        "content",
                        "reasoning_effort",
                        "temperature",
                        "tool_choice",
                        "tools",
                        "function",
                        "schema",
                        "invalid_request",
                        "model_not_found",
                        "invalidendpointormodel",
                        "access",
                        "does not support",
                        "not supported",
                        "unsupported",
                        "responses",
                        "chat/completions",
                        "invalid_value",
                        "policy",
                        "not allowed",
                        "not available",
                        "invalid_model",
                        "deprecated",
                        "must be",
                        "required",
                        "quota",
                    ]
                    .into_iter()
                    .filter(|s| lower.contains(s))
                    .collect();
                    stat["markers"] = json!(markers);
                    stat["http"] = json!(err
                        .strip_prefix("HTTP ")
                        .and_then(|s| s.get(..3))
                        .and_then(|s| s.parse::<u16>().ok()));
                }
                Ok(reply) => {
                    let u = &reply["usage"];
                    let pt = u["prompt_tokens"].as_u64();
                    let ct = u["completion_tokens"].as_u64();
                    let cached = u["prompt_cache_hit_tokens"]
                        .as_u64()
                        .or_else(|| u["prompt_tokens_details"]["cached_tokens"].as_u64());
                    let cost = pt.zip(ct).map(|(p, c)| {
                        compute_usage_cost_with_cache(id, p, cached.unwrap_or_default(), c)
                    });
                    if let Some(v) = cost {
                        record_budget_spend(&root, v)
                    }
                    stat["pt"] = json!(pt);
                    stat["ct"] = json!(ct);
                    stat["cache"] = json!(cached);
                    stat["usd"] = json!(cost);
                    stat["total"] =
                        json!(u["total_tokens"].as_u64().or_else(|| pt?.checked_add(ct?)));
                    stat["status"] = json!(match task.hit(&reply) {
                        Some(true) => "hit",
                        Some(false) => "miss",
                        None if reply["choices"][0]["finish_reason"] == "length" => "truncated",
                        None => "invalid_call",
                    });
                }
            }
            AuditLogger::new(&root).record("synthetic_vision_benchmark", stat.clone());
            println!("VISION {stat}");
        }
    }
}

// Exercises two linked decisions with synthetic controls only. The fixture judges
// rectangles; there is no desktop dispatcher or screenshot capture in this test.
#[test]
#[ignore = "paid synthetic Responses SSE only; explicit opt-in"]
fn paid_synthetic_chain() {
    assert!(std::env::var("BOB_PILOT_SYNTHETIC_CHAIN").as_deref() == Ok("yes"));
    let root = crate::state::default_state_root();
    let available = routes(&root);
    let tools: Vec<_> = agent_tools().into_iter().filter(|t| t["function"]["name"] == "desktop_click").collect();
    assert_eq!(tools.len(),1);
    let mut passed=0;
    let ids=std::env::var("BOB_PILOT_SYNTHETIC_IDS").expect("two catalog IDs");
    assert_eq!(ids.split(',').count(),2);
    for (number,id) in ids.split(',').enumerate() {
        let Some(route)=available.iter().find(|r|r.reference==format!("openai/{id}")) else{
            println!("CHAIN {number} unavailable");continue
        };
        let mut cfg=route.config.clone();
        assert!(cfg.base_url.trim_end_matches('/')==Catalog::builtin().preset("openai").1.trim_end_matches('/'));
        assert!(responses::uses_responses_api(&cfg) && cfg.supports_vision);
        cfg.thinking_level="low".into();
        let mut history=vec![];
        let mut spend=0.;
        for (step,case) in CASES.iter().take(2).enumerate(){
            let limit=compute_usage_cost_with_cache(id,6000,0,1024);
            assert!(limit>0. && spend+limit<=cfg.max_task_usd.min(0.1) && check_budget_allowed(&root,limit).is_ok());
            assert!(blocked(&root).is_none());
            let img=format!("data:image/png;base64,{}",BASE64.encode(case.screenshot()));
            let prompt=format!("Synthetic test. {} Call desktop_click once. Use normalized coordinates 0..1000 for the center, hwnd 1. Do not explain.",case.prompt);
            history.push(json!({"role":"user","content":[{"type":"text","text":prompt},{"type":"image_url","image_url":{"url":img}}]}));
            let mut body=responses::build_responses_payload(&cfg,&history,&tools,Some(1024));
            body["tool_choice"]=json!({"type":"function","name":"desktop_click"});
            let progress=std::cell::Cell::new(0);
            let answer=WinHttpTransport.post_live(&cfg,&body,&||blocked(&root).is_some(),&|_|progress.set(progress.get()+1));
            let Ok(answer)=answer else{
                let err=answer.unwrap_err();
                let code=err.strip_prefix("HTTP ").and_then(|s|s.parse::<u16>().ok()).unwrap_or(0);
                println!("CHAIN {number} {step} failed http={code}");
                break
            };
            let u=&answer["usage"];
            let input=u["prompt_tokens"].as_u64().unwrap();
            let output=u["completion_tokens"].as_u64().unwrap();
            let cost=compute_usage_cost_with_cache(id,input,u["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0),output);
            spend+=cost;
            record_budget_spend(&root,cost);
            let hit=case.hit(&answer)==Some(true);
            println!("CHAIN {number} {step} hit={hit} input={input} output={output} usd={cost:.6} events={}",progress.get());
            if !hit || progress.get()==0 {break}
            let msg=answer["choices"][0]["message"].clone();
            let cid=msg["tool_calls"][0]["id"].clone();
            history.push(msg);
            history.push(json!({"role":"tool","tool_call_id":cid,"content":"simulated hit; no input sent"}));
            passed+=1;
        }
    }
    assert_eq!(passed,4);
}

#[test]
#[ignore = "paid synthetic image question, no tools or real pixels"]
fn paid_point_question() {
    let root = crate::state::default_state_root();
    let mut success = 0;
    let ids=std::env::var("BOB_PILOT_SYNTHETIC_IDS").expect("two official vision IDs");
    assert_eq!(ids.split(',').count(),2);
    assert_eq!(std::env::var("BP_SYNTHETIC_QUESTION").as_deref(),Ok("yes"));
    let available=routes(&root);
    for id in ids.split(',') {
        let mut cfg=available.iter().find(|r|r.reference==format!("openai/{id}")).unwrap().config.clone();
        assert_eq!(cfg.base_url.trim_end_matches('/'),Catalog::builtin().preset("openai").1.trim_end_matches('/'));
        assert!(cfg.supports_vision && responses::uses_responses_api(&cfg));
        cfg.thinking_level="low".into();
        for case in CASES.iter().filter(|c|c.cols==4) {
            let limit=compute_usage_cost_with_cache(id,2000,0,512);
            assert!(limit>0. && limit<=cfg.max_task_usd.min(0.05) && check_budget_allowed(&root,limit).is_ok());
            assert!(blocked(&root).is_none());
            let prompt="Which OPEN project has the highest Amount? Only output its project ID.";
            let image=format!("data:image/png;base64,{}",BASE64.encode(case.screenshot()));
            let message=json!({"role":"user","content":[{"type":"text","text":prompt},{"type":"image_url","image_url":{"url":image}}]});
            let body=responses::build_responses_payload(&cfg,&[message],&[],Some(512));
            let Ok(answer)=WinHttpTransport.post_live(&cfg,&body,&||blocked(&root).is_some(),&|_|{}) else{
                println!("synthetic question unavailable");
                continue;
            };
            let u=&answer["usage"];
            let input=u["prompt_tokens"].as_u64().unwrap();
            let output=u["completion_tokens"].as_u64().unwrap();
            let cost=compute_usage_cost_with_cache(id,input,0,output);
            record_budget_spend(&root,cost);
            let msg=&answer["choices"][0]["message"];
            let pass=msg["content"].as_str().is_some_and(|s|s.trim()==case.labels[case.target-3]) &&
                msg["tool_calls"].as_array().is_none_or(Vec::is_empty);
            println!("synthetic question {id} pass={pass} input={input} output={output} usd={cost:.7}");
            success+=usize::from(pass);
        }
    }
    assert_eq!(success,6);
}
