use crate::error::MysError;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use rand_core::OsRng;
use rsa::pkcs8::DecodePublicKey;
use rsa::{Pkcs1v15Encrypt, RsaPublicKey};

/// Porte Account SDK 2.44.0 X.509 SubjectPublicKeyInfo RSA-1024 public key (Base64 body).
pub const PASSPORT_RSA_PUBLIC_KEY_B64: &str =
    "MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQDDvekdPMHN3AYhm/vktJT+YJr7cI5DcsNKqdsx5DZX0gDuWFuIjzdwButrIYPNmRJ1G8ybDIF7oDW2eEpm5sMbL9zs9ExXCdvqrn51qELbqj0XxtMTIpaCHFSI50PfPpTFV9Xt/hmyVwokoOXFlAEgCn+QCgGs52bFoYMtyi+xEQIDAQAB";

/// Encrypt UTF-8 plaintext with the default Porte Account SDK RSA public key using
/// PKCS#1 v1.5 padding (`RSA/None/PKCS1Padding`) and return single-line Base64 (`NO_WRAP`).
pub fn encrypt_passport_field(plaintext: &str) -> Result<String, MysError> {
    encrypt_with_spki_b64(plaintext, PASSPORT_RSA_PUBLIC_KEY_B64)
}

/// Encrypt UTF-8 plaintext with an arbitrary Base64-encoded X.509 SPKI RSA public key.
pub fn encrypt_with_spki_b64(plaintext: &str, spki_b64: &str) -> Result<String, MysError> {
    let cleaned: String = spki_b64.chars().filter(|c| !c.is_whitespace()).collect();
    let der = STANDARD
        .decode(&cleaned)
        .map_err(|e| MysError::Crypto(format!("RSA 公钥 Base64 解码失败: {e}")))?;
    let pub_key = RsaPublicKey::from_public_key_der(&der)
        .map_err(|e| MysError::Crypto(format!("RSA 公钥 DER 解析失败: {e}")))?;
    let mut rng = OsRng;
    let encrypted = pub_key
        .encrypt(&mut rng, Pkcs1v15Encrypt, plaintext.as_bytes())
        .map_err(|e| MysError::Crypto(format!("RSA PKCS#1 v1.5 加密失败: {e}")))?;
    Ok(STANDARD.encode(encrypted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::pkcs8::EncodePublicKey;
    use rsa::RsaPrivateKey;

    #[test]
    fn passport_rsa_1024_public_key_produces_172_char_no_wrap_base64() {
        let ct1 = encrypt_passport_field("+86").expect("encrypt area_code");
        let ct2 = encrypt_passport_field("13800138000").expect("encrypt mobile");
        let ct3 = encrypt_passport_field("13800138000").expect("encrypt mobile again");

        assert_eq!(ct1.len(), 172);
        assert_eq!(ct2.len(), 172);
        assert_eq!(ct3.len(), 172);
        assert!(!ct1.contains('\n') && !ct1.contains('\r'));
        assert!(ct1.ends_with('='));
        assert_ne!(ct2, ct3);

        let raw = STANDARD.decode(&ct2).expect("valid base64");
        assert_eq!(raw.len(), 128);
    }

    #[test]
    fn spki_pkcs1v15_encrypt_decrypt_roundtrip() {
        let mut rng = OsRng;
        let priv_key = RsaPrivateKey::new(&mut rng, 1024).expect("keygen");
        let pub_der = priv_key
            .to_public_key()
            .to_public_key_der()
            .expect("spki der");
        let pub_b64 = STANDARD.encode(pub_der.as_bytes());

        let secret = "P@ssw0rd_测试123";
        let ct_b64 = encrypt_with_spki_b64(secret, &pub_b64).expect("encrypt");
        let ct = STANDARD.decode(&ct_b64).expect("decode b64");
        let plain = priv_key.decrypt(Pkcs1v15Encrypt, &ct).expect("decrypt");
        assert_eq!(String::from_utf8(plain).expect("utf8"), secret);
    }
}
