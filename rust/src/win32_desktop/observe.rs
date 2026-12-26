//! Window-local pixel evidence for an optional single navigation click.
//! No tokens, global snapshot registry or permission cache.
use super::*;

fn rect(args: &Value) -> Option<[f64; 4]> {
    let a = args.as_array()?;
    if a.len() != 4 {
        return None;
    }
    let r = [
        a[0].as_f64()?,
        a[1].as_f64()?,
        a[2].as_f64()?,
        a[3].as_f64()?,
    ];
    (r.iter().all(|x| (0.0..=1000.0).contains(x)) && r[2] - r[0] >= 10. && r[3] - r[1] >= 10.)
        .then_some(r)
}

pub fn guard(w: &WindowInfo, area: &Value, png: &[u8]) -> Value {
    let fingerprint = crate::hitl::hash((w.hwnd, w.pid, &w.title, w.bbox(), png));
    json!({"crop_norm":area,"pixel_hash":format!("{fingerprint:016x}")})
}
pub fn matches(w: &WindowInfo, gate: &ActionGate, x: f64, y: f64, reference: &Value) -> bool {
    let Some(r) = rect(&reference["crop_norm"]) else {
        return false;
    };
    if x < r[0]
        || x > r[2]
        || y < r[1]
        || y > r[3]
        || w.is_minimized
        || w.is_elevated
        || !get_window_info(Some(w.hwnd)).is_some_and(|v| {
            navigation::identity(w, &v) && v.bbox() == w.bbox() && v.is_foreground && !v.is_elevated
        })
    {
        return false;
    }
    let Ok((meta, png)) = capture_crop(Some(w.hwnd), r, gate, false, None) else {
        return false;
    };
    guard(w, &meta["crop_norm"], &png)["pixel_hash"] == reference["pixel_hash"]
}
// Only for already approved unread rows. Hover may tint the background,
// but moving glyphs, disappearing badges or a different target must fail.
pub(crate) fn matches_row(w:&WindowInfo, gate:&ActionGate, x:f64, y:f64, reference:&Value, original:&[u8], verify_hover:impl FnOnce(bool)->bool)->bool {
    let Some(r)=rect(&reference["crop_norm"]) else{return false};
    if !(r[0]..=r[2]).contains(&x) || !(r[1]..=r[3]).contains(&y) {return false}
    let current=||get_window_info(Some(w.hwnd)).is_some_and(|v|navigation::identity(w,&v)
        && w.bbox()==v.bbox() && v.is_foreground && !v.is_minimized && !v.is_elevated);
    if !current(){return false}
    let Ok((_,now))=capture_crop(Some(w.hwnd),r,gate,false,None) else{return false};
    if !current(){return false}
    if original==now {return true}
    let Some((a,b,first))=crate::frames::decode(original) else{return false};
    let Some((c,d,last))=crate::frames::decode(&now) else{return false};
    let matched=(a,b)==(c,d) && hover_tint(&first,&last);
    if matched {return true}
    // Only while actually hovering. Re-sample the same region after local
    // recognition to close the race with incoming messages and animation.
    let pt=norm_to_screen_pixel(w.bbox(),x,y);
    let owner=|| get_cursor_pos()==pt && get_window_at_point(pt.0,pt.1)
        .is_some_and(|target|target.hwnd==w.hwnd && target.pid==w.pid);
    let reason=if (a,b)!=(c,d) {"size_changed"}
        else if !owner() {"point_changed"}
        else {
            let proof=if same_glyphs(a,b,&first,&last) {"glyphs_confirmed"}
                else if verify_hover(glyph_match(a,b,&first,&last,true)) {"identity_confirmed"}
                else {"appearance_changed"};
            if proof=="appearance_changed" {proof} else {
                std::thread::sleep(std::time::Duration::from_millis(32));
                if current() && capture_crop(Some(w.hwnd),r,gate,false,None)
                    .is_ok_and(|(_,last)|last==now) && current() && owner() {proof}
                else {"unstable"}
            }
        };
    if std::env::var_os("BOB_PILOT_TRACE_STEPS").is_some(){
        eprintln!("[step] row_guard {reason}");
    }
    matches!(reason,"identity_confirmed"|"glyphs_confirmed")
}

