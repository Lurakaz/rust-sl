//! `Cryptography/ECDSA.cs`: BouncyCastle `SHA-256withECDSA` verification.
//!
//! Keys are PEM `SubjectPublicKeyInfo`; the curve is taken from the key (the central master key
//! is secp521r1). Signatures are ASN.1 DER `(r, s)`. The digest is always SHA-256, applied to the
//! UTF-8 bytes of the signed string, regardless of curve size.

use ecdsa::signature::hazmat::PrehashVerifier;
use sha2::{Digest, Sha256};
use spki::DecodePublicKey;

#[derive(Clone)]
pub enum PublicKey {
    P256(p256::ecdsa::VerifyingKey),
    P384(p384::ecdsa::VerifyingKey),
    P521(Box<p521::ecdsa::VerifyingKey>),
}

impl std::fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::P256(_) => "PublicKey(P-256)",
            Self::P384(_) => "PublicKey(P-384)",
            Self::P521(_) => "PublicKey(P-521)",
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    #[error("unsupported or malformed EC public key")]
    Unsupported,
}

impl PublicKey {
    /// `ECDSA.PublicKeyFromString`. Accepts `\r\n` or `\n` line endings.
    pub fn from_pem(pem: &str) -> Result<Self, KeyError> {
        let pem = pem.replace("\r\n", "\n");
        let pem = pem.trim();
        if let Ok(k) = p256::ecdsa::VerifyingKey::from_public_key_pem(pem) {
            return Ok(Self::P256(k));
        }
        if let Ok(k) = p384::ecdsa::VerifyingKey::from_public_key_pem(pem) {
            return Ok(Self::P384(k));
        }
        if let Ok(pk) = p521::PublicKey::from_public_key_pem(pem) {
            let k = p521::ecdsa::VerifyingKey::from_affine(*pk.as_affine()).map_err(|_| KeyError::Unsupported)?;
            return Ok(Self::P521(Box::new(k)));
        }
        Err(KeyError::Unsupported)
    }

    /// Verify a DER signature over an already-computed SHA-256 digest.
    pub fn verify_digest(&self, digest: &[u8; 32], der_sig: &[u8]) -> bool {
        match self {
            Self::P256(k) => p256::ecdsa::DerSignature::try_from(der_sig)
                .ok()
                .and_then(|s| p256::ecdsa::Signature::try_from(s).ok())
                .is_some_and(|s| k.verify_prehash(digest, &s).is_ok()),
            Self::P384(k) => p384::ecdsa::DerSignature::try_from(der_sig)
                .ok()
                .and_then(|s| p384::ecdsa::Signature::try_from(s).ok())
                .is_some_and(|s| k.verify_prehash(digest, &s).is_ok()),
            Self::P521(k) => {
                // BouncyCastle uses a digest shorter than the order as a plain big-endian
                // integer; the ecdsa crate rejects prehashes < half the field size, so
                // left-pad to the 66-byte field width (same integer value).
                let mut padded = [0u8; 66];
                padded[66 - digest.len()..].copy_from_slice(digest);
                p521::ecdsa::DerSignature::try_from(der_sig)
                    .ok()
                    .and_then(|s| p521::ecdsa::Signature::try_from(s).ok())
                    .is_some_and(|s| k.verify_prehash(&padded, &s).is_ok())
            }
        }
    }
}

/// `ECDSA.VerifyBytes(string data, byte[] signature, key)`.
pub fn verify_bytes(data: &str, signature: &[u8], key: &PublicKey) -> bool {
    let digest: [u8; 32] = Sha256::digest(data.as_bytes()).into();
    key.verify_digest(&digest, signature)
}

/// `ECDSA.Verify(string data, string base64Signature, key)`.
pub fn verify_b64(data: &str, signature_b64: &str, key: &PublicKey) -> bool {
    use base64::Engine;
    // Convert.FromBase64String ignores ASCII whitespace anywhere in the input.
    let cleaned: String = signature_b64.chars().filter(|c| !matches!(c, ' ' | '\t' | '\r' | '\n')).collect();
    match base64::engine::general_purpose::STANDARD.decode(cleaned) {
        Ok(sig) => verify_bytes(data, &sig, key),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_master_key() {
        let k = PublicKey::from_pem(crate::keys::MASTER_PUBLIC_KEY).unwrap();
        assert!(matches!(k, PublicKey::P521(_)));
        assert!(!verify_bytes("x", &[0x30, 0x00], &k));
    }

    /// Vector produced independently by .NET `ECDsa.SignData(SHA256, Rfc3279DerSequence)` on P-521,
    /// i.e. the same SHA-256-with-ECDSA math BouncyCastle uses for central tokens.
    #[test]
    fn p521_sha256_dotnet_vector() {
        let pem = "-----BEGIN PUBLIC KEY-----\nMIGbMBAGByqGSM49AgEGBSuBBAAjA4GGAAQBwrMM9qJ41753oIvE1WxWtPFjz7mE\nyCZ1bgcdBKqCLAF7EBn3kGcz6JtkZcig88oQXIDTaha0OD6xDYJhUnJpt8QBPve0\nW7JVGW7AoBBbS4EQh/hGHEfTq4LV35+VsqU91EWSnSsr+5aNecG4gNjLskZ0kYhG\nJDB+J5sgYr2GMxaNapA=\n-----END PUBLIC KEY-----";
        let key = PublicKey::from_pem(pem).unwrap();
        let msg = "76561198000000000@steam;0;BR;1893456000";
        let sig = "MIGHAkFSq5lRUT9rz3ibJmZyOYK13LIOV3lsKWiH6lYcfwskCesZcngKC8Sv76BNIeuevIZLFanisrhEFULLu1urfXk9zwJCAPfIv/dbb4rxO/x4Ot9Kguy1gBdP7RGmiOZk7NVIdLaGH1sNOgbEB07HAHv22GK0YX51d498Tr4o3wan2KiJupKj";
        assert!(verify_b64(msg, sig, &key));
        assert!(!verify_b64("76561198000000000@steam;0;BR;1893456001", sig, &key));
        // embedded whitespace is ignored like Convert.FromBase64String
        let wrapped = format!("{}\r\n{}", &sig[..40], &sig[40..]);
        assert!(verify_b64(msg, &wrapped, &key));
    }

    #[test]
    fn p256_roundtrip() {
        use p256::ecdsa::{signature::hazmat::PrehashSigner, SigningKey};
        use spki::EncodePublicKey;
        let sk = SigningKey::from_slice(&[7u8; 32]).unwrap();
        let pem = sk.verifying_key().to_public_key_pem(spki::der::pem::LineEnding::CRLF).unwrap();
        let key = PublicKey::from_pem(&pem).unwrap();
        let msg = "user@steam;0;BR;1700000000";
        let digest: [u8; 32] = Sha256::digest(msg.as_bytes()).into();
        let sig: p256::ecdsa::Signature = sk.sign_prehash(&digest).unwrap();
        assert!(verify_bytes(msg, sig.to_der().as_bytes(), &key));
        assert!(!verify_bytes("tampered", sig.to_der().as_bytes(), &key));
    }
}
