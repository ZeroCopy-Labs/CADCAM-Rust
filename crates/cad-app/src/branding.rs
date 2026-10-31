//! Signed display metadata. It never changes product identity, licensing, or project storage.
use base64::{engine::general_purpose::STANDARD, Engine};
use bevy::prelude::Resource;
use rsa::{pss, signature::Verifier};
use serde::Deserialize;
use sha2::Sha256;
use std::{
    io::Read,
    path::{Path, PathBuf},
};

use crate::{licensing::PRODUCT_ID, product_info::ProductInfo};

pub const PURPOSE: &str = "CADCAM-Rust/branding/v1";
pub const PACKAGE_FILE: &str = "release.cadcam-branding";

#[derive(Resource)]
pub struct Branding {
    pub info: ProductInfo,
    pub source: String,
    pub message: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    schema: u32,
    purpose: String,
    product_id: String,
    issued_at: u64,
    product: ProductInfo,
}

impl Branding {
    pub fn load() -> Self {
        let mut branding = Self {
            info: ProductInfo::embedded().expect("内嵌发行信息无效"),
            source: "内嵌发行信息".into(),
            message: String::new(),
        };
        for path in [Some(local_path()), package_path()].into_iter().flatten() {
            match read(&path) {
                Ok(bytes) => match verify(&bytes) {
                    Ok(info) => {
                        branding.info = info;
                        branding.source = path.display().to_string();
                        return branding;
                    }
                    Err(error) => branding
                        .message
                        .push_str(&format!("发行资料未采用（{}）：{error}\n", path.display())),
                },
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => branding.message.push_str(&format!(
                    "无法读取发行资料（{}）：{error}\n",
                    path.display()
                )),
            }
        }
        branding
    }

    pub fn import(&mut self, path: &Path) -> Result<(), String> {
        let bytes = read(path).map_err(|e| format!("无法读取发行资料：{e}"))?;
        let info = verify(&bytes)?;
        let destination = local_path();
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        cad_core::write_file(&destination, &bytes, false).map_err(|e| e.to_string())?;
        self.info = info;
        self.source = destination.display().to_string();
        self.message =
            "签名发行资料已验证并保存；窗口名称已更新，EXE 文件属性需重新构建后更新。".into();
        Ok(())
    }

    pub fn title(&self, development: bool) -> String {
        if development {
            format!("{} · 开发构建（未配置授权公钥）", self.info.name)
        } else {
            self.info.name.clone()
        }
    }
}

fn verify(bytes: &[u8]) -> Result<ProductInfo, String> {
    let key =
        crate::license_key::embedded()?.ok_or_else(|| "本构建没有发行验签公钥".to_string())?;
    let envelope: Envelope =
        serde_json::from_slice(bytes).map_err(|_| "发行资料格式无效".to_string())?;
    let payload = STANDARD
        .decode(envelope.payload)
        .map_err(|_| "发行载荷编码无效".to_string())?;
    if payload.len() > 32 * 1024 {
        return Err("发行载荷不能超过 32 KiB".into());
    }
    let signature = STANDARD
        .decode(envelope.signature)
        .map_err(|_| "发行签名编码无效".to_string())?;
    let signature = pss::Signature::try_from(signature.as_slice())
        .map_err(|_| "发行签名格式无效".to_string())?;
    pss::VerifyingKey::<Sha256>::new_with_salt_len(key, 32)
        .verify(&payload, &signature)
        .map_err(|_| "发行签名无效或公钥不匹配，当前信息保持不变".to_string())?;
    let payload: Payload =
        serde_json::from_slice(&payload).map_err(|_| "发行资料内容无效".to_string())?;
    if payload.schema != 1
        || payload.purpose != PURPOSE
        || payload.product_id != PRODUCT_ID
        || payload.issued_at == 0
    {
        return Err("发行资料版本、用途或产品不匹配".into());
    }
    payload.product.validate()?;
    Ok(payload.product)
}

fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(64 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 64 * 1024 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "发行文件不能超过 64 KiB",
        ));
    }
    Ok(bytes)
}

fn local_path() -> PathBuf {
    crate::licensing::license_path().with_file_name("branding.cadcam-branding")
}

fn package_path() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join(PACKAGE_FILE))
}
