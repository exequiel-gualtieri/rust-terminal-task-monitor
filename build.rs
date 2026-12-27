//! Embeds app.manifest in taskmon-gui.exe without crates, rc.exe or mt.exe.
//! It writes a minimal .res file, which the MSVC linker accepts directly.
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_WINDOWS").is_err() { return; }
    let manifest = fs::read("app.manifest").expect("app.manifest is missing");
    let mut res = Vec::new();
    entry(&mut res, 0, 0, 0, &[]); // mandatory empty first entry
    entry(&mut res, 24, 1, 0x1030, &manifest); // RT_MANIFEST, id 1
    let path = PathBuf::from(env::var("OUT_DIR").unwrap()).join("taskmon-gui.res");
    fs::write(&path, res).expect("could not write the resource");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=taskmon-gui={}", path.display());
    }
}

/// RESOURCEHEADER with numeric type and name, then the data padded to 4 bytes.
fn entry(out: &mut Vec<u8>, kind: u16, id: u16, flags: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for v in [0xffff, kind, 0xffff, id] { out.extend(v.to_le_bytes()); }
    out.extend(0u32.to_le_bytes()); // data version
    out.extend(flags.to_le_bytes());
    out.extend(0u16.to_le_bytes()); // neutral language
    out.extend([0u8; 8]); // version, characteristics
    out.extend(data);
    while out.len() % 4 != 0 { out.push(0); }
}
