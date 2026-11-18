//! Meta Flow envelopes use RSA-OAEP-SHA256, AES-128-GCM and a complemented response IV.
//! Only public RSA keys enter the emulator; per-request AES material is never persisted.
use crate::engine::EngineError;
use aes_gcm::{
    AesGcm, KeyInit,
    aead::{Aead, consts::U16},
    aes::Aes128,
};
use aws_lc_rs::rsa::{OAEP_SHA256_MGF1SHA256, OaepPublicEncryptingKey, PublicEncryptingKey};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Serialize;
use serde_json::Value;
use zeroize::Zeroizing;

pub(super) const WIRE_LIMIT: usize = 32 * 1024;
pub(super) const PLAIN_LIMIT: usize = 16 * 1024;
type Cipher = AesGcm<Aes128, U16>;
fn invalid() -> EngineError {
    EngineError::Invalid("Use a PEM-encoded 2048-bit RSA SubjectPublicKeyInfo public key.")
}
pub(crate) fn public_key(pem: &str) -> Result<(String, PublicEncryptingKey), EngineError> {
    if pem.len() > 4096 {
        return Err(invalid());
    }
    let data = pem
        .trim()
        .strip_prefix("-----BEGIN PUBLIC KEY-----")
        .and_then(|s| s.strip_suffix("-----END PUBLIC KEY-----"))
        .ok_or_else(invalid)?;
    let encoded: String = data.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let der = STANDARD.decode(encoded).map_err(|_| invalid())?;
    let key = PublicEncryptingKey::from_der(&der).map_err(|_| invalid())?;
    if key.key_size_bits() != 2048 {
        return Err(invalid());
    }
    let base64 = STANDARD.encode(&der);
    let mut canonical = String::from("-----BEGIN PUBLIC KEY-----\n");
    for line in base64.as_bytes().chunks(64) {
        canonical.push_str(std::str::from_utf8(line).map_err(|_| invalid())?);
        canonical.push('\n');
    }
    canonical.push_str("-----END PUBLIC KEY-----\n");
    Ok((canonical, key))
}
#[derive(Serialize)]
struct Envelope {
    encrypted_aes_key: String,
    encrypted_flow_data: String,
    initial_vector: String,
}
pub(super) struct Session {
    key: Zeroizing<[u8; 16]>,
    iv: [u8; 16],
}
impl Session {
    pub(super) fn seal(public: &str, plain: &[u8]) -> Result<(String, Self), EngineError> {
        let mut key = Zeroizing::new([0; 16]);
        let mut iv = [0; 16];
        getrandom::fill(key.as_mut())
            .map_err(|_| EngineError::Internal("Secure random number generation failed."))?;
        getrandom::fill(&mut iv)
            .map_err(|_| EngineError::Internal("Secure random number generation failed."))?;
        let session = Self { key, iv };
        let (_, public) = public_key(public)?;
        let rsa = OaepPublicEncryptingKey::new(public)
            .map_err(|_| EngineError::Internal("Flow encryption failed."))?;
        let mut encrypted_key = vec![0; rsa.ciphertext_size()];
        let encrypted_key = rsa
            .encrypt(
                &OAEP_SHA256_MGF1SHA256,
                session.key.as_ref(),
                &mut encrypted_key,
                None,
            )
            .map_err(|_| EngineError::Internal("Flow encryption failed."))?;
        let cipher = Cipher::new_from_slice(session.key.as_ref())
            .map_err(|_| EngineError::Internal("Flow encryption failed."))?;
        let encrypted = cipher
            .encrypt(&session.iv.into(), plain)
            .map_err(|_| EngineError::Internal("Flow encryption failed."))?;
        let envelope = Envelope {
            encrypted_aes_key: STANDARD.encode(encrypted_key),
            encrypted_flow_data: STANDARD.encode(encrypted),
            initial_vector: STANDARD.encode(iv),
        };
        Ok((
            serde_json::to_string(&envelope)
                .map_err(|_| EngineError::Internal("Flow payload could not be serialized."))?,
            session,
        ))
    }
    pub(super) fn open(self, body: &[u8]) -> Result<Value, EngineError> {
        let invalid = || {
            EngineError::Invalid("Flow endpoint response could not be authenticated or decoded.")
        };
        if body.len() > WIRE_LIMIT {
            return Err(invalid());
        }
        let text = std::str::from_utf8(body).map_err(|_| invalid())?.trim();
        let encrypted = STANDARD.decode(text).map_err(|_| invalid())?;
        let cipher = Cipher::new_from_slice(self.key.as_ref()).map_err(|_| invalid())?;
        let iv = self.iv.map(|b| !b);
        let plain = Zeroizing::new(
            cipher
                .decrypt(&iv.into(), encrypted.as_ref())
                .map_err(|_| invalid())?,
        );
        if plain.len() > PLAIN_LIMIT {
            return Err(invalid());
        }
        let value: Value = serde_json::from_slice(&plain).map_err(|_| invalid())?;
        if !value.is_object() {
            return Err(invalid());
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::rsa::{OaepPrivateDecryptingKey, PrivateDecryptingKey};
    fn fixture() -> Value {
        serde_json::from_str(include_str!("../../tests/fixtures/flow-crypto.json")).unwrap()
    }
    fn decode(value: &Value) -> Vec<u8> {
        STANDARD.decode(value.as_str().unwrap()).unwrap()
    }
    #[test]
    fn opens_independent_node_response_and_authenticates_all_bytes() {
        let f = fixture();
        let key: [u8; 16] = decode(&f["aes_key"]).try_into().unwrap();
        let iv = decode(&f["iv"]).try_into().unwrap();
        assert_eq!(
            Session {
                key: Zeroizing::new(key),
                iv
            }
            .open(f["encrypted_response"].as_str().unwrap().as_bytes())
            .unwrap(),
            f["response"]
        );
        let mut bad = decode(&f["encrypted_response"]);
        bad[0] ^= 1;
        assert!(
            Session {
                key: Zeroizing::new(key),
                iv
            }
            .open(STANDARD.encode(bad).as_bytes())
            .is_err()
        );
        assert!(
            Session {
                key: Zeroizing::new(key),
                iv: iv.map(|b| !b)
            }
            .open(f["encrypted_response"].as_str().unwrap().as_bytes())
            .is_err()
        );
    }
    #[test]
    fn independent_oaep_fixture_and_fresh_envelopes_use_sha256_and_sixteen_byte_ivs() {
        let f = fixture();
        let pem = f["private_key"].as_str().unwrap();
        let encoded: String = pem
            .lines()
            .filter(|line| !line.starts_with("-----"))
            .collect();
        let private = PrivateDecryptingKey::from_pkcs8(&STANDARD.decode(encoded).unwrap()).unwrap();
        let rsa = OaepPrivateDecryptingKey::new(private).unwrap();
        let mut buffer = vec![0; 256];
        let key = rsa
            .decrypt(
                &OAEP_SHA256_MGF1SHA256,
                &decode(&f["envelope"]["encrypted_aes_key"]),
                &mut buffer,
                None,
            )
            .unwrap();
        assert_eq!(key, decode(&f["aes_key"]));
        for _ in 0..2 {
            let (body, _) = Session::seal(
                f["public_key"].as_str().unwrap(),
                f["request"].to_string().as_bytes(),
            )
            .unwrap();
            let envelope: Value = serde_json::from_str(&body).unwrap();
            let key = rsa
                .decrypt(
                    &OAEP_SHA256_MGF1SHA256,
                    &decode(&envelope["encrypted_aes_key"]),
                    &mut buffer,
                    None,
                )
                .unwrap();
            let cipher = Cipher::new_from_slice(key).unwrap();
            let nonce: [u8; 16] = decode(&envelope["initial_vector"]).try_into().unwrap();
            let plain = cipher
                .decrypt(
                    &nonce.into(),
                    decode(&envelope["encrypted_flow_data"]).as_ref(),
                )
                .unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&plain).unwrap(),
                f["request"]
            );
        }
    }
}
