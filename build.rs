//! Embeds the icon in both programs, and app.manifest in taskmon-gui.exe, without crates, rc.exe or mt.exe.
//! It writes minimal .res files, which the MSVC linker accepts directly.
use std::{env, fs, path::PathBuf};

const ICON: &str = "assets/taskmon.ico";

fn main() {
    println!("cargo:rerun-if-env-changed=TASKMON_DISK_SHA256");
    println!("cargo:rerun-if-env-changed=TASKMON_NETWORK_SHA256");
    for file in ["app.manifest", "build.rs", ICON] { println!("cargo:rerun-if-changed={file}"); }
    if env::var("CARGO_CFG_WINDOWS").is_err() { return; }
    let mut res = Vec::new();
    entry(&mut res, 0, 0, 0, &[]); // mandatory empty first entry
    icon(&mut res, &fs::read(ICON).expect("the icon is missing"));
    link("taskmon", &res);
    let manifest = fs::read("app.manifest").expect("app.manifest is missing");
    entry(&mut res, 24, 1, 0x1030, &manifest); // RT_MANIFEST, id 1
    link("taskmon-gui", &res);
}

fn link(program: &str, res: &[u8]) {
    let path = PathBuf::from(env::var("OUT_DIR").unwrap()).join(format!("{program}.res"));
    fs::write(&path, res).expect("could not write the resource");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin={program}={}", path.display());
    }
}

/// An .ico file is a table and its images. As resources, each image is an RT_ICON and the
/// table an RT_GROUP_ICON, whose rows end in the image id instead of its position in the file.
fn icon(out: &mut Vec<u8>, ico: &[u8]) {
    let count = usize::from(ico[4]);
    let mut group = ico[..6].to_vec();
    for (i, row) in ico[6..6 + count * 16].chunks(16).enumerate() {
        let number = |at: usize| u32::from_le_bytes(row[at..at + 4].try_into().unwrap()) as usize;
        let (size, start, id) = (number(8), number(12), i as u16 + 1);
        entry(out, 3, id, 0x1010, &ico[start..start + size]);
        group.extend(&row[..12]);
        group.extend(id.to_le_bytes());
    }
    entry(out, 14, 1, 0x1030, &group);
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
