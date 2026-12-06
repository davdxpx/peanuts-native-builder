// Developed by @davdxpx
//! Detached signatures (docs/specs/signing.md): ECDSA P-256 over the SHA-256 of a file's exact bytes, DER-encoded, as
//! `openssl dgst -sha256 -sign` writes them. The builder's own update data (`release.json`, `packers.json`) is signed with
//! its update keys; Peanuts Native's build kits with upstream's key (`crates/kits`). Both are checked here.

use p256::ecdsa::{Signature, signature::Verifier};
use p256::pkcs8::DecodePublicKey;

pub use p256::ecdsa::VerifyingKey as Key;

/// The builder's update keys (`keys/update-<n>.pub`): the current one and the next. A file is taken when one of them signed it.
pub const UPDATE_KEYS: [&str; 2] = [
    include_str!("../../../keys/update-1.pub"),
    include_str!("../../../keys/update-2.pub"),
];

/// A signature file is a few dozen bytes; a larger answer is not one.
pub const MAX_SIGNATURE: u64 = 1 << 10;

/// A P-256 public key in PEM (SubjectPublicKeyInfo, as `openssl ec -pubout` writes it).
pub fn key(pem: &str) -> Result<Key, String> {
    Key::from_public_key_pem(pem).map_err(|e| format!("not a P-256 public key: {e}"))
}

/// The update keys the builder carries.
pub fn update_keys() -> Vec<Key> {
    UPDATE_KEYS
        .iter()
        .map(|pem| key(pem).expect("keys/update-<n>.pub is a P-256 public key"))
        .collect()
}

/// Whether one of `keys` signed exactly these bytes.
pub fn check(keys: &[Key], text: &[u8], sig: &[u8]) -> bool {
    Signature::from_der(sig).is_ok_and(|s| keys.iter().any(|k| k.verify(text, &s).is_ok()))
}
