use argon2::password_hash::rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};

pub const PAT_PREFIX: &str = "oh_pat_";

#[derive(Debug, Clone)]
pub struct GeneratedPat {
    pub plaintext: String,
    pub token_prefix: String,
    pub token_hash: String,
}

pub fn generate_pat() -> GeneratedPat {
    let mut random_bytes = [0u8; 32];
    OsRng.fill_bytes(&mut random_bytes);
    let plaintext = format!("{PAT_PREFIX}{}", hex::encode(random_bytes));
    let token_prefix: String = plaintext.chars().take(15).collect();
    let token_hash = hash_pat(&plaintext);
    GeneratedPat {
        plaintext,
        token_prefix,
        token_hash,
    }
}

pub fn hash_pat(plaintext: &str) -> String {
    hex::encode(Sha256::digest(plaintext.as_bytes()))
}
