//! In-memory evidence only. Neither pixel buffers nor OCR strings enter diagnostics.
use super::*;
pub(super) fn key(s: &str) -> String {
    crate::state::sanitize_text(s)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
// A secondary recognition can explain a bad whole-frame read only if
// the original line independently supports a long contiguous part of it.
fn heading_support(text:&str,expected:&str)->bool {
    expected.chars().collect::<Vec<_>>().windows(8)
        .any(|span|text.contains(&span.iter().collect::<String>()))
}
fn latin_variant(a:&str,b:&str)->bool{
    a.len()==b.len() && a.bytes().zip(b.bytes()).all(|(x,y)|x==y || matches!((x,y),(b'i',b'l')|(b'l',b'i')))
}
#[cfg(any(windows,test))]
fn confirmed_label(expected:&str,read:impl Fn(usize)->Option<String>)->Option<String>{
    let first=read(2)?;
    if first.is_empty() || first!=expected {return None}
    read(3).filter(|second|*second==first)
}
#[derive(Default,Clone)]
pub(super) struct Layout {
    pub alternate: Option<Vec<String>>,
    pub lines: Vec<(u32, u32, String)>,
    badges: Vec<(u32, u32)>,
    marks: Vec<(u32, u32, u64)>,
}
impl Layout {
    #[cfg(windows)]
    pub fn image(bytes: &[u8]) -> Option<Self> {
        Self::pass(bytes,false)
    }
    #[cfg(windows)]
    fn pass(bytes:&[u8],english:bool)->Option<Self> {
        let (w, h, rgb) = crate::frames::decode(bytes)?;
        let (w, h, rgb) =
            crate::win32_desktop::downscale_rgb_bilinear(w as u32, h as u32, &rgb, 1440);
        if w < 3 || h < 3 {return None;}
        // Enlarge small UI glyphs only for local OCR. Keep badge coordinates and
        // uploaded frame unchanged. Integer scaling avoids blurring the strokes.
        let mut scaled=Vec::with_capacity(rgb.len()*4);
        for line in rgb.chunks_exact(w as usize*3){
            let start=scaled.len();
            for px in line.chunks_exact(3){scaled.extend_from_slice(px);scaled.extend_from_slice(px);}
            scaled.extend_from_within(start..);
        }
        let data = crate::ocr::layout_pass(w*2,h*2,&scaled,true,english);
        let mut words = Vec::new();
        for v in data["words"].as_array()? {
            let t = key(v[0].as_str()?);
            if !t.is_empty() {
                words.push((v[1].as_f64()? as u32, v[2].as_f64()? as u32, t))
            }
        }
        words.sort_by_key(|a| a.1);
        let mut lines = Vec::new();
        while !words.is_empty() {
            let y = words[0].1;
            // Cropped headings have a different normalized height. Allow up
            // to three physical pixels for the baseline of mixed fonts.
            let end = words.partition_point(|v| v.1 <= y + (3000 / h).clamp(6,40));
            let mut row: Vec<_> = words.drain(..end).collect();
            row.sort_by_key(|v| v.0);
            let mut group = String::new();
            let mut start = row[0].0;
            let mut prev = start;
            for (x, _, text) in row {
                if x > prev + 40 {
                    lines.push((start, y, std::mem::take(&mut group)));
                    start = x;
                }
                prev = x + 5 * text.chars().count() as u32;
                group.push_str(&text);
            }
            lines.push((start, y, group));
        }
        // Require a compact patch of badge-coloured pixels in the list column.
        let mut badges = Vec::new();
        for y in (1..h - 1).step_by(2) {
            for x in (1..w * 3 / 5).step_by(2) {
                let i = ((y * w + x) * 3) as usize;
                let red = |k: usize| {
                    rgb[k] > 160
                        && rgb[k] > rgb[k + 1].saturating_add(65)
                        && rgb[k] > rgb[k + 2].saturating_add(55)
                };
                if red(i) && red(i + 3) && red(i + 3 * w as usize) {
                    badges.push((1000 * x / w, 1000 * y / h))
                }
            }
        }
        let marks = patches(&badges, w, h, &rgb);
        let mut result=Self {lines,badges,marks,alternate:None};
        if !english {result.refine_labels(w,h,&rgb)}
        Some(result)
    }
    // Only a near-collision triggers extra local OCR. The two new reads
    // must agree exactly, without any fuzzy matching at the click gate.
    #[cfg(windows)]
    fn refine_labels(&mut self,w:u32,h:u32,rgb:&[u8]){
        let mut remaining=3;
        for i in 0..self.lines.len() {
            let (x,y,s)=&self.lines[i];
            let n=s.chars().count();
            if !(6..=32).contains(&n) || *x>=450 || !(20..980).contains(y)
                || self.pin(*x,*y).is_none() || self.adjacent_badge(*x,*y).is_none() {continue}
            let mut siblings=self.lines.iter().filter(|(a,b,t)|{
                x.abs_diff(*a)<10 && y.abs_diff(*b)>35 && t.chars().count()>n
                    && t.chars().zip(s.chars()).filter(|(c,d)|c!=d).count()==1
            });
            let Some((_,_,longer))=siblings.next() else {continue};
            if siblings.next().is_some() {continue}
            let prefix:String=longer.chars().take(n).collect();
            if remaining==0 {break}
            remaining-=1;
            let end=self.lines.iter().filter(|(a,b,_)|*a>*x+35 && y.abs_diff(*b)<10)
                .map(|(a,_,_)|*a-3).min().unwrap_or(*x+220);
            let (l,r,t,b)=(x.saturating_sub(4)*w/1000,end*w/1000,(y-16)*h/1000,(y+16)*h/1000);
            if l>=r || r>w || t>=b || b>h {continue}
            let reread=|scale:usize| {
                let mut crop=Vec::new();
                for j in t..b {
                    let start=crop.len();
                    for px in rgb[((j*w+l)*3) as usize..((j*w+r)*3) as usize].chunks_exact(3) {
                        for _ in 0..scale {crop.extend_from_slice(px)}
                    }
                    let stop=crop.len();
                    for _ in 1..scale {crop.extend_from_within(start..stop)}
                }
                let o=crate::ocr::recognize_layout((r-l)*scale as u32,(b-t)*scale as u32,&crop,true);
                let words=o["words"].as_array()?;
                let text=words.iter().filter_map(|a|a[0].as_str()).collect::<String>();
                Some(key(&text))
            };
            if let Some(label)=confirmed_label(&prefix,reread) {self.lines[i].2=label;}
        }
    }

    // A small heading next to a coloured icon can disappear from whole-window
    // OCR. Re-read only the top strip of the SAME frame, never a later window.
    #[cfg(windows)]
    pub fn recover_heading(&mut self, bytes:&[u8], label:&str, column:u32) {
        if self.body(label,column).is_some(){return}
        // A different OCR language can disambiguate Latin glyphs. Require an
        // exact heading in the same pixels; never use a fuzzy label for input.
        let latin=key(label);
        if latin.len()>=3 && latin.chars().all(|c|c.is_ascii_alphanumeric())
            && latin.chars().any(|c|c.is_ascii_alphabetic()) {
            if let Some(en)=Self::pass(bytes,true){
                if let Some((x,y))=en.heading(label,column){
                    let exact=en.lines.iter().any(|(l,t,s)|*l==x && *t==y && s==&latin);
                    let near=|i:u32,j:u32|i.abs_diff(x)<=24 && j.abs_diff(y)<=12;
                    let conflict=self.lines.iter().any(|(l,t,s)|*l>column+50 && *t<160
                        && (s==&latin || (near(*l,*t) && !latin_variant(s,&latin))));
                    if exact && !conflict {
                        // Replace only the corresponding ambiguous glyph run,
                        // preserving non-Latin body evidence and original marks.
                        for (l,t,s) in &mut self.lines {
                            if latin_variant(s,&latin) && en.lines.iter().any(|(a,b,v)|
                                v==&latin && a.abs_diff(*l)<=12 && b.abs_diff(*t)<=12) {
                                *s=latin.clone();
                            }
                        }
                        if self.heading(label,column).is_some(){return}
                    }
                }
            }
        }
        let Some((width,height,pixels))=crate::frames::decode(bytes) else{return};
        let left=((column+95).max(290) as usize*width+500)/1000;
        let right=(width*840+500)/1000;
        let bottom=(height*112+500)/1000;
        if left+32>=right || bottom<16 || right-left>2880 || bottom>1440{return}
        let mut band=Vec::with_capacity((right-left)*bottom*3);
        for line in pixels.chunks_exact(width*3).take(bottom){
            band.extend_from_slice(&line[left*3..right*3]);
        }
        let dark=band.iter().filter(|v|**v<100).count()>band.len()/2;
        let expected=key(label);
        let prefix=label.trim_end().ends_with(['…','.']) && expected.chars().count()>=8;
        if expected.chars().count()>=2 {
            // Two independent binarizations of the native title lane. A
            // leading icon can be OCR text too. Keep its gap outside the name.
            let w=right-left;
            let top=bottom/4;
            let h=bottom/2;
            let mut hits=Vec::new();
            for threshold in [110,190] {
                let binary=band[top*w*3..(top+h)*w*3].iter().map(|&p|
                    if (p>threshold)==dark {0}else{255}).collect::<Vec<u8>>();
                let o=crate::ocr::recognize_layout(w as u32,h as u32,&binary,true);
                let Some(words)=o["words"].as_array() else{break};
                let mut runs:Vec<(u32,u32,String)>=Vec::new();
                let mut prev=0;
                for word in words {
                    let text=key(word[0].as_str().unwrap_or_default());
                    if text.is_empty(){continue}
                    let x=word[1].as_f64().unwrap_or_default() as u32;
                    let y=word[2].as_f64().unwrap_or_default() as u32;
                    if let Some((_,t,s))=runs.last_mut().filter(|(_,t,_)|
                        x>=prev && x-prev<=38 && t.abs_diff(y)<=90){
                        s.push_str(&text);
                        *t=(*t+y)/2;
                    }else{runs.push((x,y,text));}
                    prev=x;
                }
                let mut matches=runs.into_iter().filter(|(_,_,s)|s==&expected || (prefix && s.starts_with(&expected)));
                let Some((x,y,s))=matches.next() else{break};
                if matches.next().is_some(){break}
                hits.push((((left*1000+x as usize*w)/width) as u32,
                    ((top*1000+y as usize*h)/height) as u32,s));
            }
            if let [a,b]=hits.as_slice(){
                if a.0.abs_diff(b.0)<=3 && a.1.abs_diff(b.1)<=3 && (prefix || a.2==b.2) {
                    self.merge_heading(label,column,vec![a.clone()]);
                    if self.body(label,column).is_some(){return}
                }
            }
        }
        if (2..=5).contains(&expected.chars().count()) && !label.trim_end().ends_with(['…','.']) {
            if let Some((x,y))=super::short_heading::locate(&band,right-left,bottom,dark,&expected) {
                let pos=(((left+x)*1000/width) as u32,(y*1000/height) as u32,expected.clone());
                self.isolated_heading(label,column,pos);
                if self.heading(label,column).is_some(){return}
            }
        }
        if dark {for v in &mut band {*v=255-*v;}}
        for pass in 0..=1 {
            if pass==1 {for v in &mut band {*v=255-*v;}}
            let Ok(png)=encode_png_rgb((right-left) as u32,bottom as u32,&band) else{return};
            let Some(local)=Self::image(&png) else{return};
            let lines=local.lines.into_iter().map(|(x,y,s)|(
                ((left*1000+x as usize*(right-left))/width) as u32,
                (y as usize*bottom/height) as u32,s
            )).collect();
            self.merge_heading(label,column,lines);
            if self.body(label,column).is_some(){return}
        }
    }
    // Called only for a unique isolated glyph run verified at two scales.
    // A dim duplicate subtitle may be joined to the primary by whole-frame OCR.
    fn isolated_heading(&mut self,label:&str,column:u32,pos:(u32,u32,String)){
        let (x,y,k)=&pos;
        if key(label)!=*k || k.chars().count()<2 || *x<=column+50 || *y>=110 {return}
        let twice=k.repeat(2);
        if self.lines.iter().any(|(l,t,s)| *l>column+50 && *t<160 && s==k && (l.abs_diff(*x)>24 || t.abs_diff(*y)>12)){return}
        let near=|(l,t,s):&(u32,u32,String)|l.abs_diff(*x)<=24 && t.abs_diff(*y)<=12 && s.starts_with(&twice);
        if self.lines.iter().filter(|r|near(r)).count()==1{
            if let Some(row)=self.lines.iter_mut().find(|r|near(r)){*row=pos;}
        }else{
            self.merge_heading(label,column,vec![pos]);
        }
    }
    fn merge_heading(&mut self,label:&str,column:u32,lines:Vec<(u32,u32,String)>){
        let expected=key(label);
        if expected.chars().count()<2 {return}
        let truncated=label.trim_end().ends_with(['…','.']) && expected.chars().count()>=6;
        let mut candidates=lines.iter().filter(|(x,y,s)|*x>column+50 && *y<115 &&
            (*s==expected || (truncated && s.starts_with(&expected))));
        let Some((x,y,s))=candidates.next() else{return};
        if candidates.next().is_some() || self.lines.iter().any(|(l,t,text)| {
            *l>column+50 && *t<160 && (text==s || (x.abs_diff(*l)<=24 && y.abs_diff(*t)<=10 && text.chars().count()>1 && !s.contains(text)
                && !(truncated && heading_support(text,&expected))))
        }){return}
        self.lines.push((*x,*y,s.clone()));
    }
    pub fn structured(html: &str) -> Self {
        let mut page = Self::default();
        for line in html.lines().take(3000) {
            let Some((_, pos)) = line.split_once("xy=\"") else {
                continue;
            };
            let Some((coords, node)) = pos.split_once('\"') else {
                continue;
            };
            let Some((x, y)) = coords.split_once(',') else {
                continue;
            };
            let (Ok(x), Ok(y)) = (x.parse::<u32>(), y.parse::<u32>()) else {
                continue;
            };
            let Some((_, text)) = node.split_once('>') else {
                continue;
            };
            let t = key(text.split('<').next().unwrap_or(""));
            if x > 1000 || y > 1000 || t.is_empty() {
                continue;
            }
            // A naked number in a generic control might be a date or a price.
            let count = if line.trim_start().starts_with("<badge ") {
                Some(t.as_str())
            } else {
                t.strip_prefix("未读").or_else(|| t.strip_prefix("unread"))
            };
            if count
                .and_then(|s| s.parse::<u32>().ok())
                .is_some_and(|v| v > 0 && v <= 9999)
            {
                page.badges.extend([(x, y); 4]);
            }
            page.lines.push((x, y, t));
        }
        page
    }
    #[cfg(windows)]
    pub(super) fn list_fingerprint(&self) -> Option<u64> {
        let mut ids:Vec<_>=self.marks.iter().map(|m|m.2).collect();
        ids.sort_unstable();
        (!ids.is_empty()).then(||crate::hitl::hash(ids))
    }
    pub fn pin(&self, x: u32, y: u32) -> Option<u64> {
        let mut candidates = self
            .marks
            .iter()
            .filter(|(l, t, _)| l.abs_diff(x) <= 120 && t.abs_diff(y) <= 31);
        let mark = candidates.next()?.2;
        if candidates.next().is_some() || self.marks.iter().filter(|m| m.2 == mark).count() != 1 {
            return None;
        }
        Some(mark)
    }
    pub fn follow(&self, mark: u64, column: u32) -> Option<(u32, u32)> {
        let mut rows = self
            .marks
            .iter()
            .filter(|(x, _, h)| *h == mark && x.abs_diff(column) <= 120);
        let (x, y, _) = *rows.next()?;
        rows.next().is_none().then_some((x, y))
    }
    // A complete long title and a longer, unbadged sibling are not
    // duplicate identities. Require an exact span with its own badge.
    // Never infer a match by discarding identical or truncated labels.
    fn unique_span(&self,label:&str,column:u32)->Option<Option<(u32,u32)>> {
        let k=key(label);
        if k.chars().count()<2 {return None}
        let mut rows=self.lines.iter()
            .filter(|(x,_,s)| *x<500 && x.abs_diff(column)<=130 && s.starts_with(&k))
            .peekable();
        let Some(first)=rows.next() else {return Some(None)};
        if rows.peek().is_none(){return Some(Some((first.0,first.1)))}
        if k.chars().count()<6 || label.trim_end().ends_with(['…','.']) {return None}
        let mut exact=None;
        for (x,y,s) in std::iter::once(first).chain(rows) {
            if *s==k {
                if exact.replace((*x,*y)).is_some() {return None}
            } else if self.badges.iter().any(|(bx,by)| *bx<*x && x-bx<115 && by.abs_diff(*y)<=24) {
                return None
            }
        }
        let (x,y)=exact?;
        self.adjacent_badge(x,y).map(|_| Some((x,y)))
    }
    // Unique label + adjacent badge. No matching on old coordinates alone.
    pub fn locate(&self,label:&str,column:u32)->Option<(u32,u32)> {
        let (x,y)=self.unique_span(label,column)??;
        self.adjacent_badge(x,y)
    }
    fn adjacent_badge(&self,x:u32,y:u32)->Option<(u32,u32)> {
        let mut nearby = self
            .badges
            .iter()
            .filter(|(bx, by)| *bx < x && x - bx < 115 && by.abs_diff(y) <= 24);
        let a = nearby.next()?;
        if nearby.take(3).count() < 3 || a.0 == 0 {
            return None;
        }
        Some((x + 6, y))
    }
    // A moved label must remain unambiguous. Reject disagreement between
    // independent detectors instead of clicking whichever was checked first.
    pub fn resolve(&self,label:&str,column:u32,mark:Option<u64>)->Option<(u32,u32)>{
        self.bind_label(label,column,mark).filter(|(x,_)|x.abs_diff(column)<=35)
    }
    // The agent supplies a row CENTER, whereas OCR and badge detectors return
    // the first text run. Bind once within the existing detector search radius.
    // Later observations compare detector to detector using the tighter limit.
    pub fn bind_label(&self,label:&str,column:u32,mark:Option<u64>)->Option<(u32,u32)>{
        let first=self.unique_span(label,column)?;
        let text=first.and_then(|(x,y)| self.adjacent_badge(x,y));
        let image=mark.and_then(|m|self.follow(m,column));
        if let (Some((_,y)),Some((_,j)))=(first,image){
            if y.abs_diff(j)>18{return None}
        }
        text.or(image)
    }
    // On hover the entire background can change. A fresh, unique text
    // binding at the same point plus the same adjacent badge is independent
    // evidence. A pixel-only anchor cannot opt into this fallback.
    #[cfg(windows)]
    pub(super) fn same_row(&self,now:&Self,label:&str,x:u32,y:u32)->bool {
        let Some((a,b))=self.locate(label,x) else{return false};
        let Some((c,d))=now.locate(label,x) else{return false};
        if a.abs_diff(x)>8 || b.abs_diff(y)>8 || a.abs_diff(c)>3 || b.abs_diff(d)>3 {return false}
        let badge=|p:&Self|p.badges.iter().copied().filter(|(i,j)|*i<a && a-i<90 && b.abs_diff(*j)<=24).collect::<Vec<_>>();
        let first=badge(self);
        first.len()>=4 && first==badge(now)
    }
    // Long labels can wrap into separate OCR spans. Require the uniquely
    // pinned visual mark AND the same unique leading text span on both frames.
    #[cfg(windows)]
    pub(super) fn same_pinned_span(&self,now:&Self,label:&str,point:(u32,u32),mark:u64)->bool{
        let (x,y)=point;
        if self.follow(mark,x)!=Some(point){return false}
        let prefix:String=key(label).chars().take(6).collect();
        if prefix.chars().count()!=6{return false}
        let span=|p:&Self| {
            let mut rows=p.lines.iter().filter(|(l,_,s)| *l<500 && s.starts_with(&prefix));
            let (a,b,s)=rows.next()?;
            (rows.next().is_none() && a.abs_diff(x)<=24 && b.abs_diff(y)<=15).then(||(*a,*b,s.clone()))
        };
        let Some((a,b,name))=span(self) else{return false};
        let Some((c,d,after))=span(now) else{return false};
        if name!=after || a.abs_diff(c)>3 || b.abs_diff(d)>3{return false}
        let nearby=|p:&Self|p.badges.iter().copied().filter(|(i,j)|*i<x && x-i<50 && j.abs_diff(y)<=19).collect::<Vec<_>>();
        let pixels=nearby(self);
        pixels.len()>=9 && pixels==nearby(now)
    }
    #[cfg(windows)]
    pub(super) fn pinned_badge(&self, now:&Self, point:(u32,u32), mark:u64)->bool {
        let (x,y)=point;
        if self.follow(mark,x)!=Some(point) || now.pin(x,y).and_then(|id|now.follow(id,x))!=Some(point) {return false}
        let nearby=|p:&Self|p.badges.iter().copied().filter(|(i,j)|*i<x && x-i<50 && j.abs_diff(y)<=19).collect::<Vec<_>>();
        let pixels=nearby(self);
        pixels.len()>=12 && pixels==nearby(now)
    }
    pub fn heading(&self, label: &str, col: u32) -> Option<(u32,u32)> {
        let k = key(label);
        if k.is_empty() {
            return None;
        }
        let mut heads = self.lines.iter().filter(|(x, y, s)| {
            *x > col + 50
                && *y < 160
                && (s == &k
                    || (label.trim_end().ends_with(['…','.']) && k.chars().count() >= 6 && s.starts_with(&k))
                    || s.strip_prefix(&k)
                        .is_some_and(|t| t.len() <= 6 && t.chars().all(|c| c.is_ascii_digit())))
        });
        let (x, y, _) = heads.next()?;
        if heads.next().is_some() {
            return None;
        }
        Some((*x,*y))
    }
    // Re-read only the same verified body at native scale. A local high
    // contrast pass helps small text, inverted panels and embedded cards.
    // Never include the header, sidebar or editor in the second reading.
    #[cfg(windows)]
    pub fn reread_body(&mut self, png:&[u8], label:&str,col:u32) {
        let Some((x,y))=self.heading(label,col) else{return};
        let Some((w,h,rgb))=crate::frames::decode(png) else{return};
        let l=(x.min(col+180).max(col+55) as usize*w).div_ceil(1000);
        let t=((y+19) as usize*h).div_ceil(1000);
        let b=h*89/100;
        if l+24>=w || t+32>=b || (b-t)*(w-l)>5_600_000{return}
        let mut panel=Vec::with_capacity((b-t)*(w-l)*3);
        let light=|p:&[u8]| ((p[0] as u32*3+p[1] as u32*6+p[2] as u32)/10) as u8;
        let dark=rgb.chunks_exact(3).step_by(47).filter(|p|light(p)<120).count()>w*h/94;
        for row in rgb.chunks_exact(3*w).take(b).skip(t){
            for p in row[l*3..].chunks_exact(3){
                let v=light(p);
                let v=if dark{255-v}else{v};
                let normalized=((v as i32-128)*3/2+128).clamp(0,255) as u8;
                panel.extend_from_slice(&[normalized;3]);
            }
        }
        let Ok(bytes)=encode_png_rgb((w-l) as u32,(b-t) as u32,&panel) else{return};
        let Some(page)=Self::image(&bytes) else{return};
        let lines=page.lines.into_iter().map(|v|v.2).collect::<Vec<_>>();
        if !lines.is_empty(){self.alternate=Some(lines)}
    }

    pub fn body(&self, label: &str, col: u32) -> Option<Vec<String>> {
        let (x,y)=self.heading(label,col)?;
        let cut = x.min(col + 180).max(col + 55);
        Some(
            self.lines
                .iter()
                .filter(|(l, t, _)| *l >= cut && *t > y + 18 && *t < 890)
                .map(|v| v.2.clone())
                .collect(),
        )
    }
}
// Relative to a compact badge, keep only a fingerprint of the high-contrast
// label area. Ignore background shading. Never persist these references.
fn patches(points: &[(u32, u32)], w: u32, h: u32, data: &[u8]) -> Vec<(u32, u32, u64)> {
    let mut clusters: Vec<(u32, u32, u32, u32, usize)> = vec![];
    for &(x, y) in points {
        if x >= 450 {
            continue;
        }
        if let Some(b) = clusters
            .iter_mut()
            .rev()
            .find(|b| y <= b.3 + 5 && x + 4 >= b.0 && x <= b.2 + 4)
        {
            b.0 = b.0.min(x);
            b.2 = b.2.max(x);
            b.3 = b.3.max(y);
            b.4 += 1;
        } else if clusters.len() < 256 {
            clusters.push((x, y, x, y, 1))
        }
    }
    let mut out = Vec::new();
    for (x, y, r, b, n) in clusters {
        if n < 9 || !(4..=42).contains(&(r - x)) || !(6..=44).contains(&(b - y)) {
            continue;
        }
        let (l, t) = ((r + 4) * w / 1000, y * h / 1000);
        let (rw, rh) = ((w / 15).max(32), (h / 54).max(12));
        if l + rw >= w || t + rh >= h {
            continue;
        }
        let mut ink = Vec::new();
        for j in t..t + rh {
            for i in l..l + rw {
                let k = ((j * w + i) * 3) as usize;
                ink.push((data[k] as u16 + data[k + 1] as u16 + data[k + 2] as u16) / 48);
            }
        }
        let base = ink[0];
        if ink.iter().filter(|p| p.abs_diff(base) > 4).count() < 20 {
            continue;
        }
        out.push((r + 10, (y + b) / 2, crate::hitl::hash(&ink)));
    }
    out
}
#[derive(Default)]
pub(super) struct Coverage {
    pub opened: bool,
    pub matched: bool,
    pub anchors: Vec<String>,
    pub(super) wrapped_rows: Vec<[String;2]>,
    pub pages: Pages,
}

// Scoped to one opened, title-verified thread. Keep at most 24 views in
// memory. A repeated view is not a new page. A later bridge can close a gap.
#[derive(Default,Clone)]
pub(super) struct Pages {
    index:Option<Vec<String>>,
    views: Vec<Vec<String>>,
    last: Option<usize>,
    repeated: bool,
    limit: bool,
    pub direction: i64,
}
impl Pages {
    pub fn empty(&self)->bool {self.views.is_empty()}
    pub fn observe(&mut self, lines: Vec<String>) {
        if lines.is_empty() {return}
        if let Some(i)=self.views.iter().position(|v|v==&lines) {
            self.repeated=self.last==Some(i);
            self.last=Some(i);
            return
        }
        if self.views.len()>=24 || lines.len()>256 || lines.iter().map(String::len).sum::<usize>()>65536 {
            self.limit=true;
            return
        }
        self.repeated=false;
        self.last=Some(self.views.len());
        self.index=None;
        self.views.push(lines);
    }
    pub fn overlap(a:&[String],b:&[String])->bool {
        // Require an ordered edge, not a stationary header or a template in
        // the middle. Two short, independently unique rows can form a bridge.
        fn edge(a:&[String],b:&[String])->bool {
            (1..=a.len().min(b.len())).rev().any(|n|{
                let tail=&a[a.len()-n..];
                if tail!=&b[..n]{return false}
                let mut short=0;
                for s in tail {
                    let len=s.chars().count();
                    if len<2 || !s.chars().any(char::is_alphabetic)
                        || a.iter().filter(|t|*t==s).count()!=1 || b.iter().filter(|t|*t==s).count()!=1 {continue}
                    if len>=6{return true}
                    short+=1;
                }
                short>=2
            })
        }
        edge(a,b)||edge(b,a)
    }
    fn continuous(&self)->bool {
        if self.limit {return false}
        let mut connected=vec![false;self.views.len()];
        let mut todo=vec![];
        if !connected.is_empty(){connected[0]=true;todo.push(0);}
        while let Some(i)=todo.pop(){
            for (j,v) in self.views.iter().enumerate(){
                if !connected[j] && Self::overlap(&self.views[i],v) {
                    connected[j]=true;
                    todo.push(j);
                }
            }
        }
        connected.into_iter().all(|v|v)
    }
    pub fn permits(&self,dy:i64)->bool {
        !self.limit && !(self.repeated && self.direction==dy.signum())
    }
    pub fn progress(&self)->Value {
        json!({"pages":self.views.len(),"unchanged":self.repeated,"continuous":self.continuous(),
            "page_limit":self.limit,"last_direction":self.direction})
    }
    pub fn prepare(&self)->Option<std::thread::JoinHandle<(usize,Vec<String>,u128)>> {
        if self.index.is_some() || self.views.len()<2 {return None}
        let copy=self.clone();
        std::thread::Builder::new().name("reading-index".into()).spawn(move||{
            let start=std::time::Instant::now();
            let lines=copy.combined();
            (copy.views.len(),lines,start.elapsed().as_micros())
        }).ok()
    }
    pub fn ready(&mut self,n:usize,lines:Vec<String>){
        if self.views.len()==n {self.index=Some(lines);}
    }
    fn combined(&self)->Vec<String> {
        // Preserve ambiguity within a view. Count the same overlapping line
        // only once across views; never turn two quotes on one line into two rows.
        let mut lines=std::collections::BTreeMap::new();
        for view in &self.views {
            let mut seen=std::collections::HashSet::new();
            for s in view {
                let duplicate=!seen.insert(s);
                *lines.entry(s).or_insert(false)|=duplicate;
            }
        }
        lines.into_iter().flat_map(|(s,twice)|std::iter::repeat_n(s.clone(),1+twice as usize)).collect()
    }
}
impl Coverage {
    // A second pass may recover a missed exact quote, never excuse a
    // duplicated quote. Two renditions of the same row are not two anchors.
    pub fn short_lines(&mut self, first:&[String], second:&[String], quotes:&[Value], expected:u32) {
        if !self.opened || !self.matched {return}
        for value in quotes.iter().take(64) {
            let Some(q)=value.as_str() else{continue};
            let k=key(q);
            if self.anchors.len()>=expected as usize || !(2..=3).contains(&k.chars().count())
                || !k.chars().all(char::is_alphabetic)
                || self.anchors.iter().any(|a|a.contains(&k) || k.contains(a)) {continue}
            let unique=|lines:&[String]|lines.iter().any(|l|*l==k)
                && lines.iter().filter(|l|l.contains(&k)).take(2).count()==1;
            if !self.occupied(&k) && unique(first) && unique(second) &&
                self.pages.views.iter().flatten().filter(|l|l.contains(&k)).take(2).count()==1 {
                self.anchors.push(k);
            }
        }
    }
    pub fn corroborate(&mut self, other:&Self, quotes:&[Value], expected:u32) {
        let acceptable:Vec<_>=quotes.iter().take(64).filter(|q|{
            let k=key(q.as_str().unwrap_or_default());
            other.pages.views.iter().all(|v|v.iter().filter(|s|s.contains(&k)).take(2).count()<2)
        }).cloned().collect();
        self.anchors.retain(|k|other.pages.views.iter().all(|v|v.iter().filter(|s|s.contains(k)).take(2).count()<2));
        self.record_pages(&acceptable,expected);
    }
    fn occupied(&self,line:&str)->bool{
        self.wrapped_rows.iter().flatten().any(|row|row==line)
    }
    pub fn record_pages(&mut self, quotes:&[Value], expected:u32) {
        let combined=self.pages.index.take().unwrap_or_else(||self.pages.combined());
        // Recognition at a page edge can change the rest of the line.
        // Keep an already witnessed quote once across overlapping views,
        // but invalidate it when two rows of one view contain the quote.
        self.anchors.retain(|q|self.pages.views.iter().all(|v|
            v.iter().filter(|s|s.contains(q)).take(2).count()<2));
        self.record(&combined,quotes,expected);
        // A quote broken across two OCR lines must be unique and cross a
        // real boundary in one view. Never invent adjacency across pages.
        for value in quotes.iter().take(64) {
            if self.anchors.len()>=expected as usize || !self.opened || !self.matched {break}
            let k=key(value.as_str().unwrap_or_default());
            if !(6..=40).contains(&k.chars().count()) || !k.chars().any(char::is_alphabetic)
                || self.anchors.iter().any(|s|k.contains(s)||s.contains(&k))
                || combined.iter().any(|s|s.contains(&k)) {continue}
            let mut pairs=self.pages.views.iter().flat_map(|v|v.windows(2)).filter(|pair|{
                let s=pair.concat();
                s.find(&k).is_some_and(|j|j<pair[0].len() && j+k.len()>pair[0].len())
            });
            if let Some(pair)=pairs.next(){
                if pairs.next().is_none() && pair.iter().all(|part|
                    part.chars().count()>=2 && !self.occupied(part) && !self.anchors.iter().any(|old|part.contains(old)||old.contains(part))) {
                    self.wrapped_rows.push([pair[0].clone(),pair[1].clone()]);
                    self.anchors.push(k)
                }
            }
        }
        self.pages.index=Some(combined);
    }
    pub fn record(&mut self, lines: &[String], quotes: &[Value], expected: u32) {
        if !self.opened || !self.matched {
            return;
        }
        for q in quotes.iter().take(64) {
            let s = key(q.as_str().unwrap_or(""));
            if self.anchors.len() >= expected as usize
                || !(4..=40).contains(&s.chars().count())
                || self
                    .anchors
                    .iter()
                    .any(|old| old.contains(&s) || s.contains(old))
            {
                continue;
            }
            let mut rows = lines.iter().filter(|line| line.contains(&s));
            if let Some(line) = rows.next() {
                if rows.next().is_none() && !self.occupied(line) && !self.anchors.iter().any(|a| line.contains(a)) {
                    self.anchors.push(s)
                }
            }
        }
    }
    pub fn done(&self, n: u32) -> bool {
        self.opened && self.matched && self.pages.continuous() && n > 0 && self.anchors.len() == n as usize
    }
}

#[path="checks.rs"]
mod checks;
pub(super) use checks::{initial_plan,tool,Checklist,PLAN};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn latin_variant_needs_exact_secondary_read() {
        assert!(latin_variant("aipha","alpha"));
        assert!(!latin_variant("alphab","alpha"));
        assert!(!latin_variant("alpha","alphe"));
        let p=Layout::structured(r#"<title xy="415,70">AIpha</title>"#);
        assert!(p.heading("Alpha",110).is_none());
    }
    #[test]
    fn reading_pages_require_overlap_and_distinct_evidence() {
        let mut c=Coverage{opened:true,matched:true,..Default::default()};
        let first=vec!["alphaevent".into(),"betatask".into()];
        c.pages.observe(first.clone());
        c.pages.direction=-1;
        c.pages.observe(first);
        assert!(!c.pages.permits(-240) && c.pages.permits(240));
        c.pages.observe(vec!["gammaevent".into(),"deltaevent".into()]);
        c.record_pages(&[json!("alpha"),json!("beta"),json!("task"),json!("gamma")],3);
        assert_eq!(c.anchors.len(),3);
        assert!(!c.done(3));
        c.pages.observe(vec!["betatask".into(),"gammaevent".into()]);
        assert!(c.done(3));
        c.pages.observe(vec!["betatask".into(),"alphaevent".into(),"alphaevent".into()]);
        c.record_pages(&[],3);
        assert!(!c.done(3));
        c.matched=false;
        c.record_pages(&[json!("delta")],3);
        assert_eq!(c.anchors.len(),2);
    }
    #[test]
    fn one_fragment_survives_edge_clipping_but_never_counts_twice() {
        let mut c=Coverage{opened:true,matched:true,..Default::default()};
        c.pages.observe(vec!["projectreviewtoday".into(),"sharedtext".into()]);
        c.record_pages(&[json!("review")],2);
        c.pages.observe(vec!["projectreview".into(),"sharedtext".into()]);
        c.record_pages(&[json!("project"),json!("review")],2);
        assert_eq!(c.anchors,vec!["review"]);
        c.pages.observe(vec!["otherreview".into(),"projectreview".into()]);
        c.record_pages(&[],2);
        assert!(c.anchors.is_empty());
    }
    #[test]
    fn local_label_must_be_exact_even_when_original_read_drops_glyphs() {
        let mut p=Layout::default();
        p.lines.push((360,50,"axxdefghijklmnop".into()));
        p.merge_heading("abcdefghijklmn…",130,vec![(360,50,"axxdefghijklmn".into())]);
        assert!(p.body("abcdefghijklmn…",130).is_none());
        p.merge_heading("abcdefghijklmn…",130,vec![(360,50,"abcdefghijklmnop".into())]);
        assert!(p.body("abcdefghijklmn…",130).is_some());
        assert!(!heading_support("unrelated","abcdefghijklmn"));
    }
    #[test]
    fn truncated_recovery_requires_unique_long_prefix() {
        let mut p=Layout::default();
        p.merge_heading("longtitle…",120,vec![(400,48,"longtitlepart1".into()),(400,75,"longtitlepart2".into())]);
        assert!(p.lines.is_empty());
        p.merge_heading("longtitle…",120,vec![(400,48,"longtitlepart1".into())]);
        assert!(p.body("longtitle…",120).is_some());
        assert!(p.body("othername…",120).is_none());
    }
    #[test]
    fn missing_duplicate_and_wrong_title() {
        let mut c = Coverage {
            opened: true,
            ..Default::default()
        };
        let lines = vec!["budgetmeeting".into(), "sitevisit".into()];
        c.record(&lines, &[json!("meeting")], 2);
        assert!(c.anchors.is_empty());
        c.matched = true;
        c.record(
            &lines,
            &[json!("meeting"), json!("budget"), json!("invented")],
            2,
        );
        assert!(!c.done(2));
        c.record(&lines, &[json!("visit")], 2);
        assert!(c.done(2));
    }
    #[test]
    fn local_scales_must_agree_on_the_entire_label(){
        let name="projectwest";
        assert_eq!(confirmed_label(name,|_|Some(name.into())).as_deref(),Some(name));
        for fail in [2,3] {
            assert!(confirmed_label(name,|n|Some(if n==fail{"projectwost"}else{name}.into())).is_none());
            assert!(confirmed_label(name,|n|(n!=fail).then(|| name.into())).is_none());
        }
        assert!(confirmed_label(name,|_|Some("projectwestteam".into())).is_none());
    }
    #[test]
    fn exact_title_and_unbadged_longer_sibling() {
        let mut page=Layout{lines:vec![(150,240,"projectwest".into()),(150,750,"projectwestdesign".into())],
            badges:vec![(138,237);8],..Default::default()};
        assert_eq!(page.bind_label("Project West",220,None),Some((156,240)));
        assert!(page.bind_label("Project West…",220,None).is_none());
        page.badges.push((138,750));
        assert!(page.bind_label("Project West",220,None).is_none());
        page.badges.pop();
        page.lines[1].2="projectwest".into();
        assert!(page.bind_label("Project West",220,None).is_none());
        page.lines.remove(0);
        page.lines.push((150,320,"projectwestteam".into()));
        page.badges.clear();
        assert!(page.bind_label("Project West",220,None).is_none());
    }
    #[test]
    fn locate_moved_only_with_unique_badge() {
        let mut l = Layout {
            lines: vec![(133, 380, "team".into()), (400, 36, "other".into())],
            badges: vec![],
            marks: vec![],..Default::default()
        };
        assert_eq!(l.locate("team", 130), None);
        l.badges = vec![(108, 375); 6];
        assert_eq!(l.locate("team", 130), Some((139, 380)));
        assert!(l.body("team", 130).is_none());
        #[cfg(windows)]
        {
            assert!(l.same_row(&l,"team",139,380));
            assert!(!l.same_row(&l,"team",139,320));
            let mut shifted=Layout{lines:l.lines.clone(),badges:vec![(111,375);6],marks:vec![],..Default::default()};
            assert!(!l.same_row(&shifted,"team",139,380));
            shifted.badges=l.badges.clone();
            shifted.lines[0].2="other".into();
            assert!(!l.same_row(&shifted,"team",139,380));
        }
        l.lines.push((134, 230, "team".into()));
        assert_eq!(l.locate("team", 130), None);
    }
    #[test]
    fn pinned_badge_requires_unique_live_identity(){
        let old=Layout{marks:vec![(150,250,11)],badges:(120..136).map(|x|(x,250)).collect(),..Default::default()};
        let mut now=Layout{marks:vec![(150,250,42)],badges:old.badges.clone(),..Default::default()};
        assert!(old.pinned_badge(&now,(150,250),11));
        now.marks.push((150,350,42));
        assert!(!old.pinned_badge(&now,(150,250),11));
        now.marks.pop();
        now.badges.pop();
        assert!(!old.pinned_badge(&now,(150,250),11));
    }
    #[test]
    fn heading_recovery_needs_unique_exact_title_in_the_same_header() {
        let heading=(360,65,"alpha".to_string());
        for bad in [vec![heading.clone(),heading.clone()],vec![(360,210,"alpha".into())],vec![(360,65,"alphab".into())]]{
            let mut page=Layout::default();
            page.merge_heading("Alpha",150,bad);
            assert!(page.body("Alpha",150).is_none());
        }
        let mut page=Layout::structured("<row xy=\"410,300\">Deadline</row>");
        page.merge_heading("Alpha",150,vec![heading.clone()]);
        assert_eq!(page.body("Alpha",150).unwrap(),vec!["deadline"]);
        let mut changed=Layout::structured("<title xy=\"360,65\">Other</title>");
        changed.merge_heading("Alpha",150,vec![heading]);
        assert!(changed.body("Alpha",150).is_none());
    }
    #[test]
    fn unrelated_numbers_never_authorize_rows() {
        let html = "<item xy=\"130,210\">Inbox</item>\n<text xy=\"100,210\">4</text>";
        assert!(Layout::structured(html).locate("Inbox", 130).is_none());
        assert!(Layout::structured(&html.replace(">4<", ">Unread 4<"))
            .locate("Inbox", 130)
            .is_some());
    }
    #[test]
    #[cfg(windows)]
    fn long_title_needs_unchanged_span_and_unique_badge(){
        let a=Layout{lines:vec![(145,128,"longtitle".into())],marks:vec![(128,120,42)],badges:vec![(116,118);10],..Default::default()};
        let mut b=Layout{lines:a.lines.clone(),badges:a.badges.clone(),..Default::default()};
        let good=|p:&Layout|a.same_pinned_span(p,"longtitle…",(128,120),42);
        assert!(good(&b));
        assert!(!a.same_pinned_span(&b,"longtitle…",(128,120),43));
        b.lines[0].2="longtitledifferent".into();
        assert!(!good(&b));
        b.lines=a.lines.clone();
        b.lines.push((145,300,"longtitle2".into()));
        assert!(!good(&b));
        b.lines.pop();
        b.badges.clear();
        assert!(!good(&b));
    }
    #[test]
    fn pinned_marks_follow_only_unique_rows() {
        let mut page = Layout {
            marks: vec![(128, 120, 42)],
            ..Default::default()
        };
        let m = page.pin(130, 122).unwrap();
        page.marks[0].1 = 310;
        assert_eq!(page.follow(m, 130), Some((128, 310)));
        page.marks.push((130, 480, 42));
        assert!(page.follow(m, 130).is_none());
        assert!(page.pin(130, 480).is_none());
    }
    #[test]
    fn previews_ambiguous_quotes_and_images_do_not_prove_body_count() {
        let mut c=Coverage::default();
        let content=vec!["alpha_notice".to_string(),"alpha_notice".into(),"beta_notice".into()];
        let lines:Vec<_>=content.iter().map(|s|key(s)).collect();
        let quotes=[json!("alpha_notice"),json!("beta_notice"),json!("🙂")];
        c.record(&lines,&quotes,3);
        assert!(c.anchors.is_empty());
        c.opened=true;
        c.record(&lines,&quotes,3);
        assert!(c.anchors.is_empty());
        c.matched=true;
        c.record(&lines,&quotes,3);
        assert_eq!(c.anchors.len(),1);
        assert!(!c.done(3));
    }
    #[test]
    fn checks_require_real_receipts() {
        let mut c = Checklist::default();
        let tools = agent_tools();
        assert!(c.plan(
            &json!({"checks":["desktop_click","desktop_capture_window"]}),
            &tools
        ));
        c.record(
            "desktop_click",
            &json!({"ok":true,"execution_status":"dispatched"}),
        );
        assert_eq!(c.done, 0);
        c.record(
            "desktop_click",
            &json!({"ok":true,"execution_status":"confirmed"}),
        );
        assert!(c.pending().is_some());
        c.record("desktop_capture_window", &json!({"ok":true,"observation_id":"o1","subject_ref":"s1"}));
        assert!(c.pending().is_none());
    }
}

#[test]
fn short_reply_needs_two_exact_unique_lines() {
    let first=vec!["收到".to_owned(),"已安排".to_owned(),"123".to_owned(),"请确认事项".to_owned()];
    let mut c=Coverage{opened:true,matched:true,..Default::default()};
    c.pages.observe(first.clone());
    let quotes=vec![json!("收到"),json!("123"),json!("已安排"),json!("确认")];
    c.short_lines(&first,&["收到".into(),"收到".into(),"已安排好".into()],&quotes,4);
    assert!(c.anchors.is_empty());
    c.short_lines(&first,&first,&quotes,4);
    c.short_lines(&first,&first,&quotes,4);
    assert_eq!(c.anchors,["收到","已安排"]);
}

#[test]
fn repeated_subtitle_requires_independent_primary() {
    let mut p=Layout::structured("<title xy=\"360,64\">AlphaAlphaBot</title>");
    assert!(p.heading("Alpha",154).is_none());
    p.isolated_heading("Alpha",154,(360,64,"alpha".into()));
    assert!(p.heading("Alpha",154).is_some());
    let mut p=Layout::structured("<title xy=\"360,64\">AlphaOther</title>");
    p.isolated_heading("Alpha",154,(360,64,"alpha".into()));
    assert!(p.heading("Alpha",154).is_none());
}
