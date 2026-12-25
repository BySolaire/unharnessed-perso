//! The key that signs updates, and its signatures. Never run by the app.
//!   cargo run --example signer -- cle <fichier>            crée une clé
//!   cargo run --example signer -- signer <clé> <manifeste>  écrit <manifeste>.sig
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{fs, io::Write};
const PURPOSE: &[u8] = b"unharnessed-perso-update-v1\n";
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["cle", path] => {
            let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = options.open(path).expect("Une clé existe déjà ici");
            writeln!(file, "{}", B64.encode(key.as_ref())).unwrap();
            let pair = Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
            println!("{}", B64.encode(pair.public_key().as_ref()));
        }
        ["signer", key, path] => {
            let raw = B64.decode(fs::read_to_string(key).unwrap().trim()).unwrap();
            let pair = Ed25519KeyPair::from_pkcs8(&raw).unwrap();
            let body = fs::read(path).unwrap();
            let signature = pair.sign(&[PURPOSE, &body].concat());
            fs::write(format!("{path}.sig"), B64.encode(signature.as_ref())).unwrap();
            println!("{}", B64.encode(pair.public_key().as_ref()));
        }
        _ => panic!("signer cle <fichier> | signer <clé> <manifeste>"),
    }
}
