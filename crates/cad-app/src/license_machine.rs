//! Stable, local-only machine binding. Raw identifiers are never written into requests.
use sha2::{Digest, Sha256};

pub struct Machine {
    pub code: String,
    pub source: &'static str,
}

pub fn identify() -> Result<Machine, String> {
    let (source, identifier) = identifier()?;
    let mut hash = Sha256::new();
    hash.update(b"CADCAM-Rust/machine/v1\0");
    hash.update(source.as_bytes());
    hash.update(b"\0");
    hash.update(identifier);
    Ok(Machine {
        code: format!("{:x}", hash.finalize()),
        source,
    })
}

#[cfg(windows)]
fn identifier() -> Result<(&'static str, Vec<u8>), String> {
    use windows_sys::{
        core::w,
        Win32::System::{
            Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY},
            SystemInformation::GetSystemFirmwareTable,
        },
    };
    // The API accepts the numeric C multi-character constant 'RSMB'.
    let provider = u32::from_be_bytes(*b"RSMB");
    let size = unsafe { GetSystemFirmwareTable(provider, 0, std::ptr::null_mut(), 0) };
    if (8..=1024 * 1024).contains(&size) {
        let mut bytes = vec![0u8; size as usize];
        let read = unsafe { GetSystemFirmwareTable(provider, 0, bytes.as_mut_ptr(), size) };
        if read == size {
            let declared = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
            let end = bytes.len().min(8usize.saturating_add(declared));
            let mut offset = 8;
            while offset + 4 <= end {
                let kind = bytes[offset];
                let length = bytes[offset + 1] as usize;
                if length < 4 || offset + length > end {
                    break;
                }
                if kind == 1 && length >= 24 {
                    let uuid = &bytes[offset + 8..offset + 24];
                    if !uuid.iter().all(|b| *b == 0) && !uuid.iter().all(|b| *b == 255) {
                        return Ok(("smbios-uuid-v1", uuid.to_vec()));
                    }
                }
                if kind == 127 {
                    break;
                }
                offset += length;
                let Some(strings_end) = bytes[offset..end].windows(2).position(|p| p == [0, 0])
                else {
                    break;
                };
                offset += strings_end + 2;
            }
        }
    }
    // OS identity is only a fallback when firmware does not expose a usable UUID.
    let mut value = [0u16; 128];
    let mut size = std::mem::size_of_val(&value) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Cryptography"),
            w!("MachineGuid"),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            std::ptr::null_mut(),
            value.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if result == 0 {
        let text = String::from_utf16_lossy(&value)
            .trim_matches('\0')
            .trim()
            .to_ascii_lowercase();
        let hex: String = text.chars().filter(|c| *c != '-').collect();
        if hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit()) && hex != "0".repeat(32) {
            return Ok(("windows-machineguid-v1", text.into_bytes()));
        }
    }
    Err("无法读取稳定机器标识，请检查固件/系统权限；不会使用随机机器码代替".into())
}

#[cfg(not(windows))]
fn identifier() -> Result<(&'static str, Vec<u8>), String> {
    Err("当前离线授权仅支持 Windows".into())
}
