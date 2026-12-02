use crate::{
    e,
    file::update_file,
    globals::{g_get_derivation, g_get_password, g_set_derivation, g_set_password},
    input::{ask_string, get_input},
    notes::get_notes,
    other::{exit, exit_error, show_message},
    p, s,
};

use argon2::{Algorithm, Argon2, Params, Version};

use chacha20poly1305::{
    aead::{Aead, Payload},
    KeyInit, XChaCha20Poly1305,
};

use rand::{rngs::SysRng, TryRng};
use zeroize::Zeroize;

const CURRENT_VERSION: u8 = 4;
const V4_SALT_LEN: usize = 16;
const V2_NONCE_LEN: usize = 12;
const V3_NONCE_LEN: usize = 24;
const AEAD_TAG_LEN: usize = 16;

#[derive(Debug, PartialEq, Eq)]
pub enum EncryptionError {
    InvalidFormat,
    UnsupportedVersion(u8),
    InvalidDerivation(u8),
    KeyDerivationFailed,
    CryptoFailed,
    InvalidUtf8,
    Cancelled,
}

impl EncryptionError {
    pub fn message(&self) -> String {
        match self {
            EncryptionError::InvalidFormat => s!("Invalid or corrupted file format."),
            EncryptionError::UnsupportedVersion(v) => {
                format!("Unsupported file format version: {}.", v)
            }
            EncryptionError::InvalidDerivation(d) => format!("Invalid key derivation mode: {}.", d),
            EncryptionError::KeyDerivationFailed => s!("Failed to derive encryption key."),
            EncryptionError::CryptoFailed => s!("Can't decrypt the file."),
            EncryptionError::InvalidUtf8 => s!("Decrypted file is not valid UTF-8."),
            EncryptionError::Cancelled => s!("Operation cancelled."),
        }
    }
}

// Overwrites sensitive key material in memory before it is dropped
fn zeroize_bytes(bytes: &mut [u8]) {
    bytes.zeroize();
}

// Lets the user change password or derivation
pub fn change_security() {
    p!("(1) Change Password");
    p!("(2) Change Key Derivation");
    let ans = ask_string("Choice", "", true);

    let save = match &ans[..] {
        "1" => change_password(),
        "2" => change_key_derivation(),
        _ => false,
    };

    if save {
        update_file(get_notes(false))
    }
}

// Change key derivation method
pub fn change_key_derivation() -> bool {
    let og_deriv = g_get_derivation();
    let og_pw = g_get_password();
    p!("This will change the file's key derivation method");

    if !get_key_derivation() {
        return false;
    }

    let new_deriv = g_get_derivation();

    if new_deriv == og_deriv {
        return false;
    }

    if new_deriv == 0 {
        // Clear cached password when switching to unencrypted mode
        g_set_password(s!());
        return true;
    }

    if og_deriv == 0 && get_password(true).is_empty() {
        // Restore original settings if user cancelled entering a new password
        g_set_derivation(og_deriv);
        g_set_password(og_pw);
        return false;
    }

    true
}

// Lets the user decide between fast or secure derivation
// Returns false if the user cancels (empty input / Esc)
pub fn get_key_derivation() -> bool {
    loop {
        p!("Key Derivation:");
        p!("1) Interactive (Faster)");
        p!("2) Sensitive (More Secure)");
        p!("0) Plain (No Encryption)");
        let derivation = ask_string("Choice", "", true);

        if derivation.is_empty() {
            return false;
        }

        if derivation == "1" || derivation == "2" || derivation == "0" {
            g_set_derivation(derivation.parse::<usize>().unwrap());
            return true;
        }
    }
}

// Changes the password; returns true if a new password was set
pub fn change_password() -> bool {
    if g_get_derivation() == 0 {
        show_message("< Plain Mode Has No Password | Change Key Derivation First >");
        return false;
    }

    p!("This will change the file's password.");
    !get_password(true).is_empty()
}

// Gets the file's password saved globally
// Or asks the user for the file's password
// Or changes the file's password
pub fn get_password(change: bool) -> String {
    if g_get_derivation() == 0 {
        return s!("none");
    }

    let mut pw = g_get_password();

    if pw.is_empty() || change {
        let mut password: String;

        if change {
            loop {
                password = get_input("New Password", "", true);

                if password.is_empty() {
                    return s!();
                }

                let confirmation = get_input("Confirm Password", "", true);

                if password != confirmation {
                    e!("Error: Passwords Don't Match.")
                } else {
                    break;
                }
            }
        } else {
            password = get_input("Password", "", true);
        }

        pw = s!(password);
        g_set_password(password);
    }

    pw
}

