//! Pone el ícono y la descripción en el `.exe`. Se escribe el archivo de recursos a mano
//! para no depender de `rc.exe`; el enlazador de Windows lo acepta tal cual.
use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=assets/icono.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    let ico = fs::read("assets/icono.ico").expect("falta assets/icono.ico");
    let u16_at = |i: usize| u16::from_le_bytes([ico[i], ico[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([ico[i], ico[i + 1], ico[i + 2], ico[i + 3]]) as usize;
    let n = u16_at(4) as usize;

    let mut res = resource(0, 0, &[]);
    let mut group = ico[..6].to_vec();
    for i in 0..n {
        let e = 6 + 16 * i;
        let (len, at) = (u32_at(e + 8), u32_at(e + 12));
        res.extend(resource(3, i as u16 + 1, &ico[at..at + len]));
        group.extend(&ico[e..e + 12]);
        group.extend((i as u16 + 1).to_le_bytes());
    }
    res.extend(resource(14, 1, &group));
    let out = Path::new(&env::var("OUT_DIR").expect("OUT_DIR")).join("trazo.res");
    fs::write(&out, res).expect("no se pudo escribir el recurso");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// Entrada RES de 32 bits con tipo y nombre numéricos.
fn resource(kind: u16, name: u16, data: &[u8]) -> Vec<u8> {
    let mut v = vec![];
    v.extend((data.len() as u32).to_le_bytes());
    v.extend(32u32.to_le_bytes());
    for id in [kind, name] {
        v.extend(0xFFFFu16.to_le_bytes());
        v.extend(id.to_le_bytes());
    }
    v.extend(0u32.to_le_bytes());
    v.extend(if data.is_empty() { 0u16 } else { 0x1030 }.to_le_bytes());
    v.extend(0u16.to_le_bytes());
    v.extend([0; 8]);
    v.extend(data);
    v.resize(v.len().next_multiple_of(4), 0);
    v
}
