use super::*;

fn normalized(s: &str) -> Vec<char> {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn distance(a: &[char], b: &[char]) -> usize {
    let mut row = (0..=b.len()).collect::<Vec<_>>();
    for (i, x) in a.iter().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = row[j + 1];
            row[j + 1] = (diag + usize::from(x != y)).min(row[j] + 1).min(next + 1);
            diag = next;
        }
    }
    row[b.len()]
}

pub(super) fn sample(root: &Path, line: &str) -> Result<Vec<i16>, String> {
    let r = Route::select(root, "openai").ok_or("missing_tts")?;
    let mut buf = Vec::new();
    let body = json!({"model":"gpt-4o-mini-tts","voice":"coral","input":line,"instructions":"请用标准普通话清楚朗读原句，不要添加其他任何内容，正常说话速度。","response_format":"pcm"});
    let (status, _) = brain::winhttp_receive(
        &format!("{}/v1/audio/speech", r.origin),
        &r.key,
        "application/json",
        body.to_string().as_bytes(),
        20000,
        |part| {
            buf.extend_from_slice(part);
            Ok(false)
        },
    )
    .map_err(|_| "tts_network")?;
    if status != 200 {
        return Err(format!("tts_http_{status}"));
    }
    let samples = buf
        .chunks_exact(2)
        .map(|x| i16::from_le_bytes([x[0], x[1]]))
        .collect::<Vec<_>>();
    if !(4800..=360000).contains(&samples.len()) {
        return Err("tts_length".into());
    }
    Ok(resample(&samples, 24000, 16000))
}

#[test]
#[ignore = "paid, synthetic Mandarin only, requires explicit authorization"]
fn paid_mandarin() {
    assert_eq!(
        std::env::var("BOB_PILOT_PAID_MANDARIN").as_deref(),
        Ok("yes")
    );
    let root = crate::state::default_state_root();
    for p in ["gemini", "openai"] {
        let route = Route::select(&root, p);
        println!("{p} configured={}", route.is_some());
    }
    let mut ok = 0;
    let mut failed = 0;
    let stops = std::env::var("BP_STOPS").is_ok();
    let count = if std::env::var("BP_SMOKE").is_ok() {
        1
    } else if stops {
        3
    } else {
        6
    };
    let lines = [
        "这个按钮是做什么用的",
        "先暂停一下，不要发送",
        "只修改第二季度的销售金额，其他单元格保持不变",
        "打开视图菜单，把当前窗口放大一点",
        "停，别发送",
        "请帮我找到上个月的项目预算表",
    ];
    let subset = if stops {
        &["停，别发送", "等一下，只改第二行", "暂停"][..]
    } else {
        &lines[..]
    };
    for (i, line) in subset.iter().take(count).enumerate() {
        let pcm = sample(&root, line).unwrap_or_else(|e| panic!("synthetic_audio: {e}"));
        for p in if i % 2 == 0 {
            ["gemini", "openai"]
        } else {
            ["openai", "gemini"]
        } {
            if std::env::var("BP_ONLY").is_ok_and(|s| s != p) {
                continue;
            }
            let Some(route) = Route::select(&root, p) else {
                continue;
            };
            let start = Instant::now();
            let latched = Arc::new(AtomicBool::new(false));
            let flag = latched.clone();
            let stream = Stream::start(
                route,
                Arc::new(AtomicBool::new(false)),
                move |s| {
                    if freeze_preview(false, &s) {
                        flag.store(true, Ordering::Release)
                    }
                },
                None,
            );
            for (index, chunk) in pcm.chunks(1600).enumerate() {
                thread::sleep(
                    Duration::from_millis((index * 100 + chunk.len() / 16) as u64)
                        .saturating_sub(start.elapsed()),
                );
                stream.audio(chunk);
            }
            let end = start.elapsed().as_millis();
            let (result, stats) = stream.finish();
            let reference = normalized(line);
            if stops {
                let control = result.as_ref().ok().map(|t| intent(t));
                println!(
                    "guard: {p} case={} partial={} final={control:?}",
                    i + 1,
                    latched.load(Ordering::Acquire)
                );
            }
            let edits = result
                .as_ref()
                .ok()
                .map(|t| distance(&reference, &normalized(t)));
            if result.is_ok() {
                ok += 1
            } else {
                failed += 1
            }
            println!(
                "{}",
                json!({"case":i+1,"provider":p,"error":result.as_ref().err(),"duration_ms":end,"reference":reference.len(),"edits":edits,"hypothesis_length":result.as_ref().ok().map(|s|normalized(s).len()),"connect_ms":stats.connect_ms,"ready_ms":stats.ready_ms,"first_ms":stats.first_ms,"tail_ms":stats.finish_ms.saturating_sub(end),"sent_ms":stats.samples/16,"cost":stats.cost,"token_usage":stats.metered})
            );
        }
    }
    println!("summary: {ok} succeeded, {failed} failed");
    assert_eq!(
        ok,
        count
            * if std::env::var("BP_ONLY").is_ok() {
                1
            } else {
                2
            }
    );
}