// Get a key from the password for V4
fn key_from_pw(password: &str, salt: &[u8], derivation: u8) -> Result<[u8; 32], EncryptionError> {
    let mut key = [0u8; 32];

    match derivation {
        0 => Ok(key),
        1 => {
            let params = Params::new(65536, 2, 1, Some(32))
                .map_err(|_| EncryptionError::KeyDerivationFailed)?;
            let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
            argon2
                .hash_password_into(password.as_bytes(), salt, &mut key)
                .map_err(|_| EncryptionError::KeyDerivationFailed)?;
            Ok(key)
        }
        2 => {
            let params = Params::new(1048576, 4, 1, Some(32))
                .map_err(|_| EncryptionError::KeyDerivationFailed)?;
            let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
            argon2
                .hash_password_into(password.as_bytes(), salt, &mut key)
                .map_err(|_| EncryptionError::KeyDerivationFailed)?;
            Ok(key)
        }
        other => Err(EncryptionError::InvalidDerivation(other)),
    }
}

// Fallback logic for V2 and V3 using sodiumoxide
fn legacy_decrypt(
    version: u8,
    derivation: u8,
    salt_bytes: &[u8],
    nonce_bytes: &[u8],
    ciphertext: &[u8],
    password: &str,
) -> Result<Vec<u8>, EncryptionError> {
    use sodiumoxide::crypto::aead;
    use sodiumoxide::crypto::aead::chacha20poly1305_ietf as aead_v2;
    use sodiumoxide::crypto::pwhash;

    if derivation == 0 {
        return Ok(ciphertext.to_vec());
    }

    // Ensure libsodium is initialized before performing any crypto operations
    sodiumoxide::init().map_err(|_| EncryptionError::CryptoFailed)?;
    let salt = pwhash::Salt::from_slice(salt_bytes).ok_or(EncryptionError::InvalidFormat)?;
    let mut key = aead::Key([0; aead::KEYBYTES]);

    let derive_res = match derivation {
        1 => pwhash::derive_key_interactive(&mut key.0, password.as_bytes(), &salt)
            .map_err(|_| EncryptionError::KeyDerivationFailed),
        2 => pwhash::derive_key_sensitive(&mut key.0, password.as_bytes(), &salt)
            .map_err(|_| EncryptionError::KeyDerivationFailed),
        other => Err(EncryptionError::InvalidDerivation(other)),
    };

    if let Err(err) = derive_res {
        zeroize_bytes(&mut key.0);
        return Err(err);
    }

    let result = match version {
        2 => {
            let mut key_v2 = aead_v2::Key(key.0);
            let res = aead_v2::Nonce::from_slice(nonce_bytes)
                .ok_or(EncryptionError::InvalidFormat)
                .and_then(|nonce| {
                    aead_v2::open(ciphertext, Some(&salt.0), &nonce, &key_v2)
                        .map_err(|_| EncryptionError::CryptoFailed)
                });
            zeroize_bytes(&mut key_v2.0);
            res
        }
        3 => aead::Nonce::from_slice(nonce_bytes)
            .ok_or(EncryptionError::InvalidFormat)
            .and_then(|nonce| {
                let header_ad =
                    EncryptedData::associated_data(version, derivation, &salt.0, &nonce.0);
                aead::open(ciphertext, Some(header_ad.as_slice()), &nonce, &key)
                    .map_err(|_| EncryptionError::CryptoFailed)
            }),
        other => Err(EncryptionError::UnsupportedVersion(other)),
    };

    zeroize_bytes(&mut key.0);
    result
}

// Enum for nonce types (v2 uses 12-byte, v3+ uses 24-byte)
enum NonceType {
    V2([u8; V2_NONCE_LEN]),
    V3([u8; V3_NONCE_LEN]),
}

impl NonceType {
    fn as_bytes(&self) -> &[u8] {
        match self {
            NonceType::V2(n) => n,
            NonceType::V3(n) => n,
        }
    }
}

// Struct for encrypted data
struct EncryptedData {
    version: u8,
    derivation: u8,
    salt: Vec<u8>,
    nonce: NonceType,
    ciphertext: Vec<u8>,
}

// Implement the encryption struct
impl EncryptedData {
    fn new(plaintext: &str, password: &str) -> Result<Self, EncryptionError> {
        Self::new_with_derivation(plaintext, password, g_get_derivation() as u8)
    }

