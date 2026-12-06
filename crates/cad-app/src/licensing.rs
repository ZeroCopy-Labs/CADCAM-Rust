//! Offline license verification and operation guard. No signing secret exists in the client.
use base64::{engine::general_purpose::STANDARD, Engine};
use rsa::{pss, signature::Verifier, RsaPublicKey};
use serde::Deserialize;
use sha2::Sha256;
use std::{
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::{license_machine::Machine, ViewerState};

pub const PRODUCT_ID: &str = "CADCAM-Rust";
const PURPOSE_V1: &str = "CADCAM-Rust/offline-license/v1";
const PURPOSE_V2: &str = "CADCAM-Rust/offline-license/v2";
const LICENSE_FILENAME: &str = "license.cadcam-license";
const MAX_FILE_SIZE: u64 = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Claims {
    schema: u32,
    purpose: String,
    product_id: String,
    license_id: String,
    customer: Option<String>,
    machine_code: String,
    machine_source: Option<String>,
    issued_at: u64,
    expires_at: Option<u64>,
    scope: String,
}

pub struct State {
    key: Result<Option<RsaPublicKey>, String>,
    machine: Result<Machine, String>,
    claims: Option<Claims>,
    error: String,
    checked: Instant,
    pub message: String,
}

impl Default for State {
    fn default() -> Self {
        let mut state = Self {
            key: crate::license_key::embedded(),
            machine: crate::license_machine::identify(),
            claims: None,
            error: String::new(),
            checked: Instant::now(),
            message: String::new(),
        };
        state.reload();
        state
    }
}

impl State {
    pub fn has_key(&self) -> bool {
        matches!(self.key, Ok(Some(_)))
    }

    pub fn allowed(&self) -> bool {
        self.has_key()
            && self
                .claims
                .as_ref()
                .is_some_and(|claims| valid_time(claims).is_ok())
    }

    pub fn status(&self) -> String {
        if let Some(claims) = &self.claims {
            return match valid_time(claims) {
                Ok(()) => "已授权 · 完整 CAD/CAM".into(),
                Err(error) => error,
            };
        }
        self.error.clone()
    }

    pub fn license_id(&self) -> Option<&str> {
        self.claims
            .as_ref()
            .map(|claims| claims.license_id.as_str())
    }

    pub fn expiry(&self) -> Option<String> {
        self.claims.as_ref().map(|claims| match claims.expires_at {
            None => "永久".into(),
            Some(timestamp) => time::OffsetDateTime::from_unix_timestamp(timestamp as i64)
                .ok()
                .and_then(|date| {
                    date.format(
                        &time::format_description::parse_borrowed::<2>(
                            "[year]-[month]-[day] [hour]:[minute] UTC",
                        )
                        .ok()?,
                    )
                    .ok()
                })
                .unwrap_or_else(|| "无效时间".into()),
        })
    }

    pub fn machine(&self) -> Result<&Machine, &str> {
        self.machine.as_ref().map_err(String::as_str)
    }

    pub fn refresh_if_due(&mut self) {
        if self.checked.elapsed() >= Duration::from_secs(30) {
            self.reload();
        }
    }

    pub fn reload(&mut self) {
        self.checked = Instant::now();
        self.claims = None;
        match &self.key {
            Ok(Some(_)) => {}
            Ok(None) => {
                self.error =
                    "本程序未配置有效签发公钥，CAD/CAM 功能已禁用；请发行人安装公钥后重新构建"
                        .into();
                return;
            }
            Err(error) => {
                self.error = format!("签发公钥无效，CAD/CAM 功能已禁用：{error}");
                return;
            }
        }
        let result = license_path()
            .and_then(|path| match path.try_exists() {
                Ok(true) => read_bounded(&path),
                Ok(false) => read_bounded(&user_data_dir().join(LICENSE_FILENAME)),
                Err(error) => Err(format!("无法访问程序目录内的许可证：{error}")),
            })
            .and_then(|bytes| self.verify(&bytes));
        match result {
            Ok(claims) => {
                self.claims = Some(claims);
                self.error.clear();
            }
            Err(error) => self.error = error,
        }
    }

    pub fn import(&mut self, path: &Path) -> Result<(), String> {
        let bytes = read_bounded(path)?;
        let claims = self.verify(&bytes)?;
        valid_time(&claims)?;
        let destination = license_path()?;
        cad_core::write_file(&destination, &bytes, false)
            .map_err(|e| format!("无法将许可证保存到程序目录 {}：{e}", destination.display()))?;
        self.claims = Some(claims);
        self.error.clear();
        self.checked = Instant::now();
        Ok(())
    }

    fn verify(&self, bytes: &[u8]) -> Result<Claims, String> {
        let key = self
            .key
            .as_ref()
            .map_err(Clone::clone)?
            .as_ref()
            .ok_or_else(|| "本构建尚未配置签发公钥，请发行人安装公钥后重新构建".to_string())?;
        let envelope: Envelope =
            serde_json::from_slice(bytes).map_err(|_| "许可证格式无效".to_string())?;
        let payload = STANDARD
            .decode(envelope.payload)
            .map_err(|_| "许可证载荷编码无效".to_string())?;
        if payload.len() > 16 * 1024 {
            return Err("许可证载荷过大".into());
        }
        let signature = STANDARD
            .decode(envelope.signature)
            .map_err(|_| "许可证签名编码无效".to_string())?;
        let signature = pss::Signature::try_from(signature.as_slice())
            .map_err(|_| "许可证签名格式无效".to_string())?;
        pss::VerifyingKey::<Sha256>::new_with_salt_len(key.clone(), 32)
            .verify(&payload, &signature)
            .map_err(|_| "许可证签名无效或签发公钥不匹配".to_string())?;
        let claims: Claims =
            serde_json::from_slice(&payload).map_err(|_| "许可证内容无效".to_string())?;
        if !matches!((claims.schema, claims.purpose.as_str()), (1, PURPOSE_V1) | (2, PURPOSE_V2))
            || claims.product_id != PRODUCT_ID
            || claims.scope != "full"
        {
            return Err("许可证版本、用途、产品或授权范围不匹配".into());
        }
        if claims.license_id.trim().is_empty()
            || claims.license_id.len() > 128
        {
            return Err("许可证编号无效".into());
        }
        let machine = self.machine().map_err(str::to_string)?;
        if claims.schema == 1 && !claims.customer.as_deref().is_some_and(|name| {
            !name.trim().is_empty() && name.chars().count() <= 200 && !name.contains('\0')
        }) {
            return Err("旧版许可证内容无效".into());
        }
        if claims.schema == 2 && (claims.customer.is_some() || claims.machine_source.is_some()) {
            return Err("许可证内容不符合当前版本".into());
        }
        if claims.machine_code != machine.code
            || (claims.schema == 1 && claims.machine_source.as_deref() != Some(machine.source))
        {
            return Err("许可证不属于本机；更换主板/机器后需重新申请授权".into());
        }
        if claims.issued_at > i64::MAX as u64
            || claims
                .expires_at
                .is_some_and(|end| end <= claims.issued_at || end > i64::MAX as u64)
        {
            return Err("许可证时间范围无效".into());
        }
        Ok(claims)
    }
}

fn valid_time(claims: &Claims) -> Result<(), String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "系统时间无效".to_string())?
        .as_secs();
    if now.saturating_add(300) < claims.issued_at {
        return Err("系统时间早于许可证签发时间，请校准系统时间".into());
    }
    if claims.expires_at.is_some_and(|end| now >= end) {
        return Err("许可证已到期，请联系发行人续期".into());
    }
    Ok(())
}

fn read_bounded(path: &Path) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "尚未激活，请导入本机许可证".into()
        } else {
            format!("无法读取许可证：{e}")
        }
    })?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE_SIZE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE_SIZE {
        return Err("许可证文件不能超过 64 KiB".into());
    }
    Ok(bytes)
}

pub fn license_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法读取程序路径：{e}"))?;
    Ok(exe.with_file_name(LICENSE_FILENAME))
}

pub fn user_data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
        .join(PRODUCT_ID)
}

pub fn require(state: &mut ViewerState) -> bool {
    state.license.refresh_if_due();
    if state.license.allowed() {
        return true;
    }
    let message = format!("操作需要有效授权：{}", state.license.status());
    crate::push_message(state, message);
    false
}
