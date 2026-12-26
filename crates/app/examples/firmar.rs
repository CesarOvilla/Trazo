//! Firma un instalador (lo usa `herramientas/publicar.sh`).
//!
//!   firmar clave  <archivo de la clave>                       imprime la clave pública
//!   firmar <archivo de la clave> <versión> <exe> <version.json>
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use trazo_app::update::{PUBLIC_KEY, Release, hex, unhex};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let key = |path: &str| {
        let text = std::fs::read_to_string(path).expect("no se pudo leer la clave");
        SigningKey::from_bytes(&unhex(&text).expect("la clave debe tener 64 dígitos hexadecimales"))
    };
    match a.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["clave", path] => println!("{}", hex(key(path).verifying_key().as_bytes())),
        [path, version, exe, out] => {
            let data = std::fs::read(exe).expect("no se pudo leer el instalador");
            let mut r = Release {
                version: version.into(),
                size: data.len() as u64,
                sha256: hex(&Sha256::digest(&data)),
                signature: String::new(),
            };
            r.signature = hex(&key(path).sign(r.message().as_bytes()).to_bytes());
            // Con otra clave, ninguna copia instalada aceptaría la versión.
            r.check(PUBLIC_KEY).expect("la clave no es la que lleva la app");
            std::fs::write(out, serde_json::to_string_pretty(&r).unwrap()).expect("no se pudo escribir");
            println!("firmado: {} · {} bytes", r.version, r.size);
        }
        _ => {
            eprintln!("uso: firmar <clave> <versión> <exe> <version.json>");
            std::process::exit(2);
        }
    }
}