    fn new_with_derivation(
        plaintext: &str,
        password: &str,
        derivation: u8,
    ) -> Result<Self, EncryptionError> {
        if derivation > 2 {
            return Err(EncryptionError::InvalidDerivation(derivation));
        }

        let version = CURRENT_VERSION;
        let mut salt = [0u8; V4_SALT_LEN];
        SysRng
            .try_fill_bytes(&mut salt)
            .map_err(|_| EncryptionError::CryptoFailed)?;
        let mut nonce_bytes = [0u8; V3_NONCE_LEN];
        SysRng
            .try_fill_bytes(&mut nonce_bytes)
            .map_err(|_| EncryptionError::CryptoFailed)?;

        let ciphertext = if derivation == 0 {
            plaintext.as_bytes().to_vec()
        } else {
            let mut key = key_from_pw(password, &salt, derivation)?;
            let cipher = XChaCha20Poly1305::new(&key.into());
            zeroize_bytes(&mut key);
            let xnonce = chacha20poly1305::XNonce::from(nonce_bytes);
            let header_ad = Self::associated_data(version, derivation, &salt, &nonce_bytes);

            let payload = Payload {
                msg: plaintext.as_bytes(),
                aad: &header_ad,
            };

            cipher
                .encrypt(&xnonce, payload)
                .map_err(|_| EncryptionError::CryptoFailed)?
        };

        Ok(EncryptedData {
            version,
            derivation,
            salt: salt.to_vec(),
            nonce: NonceType::V3(nonce_bytes),
            ciphertext,
        })
    }

    fn decrypt(&self, password: &str) -> Result<Vec<u8>, EncryptionError> {
        if self.derivation == 0 {
            return Ok(self.ciphertext.clone());
        }

        if self.version < CURRENT_VERSION {
            return legacy_decrypt(
                self.version,
                self.derivation,
                &self.salt,
                self.nonce.as_bytes(),
                &self.ciphertext,
                password,
            );
        }

        if self.version != CURRENT_VERSION {
            return Err(EncryptionError::UnsupportedVersion(self.version));
        }

        let nonce_bytes = match &self.nonce {
            NonceType::V3(bytes) => bytes,
            NonceType::V2(_) => return Err(EncryptionError::InvalidFormat),
        };

        let mut key = key_from_pw(password, &self.salt, self.derivation)?;
        let cipher = XChaCha20Poly1305::new(&key.into());
        zeroize_bytes(&mut key);
        let n = chacha20poly1305::XNonce::from(*nonce_bytes);
        let header_ad = Self::associated_data(self.version, self.derivation, &self.salt, nonce_bytes);

        let payload = Payload {
            msg: self.ciphertext.as_slice(),
            aad: &header_ad,
        };

        cipher
            .decrypt(&n, payload)
            .map_err(|_| EncryptionError::CryptoFailed)
    }

    fn associated_data(version: u8, derivation: u8, salt: &[u8], nonce: &[u8]) -> Vec<u8> {
        let mut data = Vec::with_capacity(2 + salt.len() + nonce.len());
        data.push(version);
        data.push(derivation);
        data.extend_from_slice(salt);
        data.extend_from_slice(nonce);
        data
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(
            2 + self.salt.len() + self.nonce.as_bytes().len() + self.ciphertext.len(),
        );
        bytes.push(self.version);
        bytes.push(self.derivation);
        bytes.extend_from_slice(&self.salt);
        bytes.extend_from_slice(self.nonce.as_bytes());
        bytes.extend_from_slice(&self.ciphertext);
        bytes
    }

