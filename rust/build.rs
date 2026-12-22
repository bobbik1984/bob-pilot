//! Pack a standard ICO into MSVC .res records. No SDK path lookup or resource compiler.
use std::{env, fs, path::PathBuf};

fn record(out: &mut Vec<u8>, kind: u16, id: u16, bytes: &[u8]) {
    let flags = if kind == 0 { 0 } else { 0x1030 };
    for field in [
        bytes.len() as u32,
        32,
        (kind as u32) << 16 | 0xffff,
        (id as u32) << 16 | 0xffff,
        0,
        flags,
        0,
        0,
    ] {
        out.extend(field.to_le_bytes());
    }
    out.extend(bytes);
    out.resize(out.len().next_multiple_of(4), 0);
}

fn main() {
    println!("cargo:rerun-if-changed=assets/bob-pilot.ico");
    let ico = fs::read("assets/bob-pilot.ico").expect("application icon");
    assert_eq!(ico[..4], [0, 0, 1, 0]);
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    assert!(count > 0);
    let mut group = ico[..6].to_vec();
    let mut res = Vec::new();
    record(&mut res, 0, 0, &[]);
    for id in 1..=count {
        let pos = 6 + (id as usize - 1) * 16;
        let entry = &ico[pos..pos + 16];
        let len = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let start = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        if entry[0] == 0 && entry[1] == 0 {
            // Reuse the largest PNG in the existing icon, without another artwork source.
            fs::write(
                PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("pilot-mark.png"),
                &ico[start..start + len],
            )
            .unwrap();
        }
        record(&mut res, 3, id, &ico[start..start + len]); // RT_ICON
        group.extend(&entry[..12]);
        group.extend(id.to_le_bytes());
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    record(&mut res, 14, 1, &group); // RT_GROUP_ICON
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("bob-pilot.res");
    fs::write(&path, res).unwrap();
    println!("cargo:rustc-link-arg-bin=bob-pilot={}", path.display());
}