// Only used after a unique live row binding. Require unchanged badge pixels
// and glyph cores on the title side. Ignore uniform light/dark hover shading.
fn same_glyphs(w:usize,h:usize,a:&[u8],b:&[u8])->bool {
    glyph_match(w,h,a,b,false)
}
// Compact lettering also requires an independent badge/identity check.
fn glyph_match(w:usize,h:usize,a:&[u8],b:&[u8],compact:bool)->bool {
    if w<64 || h<12 || a.len()!=w*h*3 || b.len()!=a.len(){return false}
    let start=w*46/100;
    let light=|p:&[u8]| (p[0] as i16*3+p[1] as i16*6+p[2] as i16)/10;
    let background=|pixels:&[u8]|{
        let mut hist=[0usize;256];
        for row in pixels.chunks_exact(w*3){
            for p in row[start*3..].chunks_exact(3){hist[light(p) as usize]+=1}
        }
        let (level,count)=hist.iter().enumerate().max_by_key(|(_,v)|**v)?;
        (*count*3>=(w-start)*h).then_some(level as i16)
    };
    let trace=std::env::var_os("BOB_PILOT_TRACE_STEPS").is_some();
    let (Some(left),Some(right))=(background(a),background(b)) else{
        if trace {eprintln!("[step] row_background {w} {h}")}
        return false
    };
    let red=|p:&[u8]| p[0].saturating_sub(p[1].max(p[2]));
    let (mut badge,mut ink,mut columns)=(0,0,0u16);
    let (mut missing,mut changed)=(0,0);
    for (i,(p,q)) in a.chunks_exact(3).zip(b.chunks_exact(3)).enumerate(){
        let x=i%w;
        if x<start {
            if red(p).max(red(q))>=100 && red(p).min(red(q))<55 {missing+=1}
            if red(p).min(red(q))>=100 && p[0].min(q[0])>165 && x>=w/6 {badge+=1}
            continue
        }
        let (l,r)=(light(p)-left,light(q)-right);
        if l.abs().max(r.abs())>=70 {
            if l.signum()!=r.signum() || l.abs().min(r.abs())<40 || l.abs_diff(r)>55 {changed+=1}
            ink+=1;
            columns|=1<<((x-start)*12/(w-start));
        }
    }
    let spans=columns.count_ones();
    if trace {eprintln!("[step] row_pixels {w} {h} {left} {right} {badge} {missing} {ink} {changed} {spans}")}
    missing==0 && changed==0 && badge>=24 && if compact {
        ink>=100 && spans>=3 && left.abs_diff(right)<=32
    }else{ink>=48 && spans>=5}
}

#[test]
fn hover_needs_matching_glyphs_and_badge() {
    let mut a=vec![250u8;120*30*3];
    let mut b=vec![205u8;a.len()];
    for frame in [&mut a,&mut b] {
        for y in 9..19 {
            for x in 32..42 {let k=(y*120+x)*3;frame[k..k+3].copy_from_slice(&[230,35,40]);}
            for x in (58..110).step_by(4) {let k=(y*120+x)*3;frame[k..k+3].fill(20);}
        }
    }
    assert!(same_glyphs(120,30,&a,&b));
    let k=(120*12+58)*3;
    b[k..k+3].fill(205);
    assert!(!same_glyphs(120,30,&a,&b));
    b[k..k+3].fill(20);
    b[(120*12+32)*3..(120*12+33)*3].fill(255);
    assert!(!same_glyphs(120,30,&a,&b));
}

#[test]
fn compact_ink_requires_independent_binding(){
    let mut a=vec![24;192*30*3];
    let mut b=vec![39;a.len()];
    for frame in [&mut a,&mut b] {
        for y in 9..19 {
            for x in 50..60 {let k=(y*192+x)*3;frame[k..k+3].copy_from_slice(&[230,35,40]);}
            for x in (90..114).step_by(2) {let k=(y*192+x)*3;frame[k..k+3].fill(230);}
        }
    }
    assert!(!same_glyphs(192,30,&a,&b));
    assert!(glyph_match(192,30,&a,&b,true));
    b[(192*11+92)*3..(192*11+93)*3].fill(39);
    assert!(!glyph_match(192,30,&a,&b,true));
}