    fn from_bytes(bytes: &[u8]) -> Result<Self, EncryptionError> {
        if bytes.len() < 2 {
            return Err(EncryptionError::InvalidFormat);
        }

        let n = 2;
        let version = bytes[0];
        let derivation = bytes[1];

        if !(2..=CURRENT_VERSION).contains(&version) {
            return Err(EncryptionError::UnsupportedVersion(version));
        }

        if derivation > 2 {
            return Err(EncryptionError::InvalidDerivation(derivation));
        }

        let sbytes = if version < CURRENT_VERSION {
            sodiumoxide::crypto::pwhash::SALTBYTES
        } else {
            V4_SALT_LEN
        };

        let (nonce, nbytes) = if version < 3 {
            let nbytes = V2_NONCE_LEN;

            if bytes.len() < (n + sbytes + nbytes) {
                return Err(EncryptionError::InvalidFormat);
            }

            let mut nonce_bytes = [0u8; V2_NONCE_LEN];
            nonce_bytes.copy_from_slice(&bytes[(n + sbytes)..(n + sbytes + nbytes)]);
            (NonceType::V2(nonce_bytes), nbytes)
        } else {
            let nbytes = V3_NONCE_LEN;

            if bytes.len() < (n + sbytes + nbytes) {
                return Err(EncryptionError::InvalidFormat);
            }

            let mut nonce_bytes = [0u8; V3_NONCE_LEN];
            nonce_bytes.copy_from_slice(&bytes[(n + sbytes)..(n + sbytes + nbytes)]);
            (NonceType::V3(nonce_bytes), nbytes)
        };

        let ciphertext = bytes[(n + sbytes + nbytes)..].to_vec();

        // Encrypted payloads must include at least the 16-byte Poly1305 tag
        if derivation != 0 && ciphertext.len() < AEAD_TAG_LEN {
            return Err(EncryptionError::InvalidFormat);
        }

        let salt = bytes[n..(n + sbytes)].to_vec();

        Ok(EncryptedData {
            version,
            derivation,
            salt,
            nonce,
            ciphertext,
        })
    }
}

// Encrypt the notes text, returning an error instead of panicking on failure
pub fn try_encrypt_text(plaintext: &str) -> Result<Vec<u8>, EncryptionError> {
    let derivation = g_get_derivation();
    let password = get_password(false);

    if derivation != 0 && password.is_empty() {
        return Err(EncryptionError::Cancelled);
    }

    let ciphertext = EncryptedData::new(plaintext, &password)?;
    Ok(ciphertext.to_bytes())
}

// Decrypt the file's bytes, returning a Result for callers that handle failure gracefully
pub fn try_decrypt_bytes(bytes: &[u8]) -> Result<String, EncryptionError> {
    let ciphertext = EncryptedData::from_bytes(bytes)?;
    g_set_derivation(ciphertext.derivation as usize);

    let password = if ciphertext.derivation == 0 {
        s!("none")
    } else {
        let pw = get_password(false);

        if pw.is_empty() {
            return Err(EncryptionError::Cancelled);
        }

        pw
    };

    let plaintext = ciphertext.decrypt(&password)?;
    String::from_utf8(plaintext).map_err(|_| EncryptionError::InvalidUtf8)
}

