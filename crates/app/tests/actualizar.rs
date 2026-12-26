use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use trazo_app::update::{PUBLIC_KEY, Release, hex, unhex};

const EXE: &[u8] = b"instalador de mentira";

fn firmada(version: &str) -> (Release, String) {
    let k = SigningKey::from_bytes(&[7; 32]);
    let mut r = Release {
        version: version.into(),
        size: EXE.len() as u64,
        sha256: hex(&Sha256::digest(EXE)),
        signature: String::new(),
    };
    r.signature = hex(&k.sign(r.message().as_bytes()).to_bytes());
    (r, hex(k.verifying_key().as_bytes()))
}

#[test]
fn acepta_solo_lo_firmado_con_su_clave() {
    let (r, clave) = firmada("1.2.3");
    assert!(r.check(&clave).is_ok());
    assert!(r.check(PUBLIC_KEY).is_err(), "otra clave no sirve con la app real");
    assert!(unhex::<32>(PUBLIC_KEY).is_some());
}

#[test]
fn cambiar_cualquier_dato_invalida_la_firma() {
    let (r, clave) = firmada("1.2.3");
    let cambios: [fn(&mut Release); 4] = [
        |r| r.version = "9.9.9".into(),
        |r| r.size += 1,
        |r| r.sha256 = hex(&Sha256::digest(b"otro")),
        |r| r.signature = "00".repeat(64),
    ];
    for f in cambios {
        let mut m = r.clone();
        f(&mut m);
        assert!(m.check(&clave).is_err());
    }
}

#[test]
fn la_descarga_debe_ser_identica() {
    let (r, _) = firmada("1.2.3");
    assert!(r.matches(EXE));
    assert!(!r.matches(b"instalador de mentirA"));
    assert!(!r.matches(&EXE[1..]));
}

#[test]
fn compara_versiones_como_numeros() {
    let es_nueva = |v: &str, actual: &str| firmada(v).0.newer_than(actual);
    assert!(es_nueva("0.1.10", "0.1.9"));
    assert!(es_nueva("1.0.0", "0.9.9"));
    assert!(!es_nueva("0.1.4", "0.1.4"));
    assert!(!es_nueva("0.1.3", "0.1.4"));
}

#[test]
fn una_version_rara_no_llega_a_formar_rutas() {
    for v in ["", "1.2", "1.2.3.4", "../1.2.3", "1.2.3/..", "+1.2.3", "1.2.x", "1..3", "99999999999.0.0"] {
        let (r, clave) = firmada(v);
        assert!(r.check(&clave).is_err(), "{v}");
        assert!(!r.newer_than("0.0.1"), "{v}");
    }
}
