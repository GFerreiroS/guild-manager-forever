//! Secretos de los plugins: XChaCha20-Poly1305 con una clave del servidor. El texto en claro
//! solo existe al guardarlo y cuando el plugin lo pide; nunca se registra en logs.

use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

/// Clave de 32 bytes para cifrar secretos. `Debug` no la muestra.
#[derive(Clone)]
pub struct SecretKey([u8; 32]);

impl std::fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretKey(***)")
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SecretError {
    #[error("la clave debe ser de 32 bytes en base64 (openssl rand -base64 32)")]
    BadKey,
    #[error("no se pudo cifrar o descifrar el secreto")]
    Crypto,
}

impl SecretKey {
    /// Lee la clave: 32 bytes en base64 (`openssl rand -base64 32`).
    pub fn from_base64(s: &str) -> Result<Self, SecretError> {
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(s.trim())
            .map_err(|_| SecretError::BadKey)?;
        let arr: [u8; 32] = bytes.try_into().map_err(|_| SecretError::BadKey)?;
        Ok(Self(arr))
    }

    /// Genera una clave nueva (para el primer arranque).
    pub fn generate() -> Self {
        Self(XChaCha20Poly1305::generate_key(&mut OsRng).into())
    }

    pub fn to_base64(&self) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(self.0)
    }

    /// Cifra; devuelve `(nonce, texto cifrado)`. `aad` liga el secreto a su plugin y nombre.
    pub fn seal(&self, aad: &str, plaintext: &str) -> Result<(Vec<u8>, Vec<u8>), SecretError> {
        let cipher = XChaCha20Poly1305::new((&self.0).into());
        let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
        let ct = cipher
            .encrypt(
                &nonce,
                chacha20poly1305::aead::Payload {
                    msg: plaintext.as_bytes(),
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| SecretError::Crypto)?;
        Ok((nonce.to_vec(), ct))
    }

    pub fn open(&self, aad: &str, nonce: &[u8], ciphertext: &[u8]) -> Result<String, SecretError> {
        if nonce.len() != 24 {
            return Err(SecretError::Crypto);
        }
        let cipher = XChaCha20Poly1305::new((&self.0).into());
        let pt = cipher
            .decrypt(
                XNonce::from_slice(nonce),
                chacha20poly1305::aead::Payload {
                    msg: ciphertext,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| SecretError::Crypto)?;
        String::from_utf8(pt).map_err(|_| SecretError::Crypto)
    }
}

/// Datos asociados: el secreto solo se descifra para el mismo plugin y nombre.
pub fn aad(plugin_id: &str, name: &str) -> String {
    format!("{plugin_id}\u{0}{name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_binding() {
        let k = SecretKey::generate();
        let (n, ct) = k.seal(&aad("a/b", "token"), "s3cr3t").unwrap_or_default();
        assert_eq!(
            k.open(&aad("a/b", "token"), &n, &ct),
            Ok("s3cr3t".to_owned())
        );
        assert_eq!(
            k.open(&aad("a/c", "token"), &n, &ct),
            Err(SecretError::Crypto)
        );
        assert!(!format!("{k:?}").contains(&k.to_base64()));
    }

    #[test]
    fn key_parsing() {
        assert_eq!(
            SecretKey::from_base64("abc").err(),
            Some(SecretError::BadKey)
        );
        assert_eq!(
            SecretKey::from_base64("AAAA").err(),
            Some(SecretError::BadKey)
        );
        let k = SecretKey::generate();
        assert!(SecretKey::from_base64(&k.to_base64()).is_ok());
    }
}
