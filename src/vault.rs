// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 DarkHub contributors
//! Backups with a password. The file is `MAGIC`, a 16-byte salt, a 12-byte nonce, then the backup
//! sealed with AES-256-GCM under a key Argon2id makes from the password (so a wrong password or a
//! changed file is refused, never half-restored).

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};

pub const MAGIC: &[u8; 16] = b"DARKHUB-BACKUP-1";

fn key(password: &str, salt: &[u8]) -> Result<[u8; 32], String> {
    let mut out = [0u8; 32];
    argon2::Argon2::default()
        .hash_password_into(password.as_bytes(), salt, &mut out)
        .map_err(|e| format!("Couldn't use that password: {e}"))?;
    Ok(out)
}

pub fn is_sealed(data: &[u8]) -> bool {
    data.starts_with(MAGIC)
}

pub fn seal(password: &str, plain: &[u8]) -> Result<Vec<u8>, String> {
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 12];
    getrandom::getrandom(&mut salt).map_err(|e| e.to_string())?;
    getrandom::getrandom(&mut nonce).map_err(|e| e.to_string())?;
    let k = key(password, &salt)?;
    let cipher = Aes256Gcm::new_from_slice(&k).map_err(|e| e.to_string())?;
    let sealed = cipher.encrypt(Nonce::from_slice(&nonce), plain).map_err(|_| "Couldn't encrypt the backup.".to_string())?;
    let mut out = Vec::with_capacity(MAGIC.len() + 28 + sealed.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Ok(out)
}

pub fn open(password: &str, data: &[u8]) -> Result<Vec<u8>, String> {
    if !is_sealed(data) || data.len() < MAGIC.len() + 28 + 16 {
        return Err("That isn't a DarkHub backup with a password.".into());
    }
    let rest = &data[MAGIC.len()..];
    let (salt, rest) = rest.split_at(16);
    let (nonce, sealed) = rest.split_at(12);
    let k = key(password, salt)?;
    let cipher = Aes256Gcm::new_from_slice(&k).map_err(|e| e.to_string())?;
    cipher.decrypt(Nonce::from_slice(nonce), sealed).map_err(|_| "Wrong password (or the file was changed).".to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn round_trip_and_wrong_password() {
        let sealed = super::seal("correct horse", b"chats and media").unwrap();
        assert!(super::is_sealed(&sealed));
        assert_eq!(super::open("correct horse", &sealed).unwrap(), b"chats and media");
        assert!(super::open("wrong", &sealed).is_err());
        let mut changed = sealed.clone();
        let last = changed.len() - 1;
        changed[last] ^= 1;
        assert!(super::open("correct horse", &changed).is_err());
    }
}
