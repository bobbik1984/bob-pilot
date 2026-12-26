//! Optional CLI run allowance. Reserve before transport, even on retries.
//! The caller accounts for unresolved reservations across invocations.
use serde_json::Value;
use std::sync::Mutex;

pub(super) struct Allowance {
    remaining: Mutex<u64>,
    input: u64,
    output: u64,
}

fn input_bound(v: &Value) -> u64 {
    match v {
        Value::Object(o) => o.iter().fold(4u64, |sum, (key, val)| {
            let image = key == "image_url"
                && matches!(v["type"].as_str(), Some("input_image" | "image_url"))
                && val
                    .as_str()
                    .or_else(|| val["url"].as_str())
                    .is_some_and(|s| s.starts_with("data:image/"));
            sum.saturating_add(key.len() as u64 + 8)
                .saturating_add(if image { 16384 } else { input_bound(val) })
        }),
        Value::Array(a) => a
            .iter()
            .fold(4u64, |s, e| s.saturating_add(input_bound(e) + 8)),
        _ => v.to_string().len() as u64 + 4,
    }
}
impl Allowance {
    pub(super) fn parse(spec: &str) -> Option<Self> {
        let mut nums = spec
            .split(',')
            .map(|n| n.parse::<u64>().ok().filter(|x| *x > 0));
        let a = Self {
            remaining: Mutex::new(nums.next()??),
            input: nums.next()??,
            output: nums.next()??,
        };
        nums.next().is_none().then_some(a)
    }
    pub(super) fn request(
        &self,
        payload: &Value,
        limit_key: &str,
        send: impl FnOnce(&Value) -> Result<Value, String>,
    ) -> Result<Value, String> {
        let mut balance = self.remaining.lock().map_err(|_| "allowance_unknown")?;
        let limit = payload
            .get(limit_key)
            .and_then(Value::as_u64)
            .unwrap_or(2048)
            .min(2048);
        let reserve = (input_bound(payload) + 2048)
            .saturating_mul(self.input)
            .saturating_add(limit.saturating_mul(self.output));
        if *balance < reserve || reserve == u64::MAX {
            return Err("allowance_exhausted".into());
        }
        *balance -= reserve;
        eprintln!("[allowance] reserve {reserve}");
        let mut body = payload.clone();
        body[limit_key] = Value::from(limit);
        let reply = send(&body)?;
        let usage = &reply["usage"];
        let used = usage["prompt_tokens"]
            .as_u64()
            .filter(|n| *n > 0)
            .zip(usage["completion_tokens"].as_u64())
            .map(|(i, o)| {
                i.saturating_mul(self.input)
                    .saturating_add(o.saturating_mul(self.output))
            });
        if reply["model"] != payload["model"] || used.is_none_or(|u| u > reserve) {
            *balance = 0;
            return Err("allowance_unmetered".into());
        }
        let paid = used.unwrap();
        *balance += reserve - paid;
        eprintln!("[allowance] settle {paid}");
        Ok(reply)
    }
}
#[test]
fn rc4_reserve_before_send_and_keep_uncertain_costs() {
    use serde_json::json;
    let a = Allowance::parse("30000,2,10").unwrap();
    let body = json!({"model":"test","input":[]});
    assert!(Allowance::parse("1,0,2").is_none());
    assert!(a
        .request(&body, "max_output_tokens", |v| {
            assert_eq!(v["max_output_tokens"], 2048);
            Ok(json!({"model":"test","usage":{"prompt_tokens":50,"completion_tokens":30}}))
        })
        .is_ok());
    assert_eq!(*a.remaining.lock().unwrap(), 29600);
    assert!(a
        .request(&body, "max_output_tokens", |_| Err("lost".into()))
        .is_err());
    assert!(a
        .request(&body, "max_output_tokens", |_| panic!(
            "retry escaped allowance"
        ))
        .is_err());
    let b = Allowance::parse("100000,2,10").unwrap();
    assert!(b
        .request(&body, "max_output_tokens", |_| Ok(json!({"model":"test"})))
        .is_err());
    assert_eq!(*b.remaining.lock().unwrap(), 0);
}
