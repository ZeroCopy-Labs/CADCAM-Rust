//! Shared build/runtime trust anchor. Only a public SPKI key belongs in this resource.
use rsa::{pkcs8::DecodePublicKey, traits::PublicKeyParts, RsaPublicKey};

pub fn embedded() -> Result<Option<RsaPublicKey>, String> {
    let pem = include_str!("../../../resource/license-public.pem").trim();
    if pem.is_empty() {
        return Ok(None);
    }
    let key = RsaPublicKey::from_public_key_pem(pem)
        .map_err(|_| "授权公钥必须是有效的 SPKI PUBLIC KEY PEM".to_string())?;
    if !matches!(key.n().bits(), 3072 | 4096) || key.e() != &rsa::BigUint::from(65537u32) {
        return Err("授权公钥需为 RSA 3072/4096 位、指数 65537".into());
    }
    Ok(Some(key))
}
