//! Embeds the procedural fan icon in `SETTControl.exe` so Explorer, the taskbar and
//! shortcuts show it. No resource compiler is needed: MSVC's linker takes the `.res` written
//! here, GNU ld gets the same resources as a COFF object with a `.rsrc` section.

#[allow(dead_code)]
#[path = "src/icon.rs"]
mod icon;

use std::{env, fs, path::PathBuf};

const SIZES: [u32; 6] = [16, 24, 32, 48, 64, 128];

/// One RT_ICON image: BITMAPINFOHEADER (double height), bottom-up BGRA, empty AND mask.
fn dib(size: u32) -> Vec<u8> {
    let rgba = icon::fan_icon_rgba(size);
    let mask_row = size.div_ceil(32) * 4;
    let mut out = Vec::new();
    for v in [40u32, size, size * 2] {
        out.extend(v.to_le_bytes());
    }
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend([0u8; 24]);
    for row in (0..size as usize).rev() {
        let line = &rgba[row * size as usize * 4..(row + 1) * size as usize * 4];
        for px in line.as_chunks::<4>().0 {
            out.extend([px[2], px[1], px[0], px[3]]);
        }
    }
    out.extend(vec![0u8; (mask_row * size) as usize]);
    out
}

/// A `.res` entry: 32-byte header with numeric type and name, data padded to 4 bytes.
fn entry(out: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    out.extend([0xFF, 0xFF]);
    out.extend(kind.to_le_bytes());
    out.extend([0xFF, 0xFF]);
    out.extend(name.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    // MOVEABLE | PURE | DISCARDABLE, LANG_NEUTRAL
    out.extend(0x1030u16.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out.extend([0u8; 8]);
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

/// Resource types with their `(name id, data)` entries, ids ascending.
type Resources = Vec<(u16, Vec<(u16, Vec<u8>)>)>;

fn resources() -> Resources {
    let mut icons = Vec::new();
    let mut group = vec![0u8, 0, 1, 0];
    group.extend((SIZES.len() as u16).to_le_bytes());
    for (i, &size) in SIZES.iter().enumerate() {
        let image = dib(size);
        let id = i as u16 + 1;
        group.extend([size as u8, size as u8, 0, 0]);
        group.extend(1u16.to_le_bytes());
        group.extend(32u16.to_le_bytes());
        group.extend((image.len() as u32).to_le_bytes());
        group.extend(id.to_le_bytes());
        icons.push((id, image));
    }
    // RT_ICON = 3, RT_GROUP_ICON = 14
    vec![(3, icons), (14, vec![(1, group)])]
}

fn res_file(r: &Resources) -> Vec<u8> {
    let mut out = Vec::new();
    entry(&mut out, 0, 0, &[]);
    for (kind, items) in r {
        for (name, data) in items {
            entry(&mut out, *kind, *name, data);
        }
    }
    out
}

fn put(out: &mut [u8], at: usize, v: u32) {
    out[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// Resource directory (type → name → language → data entry) in one `.rsrc` section of an
/// AMD64 COFF object; data entry offsets get ADDR32NB relocations against the section.
fn coff(r: &Resources) -> Vec<u8> {
    let dir = |n: usize| 16 + 8 * n;
    let names: usize = r.iter().map(|(_, items)| items.len()).sum();
    let mut off = dir(r.len()) + r.iter().map(|(_, i)| dir(i.len())).sum::<usize>();
    let lang_dirs = off;
    off += names * dir(1);
    let data_entries = off;
    off += names * 16;
    let mut sec = vec![0u8; off];
    let mut relocs = Vec::new();
    let mut type_dir = dir(r.len());
    let mut n = 0;
    sec[14..16].copy_from_slice(&(r.len() as u16).to_le_bytes());
    for (t, (kind, items)) in r.iter().enumerate() {
        put(&mut sec, 16 + 8 * t, u32::from(*kind));
        put(&mut sec, 20 + 8 * t, 0x8000_0000 | type_dir as u32);
        sec[type_dir + 14..type_dir + 16].copy_from_slice(&(items.len() as u16).to_le_bytes());
        for (j, (name, data)) in items.iter().enumerate() {
            let (lang, entry_at) = (lang_dirs + n * dir(1), data_entries + n * 16);
            put(&mut sec, type_dir + 16 + 8 * j, u32::from(*name));
            put(&mut sec, type_dir + 20 + 8 * j, 0x8000_0000 | lang as u32);
            sec[lang + 14] = 1;
            put(&mut sec, lang + 20, entry_at as u32);
            let data_at = sec.len().next_multiple_of(8);
            sec.resize(data_at, 0);
            put(&mut sec, entry_at, data_at as u32);
            put(&mut sec, entry_at + 4, data.len() as u32);
            relocs.push(entry_at as u32);
            sec.extend(data);
            n += 1;
        }
        type_dir += dir(items.len());
    }
    sec.resize(sec.len().next_multiple_of(4), 0);

    let (raw_at, reloc_at) = (20 + 40, 60 + sec.len());
    let symbols_at = reloc_at + relocs.len() * 10;
    let mut out = Vec::new();
    out.extend(0x8664u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend((symbols_at as u32).to_le_bytes());
    out.extend(2u32.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out.extend(*b".rsrc\0\0\0");
    out.extend([0u8; 8]);
    out.extend((sec.len() as u32).to_le_bytes());
    out.extend((raw_at as u32).to_le_bytes());
    out.extend((reloc_at as u32).to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend((relocs.len() as u16).to_le_bytes());
    out.extend(0u16.to_le_bytes());
    // INITIALIZED_DATA | ALIGN_4BYTES | MEM_READ
    out.extend(0x4030_0040u32.to_le_bytes());
    out.extend(&sec);
    for at in &relocs {
        out.extend(at.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        // IMAGE_REL_AMD64_ADDR32NB
        out.extend(3u16.to_le_bytes());
    }
    out.extend(*b".rsrc\0\0\0");
    out.extend(0u32.to_le_bytes());
    out.extend(1i16.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    // IMAGE_SYM_CLASS_STATIC with one section-definition aux record
    out.extend([3u8, 1]);
    out.extend((sec.len() as u32).to_le_bytes());
    out.extend((relocs.len() as u16).to_le_bytes());
    out.extend([0u8; 12]);
    out.extend(4u32.to_le_bytes());
    out
}

fn main() {
    println!("cargo:rerun-if-changed=src/icon.rs");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let r = resources();
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let path = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let p = out.join("icon.res");
        fs::write(&p, res_file(&r)).expect("write icon.res");
        p
    } else {
        let p = out.join("icon.o");
        fs::write(&p, coff(&r)).expect("write icon.o");
        p
    };
    println!("cargo:rustc-link-arg-bins={}", path.display());
}
