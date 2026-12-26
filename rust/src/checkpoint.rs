//! A continuation is owned by one HUD turn. No argument, title or cell
//! content from this structure goes into the history, audit or on disk.
use serde_json::Value;

#[derive(Clone, PartialEq)]
pub struct Target {
    hwnd: isize,
    pid: u32,
    process: String,
    title: String,
}

impl Target {
    pub fn capture(tool: &str, args: &Value) -> Option<Self> {
        if !matches!(tool, "desktop_batch" | "sheet_fill_cells") {
            return None;
        }
        #[cfg(windows)]
        {
            let hwnd = args["hwnd"].as_i64()? as isize;
            if hwnd == 0 {
                return None;
            }
            let win = crate::win32_desktop::get_window_info(Some(hwnd))?;
            Some(Self {
                hwnd,
                pid: win.pid,
                process: win.process_name,
                title: win.title,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = args;
            None
        }
    }
}

#[derive(Clone)]
pub struct Checkpoint {
    pub tool: String,
    pub remaining: Value,
    pub completed: usize,
    pub total: usize,
    target: Target,
}

impl std::fmt::Debug for Checkpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Checkpoint")
            .field("tool", &self.tool)
            .field("completed", &self.completed)
            .field("total", &self.total)
            .finish_non_exhaustive()
    }
}

pub fn pause_reason(result: &Value) -> Option<&str> {
    let actual = if result["status"] == "step_failed" {
        &result["results"].as_array()?.last()?["result"]
    } else {
        result
    };
    let reason = actual["status"].as_str()?;
    matches!(reason, "paused_user_busy" | "focus_lost" | "human_takeover" | "session_locked").then_some(reason)
}

impl Checkpoint {
    pub fn current_target(&self) -> Option<Target> {
        self.current().then(|| self.target.clone())
    }

    pub fn current(&self) -> bool {
        Target::capture(&self.tool, &self.remaining).as_ref() == Some(&self.target)
    }

    pub fn after(
        tool: &str,
        args: &Value,
        result: &Value,
        target: Option<Target>,
        prior: usize,
    ) -> Option<Self> {
        pause_reason(result)?;
        if result["outcome_unknown"] == true || result["write_uncertain"] == true {
            return None;
        }
        if result["skipped_human_edited"].as_u64().unwrap_or(0) > 0 {
            return None;
        }
        let (key, count) = match tool {
            "sheet_fill_cells" => ("cells", "filled_count"),
            "desktop_batch" => ("steps", "completed_steps"),
            _ => return None,
        };
        // Never replay a partially injected single step (for example half of a drag).
        if result["results"]
            .as_array()
            .and_then(|v| v.last())
            .is_some_and(|v| v["result"]["execution_status"] == "partially_dispatched")
        {
            return None;
        }
        if ["completed_inputs", "completed_utf16_units"]
            .iter()
            .any(|k| result[*k].as_u64().unwrap_or(0) > 0)
        {
            return None;
        }
        let n = result[count].as_u64()? as usize;
        let mut remaining = args.clone();
        let items = remaining[key].as_array_mut()?;
        if items.len() <= n
            || (key == "cells"
                && items
                    .iter()
                    .any(|c| !c["cell"].is_string() || !c["text"].is_string()))
        {
            return None;
        }
        let total = prior + items.len();
        items.drain(..n);
        Some(Self {
            tool: tool.into(),
            remaining,
            completed: prior + n,
            total,
            target: target?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn target() -> Option<Target> {
        Some(Target {
            hwnd: 1,
            pid: 1,
            process: "test".into(),
            title: "local".into(),
        })
    }
    #[test]
    fn two_pauses_consume_only_the_remaining_suffix() {
        let args = json!({"hwnd":1,"cells":[{"cell":"A1","text":"one"},{"cell":"A2","text":"two"},{"cell":"A3","text":"private"}]});
        let r = json!({"status":"focus_lost","filled_count":1});
        let partial = json!({"status":"focus_lost","filled_count":1,"completed_inputs":4});
        assert!(Checkpoint::after("sheet_fill_cells", &args, &partial, target(), 0).is_none());
        let a = Checkpoint::after("sheet_fill_cells", &args, &r, target(), 0).unwrap();
        let b = Checkpoint::after(&a.tool, &a.remaining, &r, target(), a.completed).unwrap();
        assert_eq!((b.completed, b.total), (2, 3));
        assert_eq!(b.remaining["cells"][0]["cell"], "A3");
        assert!(!format!("{b:?}").contains("private"));
    }

    #[test]
    fn nested_interrupts_never_replay_an_uncertain_step() {
        let args = json!({"steps":[{"op":"focus"},{"op":"type"}]});
        let mut r = json!({"status":"step_failed","completed_steps":1,"results":[{"result":{"ok":true}},{"result":{"status":"human_takeover","execution_status":"not_executed"}}]});
        assert_eq!(
            Checkpoint::after("desktop_batch", &args, &r, target(), 0)
                .unwrap()
                .remaining["steps"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        r["results"][1]["result"]["execution_status"] = json!("partially_dispatched");
        assert!(Checkpoint::after("desktop_batch", &args, &r, target(), 0).is_none());
        assert!(Checkpoint::after(
            "desktop_batch",
            &args,
            &json!({"status":"emergency_stopped"}),
            target(),
            0
        )
        .is_none());
    }
}