fn hover_tint(before:&[u8],after:&[u8])->bool {
    if before.len()!=after.len() || before.len()<3*64 {return false}
    let mut ink=0;
    let mut base=0;
    let mut delta=[0i16;3];
    let mut histogram=[[0u32; 65];3];
    for (i,(&a,&b)) in before.iter().zip(after).enumerate() {
        let shift=b as i16-a as i16;
        if shift.abs()>32 {return false}
        histogram[i%3][(shift+32) as usize]+=1;
    }
    for (channel,h) in histogram.iter().enumerate(){
        delta[channel]=h.iter().enumerate().max_by_key(|(_,n)|*n).unwrap().0 as i16-32;
    }
    for (a,b) in before.chunks_exact(3).zip(after.chunks_exact(3)){
        // Antialiased edge pixels can cross a single red threshold on hover.
        // Require every core badge pixel to stay red, in both directions.
        let red=|p:&[u8],margin:u8|p[0]>160 && p[0]>p[1].saturating_add(margin) && p[0]>p[2].saturating_add(margin-10);
        if red(a,90) && !red(b,65) || red(b,90) && !red(a,65){return false}
        let mut background=true;
        for i in 0..3 {
            let diff=b[i] as i16-a[i] as i16;
            if diff<0.min(delta[i])-6 || diff>0.max(delta[i])+6 {return false}
            background &= (diff-delta[i]).abs()<=2;
        }
        if background {base+=1}
        if a.iter().any(|&p|p.abs_diff(before[0])>70) {ink+=1}
    }
    // An icon can occupy much of the crop. Its unchanged pixels are also
    // evidence as long as a substantial region follows the same tint.
    ink>=20 && base*3*3>=before.len()
}

#[test]
fn hover_preserves_glyphs_and_badge() {
    let mut before=vec![255u8;300];
    before[0..3].copy_from_slice(&[255,30,40]);
    before[120..210].fill(20);
    let mut after=before.clone();
    for k in after.iter_mut().skip(3) {if *k==255 {*k=235}}
    assert!(hover_tint(&before,&after));
    after[120..123].fill(235);
    assert!(!hover_tint(&before,&after));
    after[120..123].fill(20);
    after[..3].fill(235);
    assert!(!hover_tint(&before,&after));
    assert!(!hover_tint(&[255;300],&[245;300]));
    before[0..3].copy_from_slice(&[230,162,166]);
    after[0..3].copy_from_slice(&[219,157,161]);
    assert!(hover_tint(&before,&after));
}
pub fn stable_crop(
    w: &WindowInfo,
    r: [f64; 4],
    gate: &ActionGate,
    ks: &KillSwitch,
    ocr: bool,
) -> Result<(Value, Vec<u8>), String> {
    let mut last = None;
    for n in 0..4 {
        if n > 0 {
            std::thread::sleep(std::time::Duration::from_millis(220))
        }
        if ks.is_triggered() || crate::input_guard::INPUT.closing() {
            return Err("cancelled".into());
        }
        let same = || {
            get_window_info(Some(w.hwnd)).is_some_and(|v| {
                navigation::identity(w, &v)
                    && v.bbox() == w.bbox()
                    && !v.is_minimized
                    && !v.is_elevated
            })
        };
        if !same() {
            return Err("target_changed".into());
        }
        let (mut meta, png) = capture_crop(Some(w.hwnd), r, gate, false, None)?;
        if !same() || ks.is_triggered() {
            return Err("target_changed".into());
        }
        if last.as_ref() == Some(&png) {
            if ocr {
                let (width, height, data) = crate::frames::decode(&png).ok_or("invalid_frame")?;
                meta["ocr"] = crate::ocr::recognize(width as u32, height as u32, &data);
            }
            meta["stable_observation"] = json!(true);
            meta["visual_guard"] = guard(w, &meta["crop_norm"], &png);
            return Ok((meta, png));
        }
        last = Some(png);
    }
    Err("observation_unstable".into())
}
#[test]
fn guard_rejects_inverted_or_nonlocal_regions() {
    assert!(rect(&json!([30, 10, 60, 90])).is_some());
    for r in [
        json!([30, 10, 10, 90]),
        json!([-1, 0, 50, 80]),
        json!([0, 0, 2000, 10]),
        json!([1, 2, 3]),
    ] {
        assert!(rect(&r).is_none())
    }
}