// Decrypt the file's bytes, exiting cleanly on cancel or with an error message on failure
pub fn decrypt_bytes(bytes: &[u8]) -> String {
    match try_decrypt_bytes(bytes) {
        Ok(text) => text,
        Err(EncryptionError::Cancelled) => exit(),
        Err(err) => {
            e!(err.message());
            exit_error()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encrypt_v4(plaintext: &str, password: &str, derivation: u8) -> Vec<u8> {
        EncryptedData::new_with_derivation(plaintext, password, derivation)
            .expect("v4 encryption should succeed")
            .to_bytes()
    }

    fn decrypt_raw(bytes: &[u8], password: &str) -> Result<String, EncryptionError> {
        let data = EncryptedData::from_bytes(bytes)?;
        let pt = data.decrypt(password)?;
        String::from_utf8(pt).map_err(|_| EncryptionError::InvalidUtf8)
    }

    fn make_legacy_v2(plaintext: &str, password: &str, derivation: u8) -> Vec<u8> {
        use sodiumoxide::crypto::aead::chacha20poly1305_ietf as aead_v2;
        use sodiumoxide::crypto::pwhash;

        sodiumoxide::init().unwrap();
        let salt = pwhash::gen_salt();
        let mut nonce_bytes = [0u8; V2_NONCE_LEN];
        SysRng.try_fill_bytes(&mut nonce_bytes).unwrap();
        let nonce = aead_v2::Nonce(nonce_bytes);
        let mut key = aead_v2::Key([0; aead_v2::KEYBYTES]);

        let ciphertext = if derivation == 0 {
            plaintext.as_bytes().to_vec()
        } else {
            match derivation {
                1 => {
                    pwhash::derive_key_interactive(&mut key.0, password.as_bytes(), &salt)
                        .unwrap();
                }
                2 => {
                    pwhash::derive_key_sensitive(&mut key.0, password.as_bytes(), &salt).unwrap();
                }
                _ => panic!("invalid derivation"),
            }

            aead_v2::seal(plaintext.as_bytes(), Some(&salt.0), &nonce, &key)
        };

        let mut bytes = vec![2u8, derivation];
        bytes.extend_from_slice(&salt.0);
        bytes.extend_from_slice(&nonce.0);
        bytes.extend_from_slice(&ciphertext);
        bytes
    }

    fn make_legacy_v3(plaintext: &str, password: &str, derivation: u8) -> Vec<u8> {
        use sodiumoxide::crypto::aead;
        use sodiumoxide::crypto::pwhash;

        sodiumoxide::init().unwrap();
        let salt = pwhash::gen_salt();
        let nonce = aead::gen_nonce();
        let mut key = aead::Key([0; aead::KEYBYTES]);

        let ciphertext = if derivation == 0 {
            plaintext.as_bytes().to_vec()
        } else {
            match derivation {
                1 => {
                    pwhash::derive_key_interactive(&mut key.0, password.as_bytes(), &salt)
                        .unwrap();
                }
                2 => {
                    pwhash::derive_key_sensitive(&mut key.0, password.as_bytes(), &salt).unwrap();
                }
                _ => panic!("invalid derivation"),
            }

            let ad = EncryptedData::associated_data(3, derivation, &salt.0, &nonce.0);
            aead::seal(plaintext.as_bytes(), Some(&ad), &nonce, &key)
        };

        let mut bytes = vec![3u8, derivation];
        bytes.extend_from_slice(&salt.0);
        bytes.extend_from_slice(&nonce.0);
        bytes.extend_from_slice(&ciphertext);
        bytes
    }

    #[test]
    fn v4_plain_roundtrip() {
        let msg = "header line\nNote 1\nNote 2 with unicode: 日本語 🔐";
        let bytes = encrypt_v4(msg, "", 0);
        assert_eq!(bytes[0], 4);
        assert_eq!(bytes[1], 0);
        assert_eq!(decrypt_raw(&bytes, "").unwrap(), msg);
        assert_eq!(decrypt_raw(&bytes, "anything").unwrap(), msg);
    }

    #[test]
    fn v4_interactive_roundtrip_and_unicode() {
        let msg = "page_size=10 row_space=false\nFirst note\nSecond note 😎 — café";
        let bytes = encrypt_v4(msg, "s3cr3t-pass!", 1);
        assert_eq!(bytes[0], 4);
        assert_eq!(bytes[1], 1);
        assert_eq!(decrypt_raw(&bytes, "s3cr3t-pass!").unwrap(), msg);
        assert_eq!(
            decrypt_raw(&bytes, "wrong-pass"),
            Err(EncryptionError::CryptoFailed)
        );
    }

    #[test]
    fn v4_empty_plaintext_roundtrip() {
        let bytes = encrypt_v4("", "pw", 1);
        assert_eq!(decrypt_raw(&bytes, "pw").unwrap(), "");
    }

    #[test]
    fn v4_sensitive_roundtrip() {
        let msg = "Dummy Space\nTop secret note";
        let bytes = encrypt_v4(msg, "sensitive-pw", 2);
        assert_eq!(bytes[0], 4);
        assert_eq!(bytes[1], 2);
        assert_eq!(decrypt_raw(&bytes, "sensitive-pw").unwrap(), msg);
        assert_eq!(
            decrypt_raw(&bytes, "wrong"),
            Err(EncryptionError::CryptoFailed)
        );
    }

    #[test]
    fn v4_random_salt_and_nonce_per_encryption() {
        let msg = "same plaintext";
        let a = encrypt_v4(msg, "pw", 1);
        let b = encrypt_v4(msg, "pw", 1);
        assert_ne!(a, b);
        assert_ne!(&a[2..18], &b[2..18]);
        assert_ne!(&a[18..42], &b[18..42]);
        assert_eq!(decrypt_raw(&a, "pw").unwrap(), msg);
        assert_eq!(decrypt_raw(&b, "pw").unwrap(), msg);
    }

    #[test]
    fn v4_detects_tampering_everywhere() {
        let msg = "header\nimportant note";
        let original = encrypt_v4(msg, "pass123", 1);

        // Tamper salt byte
        let mut tampered = original.clone();
        tampered[5] ^= 0x01;
        assert_eq!(
            decrypt_raw(&tampered, "pass123"),
            Err(EncryptionError::CryptoFailed)
        );

        // Tamper nonce byte
        let mut tampered = original.clone();
        tampered[25] ^= 0x80;
        assert_eq!(
            decrypt_raw(&tampered, "pass123"),
            Err(EncryptionError::CryptoFailed)
        );

        // Tamper ciphertext byte
        let mut tampered = original.clone();
        let ct_idx = 2 + V4_SALT_LEN + V3_NONCE_LEN;
        tampered[ct_idx] ^= 0x01;
        assert_eq!(
            decrypt_raw(&tampered, "pass123"),
            Err(EncryptionError::CryptoFailed)
        );

        // Tamper authentication tag byte
        let mut tampered = original.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        assert_eq!(
            decrypt_raw(&tampered, "pass123"),
            Err(EncryptionError::CryptoFailed)
        );

        // Tamper version byte (downgrade to v3)
        let mut tampered = original.clone();
        tampered[0] = 3;
        assert_eq!(
            decrypt_raw(&tampered, "pass123"),
            Err(EncryptionError::CryptoFailed)
        );
    }

    #[test]
    fn legacy_v2_decrypt_compatibility() {
        let msg = "Dummy Space\nLegacy v2 note";
        let bytes_enc = make_legacy_v2(msg, "oldpass", 1);
        assert_eq!(decrypt_raw(&bytes_enc, "oldpass").unwrap(), msg);
        assert_eq!(
            decrypt_raw(&bytes_enc, "badpass"),
            Err(EncryptionError::CryptoFailed)
        );

        let bytes_plain = make_legacy_v2(msg, "", 0);
        assert_eq!(decrypt_raw(&bytes_plain, "").unwrap(), msg);
    }

    #[test]
    fn legacy_v3_decrypt_compatibility() {
        let msg = "Dummy Space\nLegacy v3 note";
        let bytes_enc = make_legacy_v3(msg, "v3pass", 1);
        assert_eq!(decrypt_raw(&bytes_enc, "v3pass").unwrap(), msg);
        assert_eq!(
            decrypt_raw(&bytes_enc, "wrong"),
            Err(EncryptionError::CryptoFailed)
        );

        // Tampering with V3 header AAD (nonce) must fail
        let mut tampered = bytes_enc.clone();
        tampered[20] ^= 0x01;
        assert_eq!(
            decrypt_raw(&tampered, "v3pass"),
            Err(EncryptionError::CryptoFailed)
        );

        let bytes_plain = make_legacy_v3(msg, "", 0);
        assert_eq!(decrypt_raw(&bytes_plain, "").unwrap(), msg);
    }

    #[test]
    fn malformed_inputs_return_errors_without_panicking() {
        assert_eq!(
            EncryptedData::from_bytes(&[]).err(),
            Some(EncryptionError::InvalidFormat)
        );
        assert_eq!(
            EncryptedData::from_bytes(&[4]).err(),
            Some(EncryptionError::InvalidFormat)
        );
        assert_eq!(
            EncryptedData::from_bytes(&[0, 1]).err(),
            Some(EncryptionError::UnsupportedVersion(0))
        );
        assert_eq!(
            EncryptedData::from_bytes(&[1, 1]).err(),
            Some(EncryptionError::UnsupportedVersion(1))
        );
        assert_eq!(
            EncryptedData::from_bytes(&[5, 1]).err(),
            Some(EncryptionError::UnsupportedVersion(5))
        );
        assert_eq!(
            EncryptedData::from_bytes(&[4, 3]).err(),
            Some(EncryptionError::InvalidDerivation(3))
        );
        // Header present, but missing AEAD tag for encrypted mode
        let short_v4 = vec![4u8, 1];
        assert_eq!(
            EncryptedData::from_bytes(&short_v4).err(),
            Some(EncryptionError::InvalidFormat)
        );
        let mut no_tag = vec![4u8, 1];
        no_tag.extend_from_slice(&[0u8; V4_SALT_LEN + V3_NONCE_LEN + 5]);
        assert_eq!(
            EncryptedData::from_bytes(&no_tag).err(),
            Some(EncryptionError::InvalidFormat)
        );
    }

    #[test]
    fn zeroize_clears_buffer() {
        let mut buf = [0xAAu8; 32];
        zeroize_bytes(&mut buf);
        assert_eq!(buf, [0u8; 32]);
    }

    #[test]
    fn v4_wire_format_sizes_and_ciphertext_opacity() {
        let secret = "SuperSecretNoteText_987654321";
        let enc = encrypt_v4(secret, "pw", 1);
        assert_eq!(
            enc.len(),
            2 + V4_SALT_LEN + V3_NONCE_LEN + secret.len() + AEAD_TAG_LEN
        );
        // Plaintext must not appear verbatim inside the encrypted bytes
        assert!(
            !enc.windows(secret.len())
                .any(|window| window == secret.as_bytes())
        );

        let plain = encrypt_v4(secret, "", 0);
        assert_eq!(plain.len(), 2 + V4_SALT_LEN + V3_NONCE_LEN + secret.len());
    }

    #[test]
    fn v4_password_edge_cases() {
        let msg = "Dummy Space\nEdge case password note";

        // Unicode, whitespace, and long passwords
        for pw in [
            " ",
            "   leading and trailing   ",
            "pässwörd-日本語-🔑",
            &"a".repeat(1024),
        ] {
            let bytes = encrypt_v4(msg, pw, 1);
            assert_eq!(decrypt_raw(&bytes, pw).unwrap(), msg);

            // Near-miss password (extra space) must fail
            let wrong = format!("{} ", pw);
            assert_eq!(
                decrypt_raw(&bytes, &wrong),
                Err(EncryptionError::CryptoFailed)
            );
        }

        // Case sensitivity
        let bytes = encrypt_v4(msg, "CaseSensitive", 1);
        assert_eq!(
            decrypt_raw(&bytes, "casesensitive"),
            Err(EncryptionError::CryptoFailed)
        );
    }

    #[test]
    fn v4_large_multiline_payload_roundtrip() {
        let mut lines = vec![s!(
            "page_size=20 row_space=true color_1=37,41,51 color_2=202,207,218 color_3=136,192,209 use_colors=true"
        )];

        for i in 1..=5000 {
            lines.push(format!(
                "Note #{}: The quick brown fox jumps over the lazy dog",
                i
            ));
        }

        let payload = lines.join("\n");
        let bytes = encrypt_v4(&payload, "large-file-pw", 1);
        let recovered = decrypt_raw(&bytes, "large-file-pw").unwrap();
        assert_eq!(recovered, payload);
    }

    #[test]
    fn v4_derivation_tamper_rejected() {
        let msg = "header\nSensitive content that must not leak";
        let original = encrypt_v4(msg, "pass123", 1);

        // Tamper derivation from Interactive (1) to Sensitive (2) -> AAD + KDF mismatch
        let mut upgraded = original.clone();
        upgraded[1] = 2;
        assert_eq!(
            decrypt_raw(&upgraded, "pass123"),
            Err(EncryptionError::CryptoFailed)
        );

        // Tamper derivation from Interactive (1) to Plain (0) -> never yields plaintext
        let mut downgraded = original.clone();
        downgraded[1] = 0;
        let result = decrypt_raw(&downgraded, "pass123");
        assert_ne!(result.as_deref(), Ok(msg));

        // Tamper version from 4 to 2 -> fails format or auth
        let mut v2_downgraded = original;
        v2_downgraded[0] = 2;
        assert!(decrypt_raw(&v2_downgraded, "pass123").is_err());
    }

    #[test]
    fn v4_non_utf8_plaintext_returns_invalid_utf8_error() {
        let salt = [7u8; V4_SALT_LEN];
        let nonce_bytes = [9u8; V3_NONCE_LEN];
        let key = key_from_pw("pw", &salt, 1).unwrap();
        let cipher = XChaCha20Poly1305::new(&key.into());
        let ad = EncryptedData::associated_data(4, 1, &salt, &nonce_bytes);
        let invalid_utf8: &[u8] = &[0xFF, 0xFE, 0xFD];
        let ct = cipher
            .encrypt(
                &chacha20poly1305::XNonce::from(nonce_bytes),
                Payload {
                    msg: invalid_utf8,
                    aad: &ad,
                },
            )
            .unwrap();

        let data = EncryptedData {
            version: 4,
            derivation: 1,
            salt: salt.to_vec(),
            nonce: NonceType::V3(nonce_bytes),
            ciphertext: ct,
        };

        assert_eq!(
            decrypt_raw(&data.to_bytes(), "pw"),
            Err(EncryptionError::InvalidUtf8)
        );
    }

    #[test]
    fn legacy_v2_and_v3_upgrade_to_v4_roundtrip() {
        let msg = "page_size=10 row_space=false\nOld note 1\nOld note 2";

        for (legacy_bytes, expected_ver) in [
            (make_legacy_v2(msg, "migrate-pw", 1), 2u8),
            (make_legacy_v3(msg, "migrate-pw", 1), 3u8),
        ] {
            assert_eq!(legacy_bytes[0], expected_ver);
            let legacy_parsed = EncryptedData::from_bytes(&legacy_bytes).unwrap();
            assert_eq!(legacy_parsed.salt.len(), 32);

            let plaintext = decrypt_raw(&legacy_bytes, "migrate-pw").unwrap();
            assert_eq!(plaintext, msg);

            // Re-encrypting saves as V4 with 16-byte salt and 24-byte nonce
            let upgraded = encrypt_v4(&plaintext, "migrate-pw", legacy_parsed.derivation);
            assert_eq!(upgraded[0], CURRENT_VERSION);
            assert_eq!(upgraded[1], 1);
            let upgraded_parsed = EncryptedData::from_bytes(&upgraded).unwrap();
            assert_eq!(upgraded_parsed.salt.len(), V4_SALT_LEN);
            assert_eq!(upgraded_parsed.nonce.as_bytes().len(), V3_NONCE_LEN);
            assert_eq!(decrypt_raw(&upgraded, "migrate-pw").unwrap(), msg);
        }
    }

    #[test]
    fn legacy_v2_and_v3_tampering_and_truncation_detected() {
        let msg = "Dummy Space\nLegacy tampered note";

        // V2 tampering (salt, nonce, ciphertext, tag)
        let v2 = make_legacy_v2(msg, "pw", 1);
        for idx in [5usize, 36, 46, v2.len() - 1] {
            let mut tampered = v2.clone();
            tampered[idx] ^= 0x01;
            assert_eq!(
                decrypt_raw(&tampered, "pw"),
                Err(EncryptionError::CryptoFailed)
            );
        }

        // V2 truncated below header + tag (2 + 32 + 12 + 16 = 62)
        assert_eq!(
            EncryptedData::from_bytes(&v2[..50]).err(),
            Some(EncryptionError::InvalidFormat)
        );

        // V3 tampering (salt, nonce, ciphertext, tag)
        let v3 = make_legacy_v3(msg, "pw", 1);
        for idx in [5usize, 40, 58, v3.len() - 1] {
            let mut tampered = v3.clone();
            tampered[idx] ^= 0x01;
            assert_eq!(
                decrypt_raw(&tampered, "pw"),
                Err(EncryptionError::CryptoFailed)
            );
        }

        // V3 truncated below header + tag (2 + 32 + 24 + 16 = 74)
        assert_eq!(
            EncryptedData::from_bytes(&v3[..60]).err(),
            Some(EncryptionError::InvalidFormat)
        );
    }

    #[test]
    fn legacy_v3_sensitive_decrypt_compatibility() {
        let msg = "Dummy Space\nLegacy v3 sensitive note";
        let bytes = make_legacy_v3(msg, "v3-sensitive-pw", 2);
        assert_eq!(decrypt_raw(&bytes, "v3-sensitive-pw").unwrap(), msg);
        assert_eq!(
            decrypt_raw(&bytes, "wrong-pw"),
            Err(EncryptionError::CryptoFailed)
        );
    }

    #[test]
    fn encrypted_file_disk_roundtrip() {
        use crate::file::{atomic_write_file, read_file_bytes};
        use std::fs;

        let mut suffix = [0u8; 8];
        SysRng.try_fill_bytes(&mut suffix).unwrap();
        let name: String = suffix.iter().map(|b| format!("{:02x}", b)).collect();
        let tmp_dir = std::env::temp_dir().join(format!("effer_enc_disk_{}", name));
        let path = tmp_dir.join("notes.dat");

        // Write legacy V3 file to disk, read & decrypt, then upgrade to V4 on disk
        let original = "page_size=10 row_space=false\nNote A\nNote B";
        let v3_bytes = make_legacy_v3(original, "disk-pw", 1);
        atomic_write_file(&path, &v3_bytes).unwrap();

        let loaded_v3 = read_file_bytes(&path).unwrap();
        let decrypted = decrypt_raw(&loaded_v3, "disk-pw").unwrap();
        assert_eq!(decrypted, original);

        let updated = format!("{}\nNote C", decrypted);
        let v4_bytes = encrypt_v4(&updated, "disk-pw", 1);
        atomic_write_file(&path, &v4_bytes).unwrap();

        let loaded_v4 = read_file_bytes(&path).unwrap();
        assert_eq!(loaded_v4[0], CURRENT_VERSION);
        assert_eq!(decrypt_raw(&loaded_v4, "disk-pw").unwrap(), updated);

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