// Paired real-time playback. All arms use the same in-memory samples, no desktop input.
#[test]
#[ignore = "paid, synthetic Mandarin only, explicit opt-in"]
fn paid_latency() {
    assert_eq!(
        std::env::var("BOB_PILOT_PAID_MANDARIN").as_deref(),
        Ok("yes")
    );
    let root = crate::state::default_state_root();
    let lines = [
        "这个按钮是做什么用的",
        "先暂停一下，不要发送",
        "只修改第二季度的销售金额，其他单元格保持不变",
        "打开视图菜单，把当前窗口放大一点",
        "停，别发送",
        "请帮我找到上个月的项目预算表",
    ];
    let pairs = if std::env::var("BP_SMOKE").is_ok() {
        1
    } else {
        3
    };
    let mut errors = 0;
    for pair in 0..pairs {
        if let Ok(start) = std::env::var("BP_LATENCY_FROM_PAIR") {
            if pair < start.parse::<usize>().expect("pair index") {continue;}
        }
        let a = pair * 2;
        let (Ok(first),Ok(second)) = (sample(&root,lines[a]),sample(&root,lines[a+1])) else {
            println!("tts_unavailable pair={pair}");
            errors+=1;
            continue;
        };
        let clips = [first,second];
        for provider in if pair % 2 == 0 {
            ["openai", "gemini"]
        } else {
            ["gemini", "openai"]
        } {
            if std::env::var("BP_ONLY").is_ok_and(|x| x != provider) {
                continue;
            }
            let original = Route::select(&root, provider).expect("missing test provider");
            let mut play = |index: usize, arm: &str| {
                let mut route = original.clone();
                if std::env::var("BP_TRACE_TYPES").is_ok() {
                    println!("turn {provider} {arm} {}", a + index + 1);
                }
                if arm == "baseline" {
                    route.delay = None
                }
                if arm != "reuse" {
                    session::clear();
                }
                let mut setup = 0;
                if arm == "warm" {
                    let opening = session::warm(route.clone()).unwrap();
                    if std::env::var("BP_SHORT_HOVER").is_ok() {
                        // A quick hover starts the handshake but does not wait for readiness.
                        thread::sleep(Duration::from_millis(300));
                    } else {
                        match opening.join().unwrap() {
                            Ok(ms) => setup = ms,
                            Err(code) => {
                                println!(
                                    "{}",
                                    json!({"p":provider,"case":a+index+1,"arm":arm,"path":"setup","sent":0,"cost":0.,"err":code,"ok":false})
                                );
                                errors += 1;
                                return;
                            }
                        }
                        thread::sleep(Duration::from_millis(250));
                    }
                }
                if arm == "reuse" {
                    thread::sleep(Duration::from_millis(850));
                }
                let pcm = &clips[index];
                let reference = normalized(lines[a + index]);
                let start = Instant::now();
                let stream = Stream::start(route, Arc::new(AtomicBool::new(false)), |_| {}, None);
                for (i, chunk) in pcm.chunks(1600).enumerate() {
                    thread::sleep(
                        Duration::from_millis((i * 100 + chunk.len() / 16) as u64)
                            .saturating_sub(start.elapsed()),
                    );
                    stream.audio(chunk);
                }
                let end = start.elapsed().as_millis();
                let onset = pcm
                    .chunks(320)
                    .position(|c| crate::voice::compute_pcm16_rms(c) >= 380.)
                    .map(|i| i * 20);
                let (result, s) = stream.finish();
                let edits = result
                    .as_ref()
                    .ok()
                    .map(|t| distance(&reference, &normalized(t)));
                let expected = match arm {
                    "warm" | "reuse" => arm,
                    _ => "cold",
                };
                let ok = result.is_ok()
                    && s.path == expected
                    && s.first_ms.is_some()
                    && s.samples == pcm.len();
                println!(
                    "{}",
                    json!({"p":provider,"case":a+index+1,"arm":arm,"path":s.path,"setup":setup,"onset":onset,"sent":s.samples/16,"ready":s.ready_ms,"first":s.first_ms,"tail":s.finish_ms.saturating_sub(end),"cost":s.cost,"meter":s.metered,"chars":reference.len(),"edits":edits,"err":result.as_ref().err(),"ok":ok})
                );
                if !ok {
                    errors += 1
                }
            };
            for j in 0..if std::env::var("BP_ONE_PAIR").is_ok() {
                1
            } else {
                2
            } {
                let i = (j + pair) % 2;
                if i == 0 && std::env::var("BP_HOT_ONLY").is_err() {
                    play(i, "baseline");
                    if provider == "openai" && std::env::var("BP_SKIP_FAST").is_err() {
                        play(i, "fast");
                    }
                }
                play(i, "warm");
                play(1 - i, "reuse");
                if i == 1 && std::env::var("BP_HOT_ONLY").is_err() {
                    if provider == "openai" && std::env::var("BP_SKIP_FAST").is_err() {
                        play(i, "fast");
                    }
                    play(i, "baseline");
                }
            }
            session::clear();
        }
    }
    assert_eq!(errors, 0);
}
