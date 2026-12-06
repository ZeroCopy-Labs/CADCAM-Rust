#![cfg_attr(windows, windows_subsystem = "windows")]

#[path = "../../../crates/cad-app/src/license_machine.rs"]
mod license_machine;

#[cfg(windows)]
fn main() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONINFORMATION, MB_YESNO};

    match license_machine::identify() {
        Ok(machine) => {
            let prompt = format!("本机机器码\n{}\n\n是否复制到剪贴板？", machine.code);
            if message(&prompt, MB_YESNO | MB_ICONINFORMATION) == IDYES {
                if copy_code(&machine.code) {
                    message("已复制机器码。请将它粘贴并发送给发行方。", MB_ICONINFORMATION);
                } else {
                    message("剪贴板暂不可用，请关闭占用剪贴板的程序后重试。", 0);
                }
            }
            let _ = machine.source;
        }
        Err(error) => {
            message(&error, 0);
        }
    }
}

#[cfg(windows)]
fn message(text: &str, flags: u32) -> i32 {
    use std::ptr::null_mut;
    use windows_sys::{core::w, Win32::UI::WindowsAndMessaging::MessageBoxW};

    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe { MessageBoxW(null_mut(), text.as_ptr(), w!("CAD/CAM 机器码工具"), flags) }
}

#[cfg(windows)]
fn copy_code(code: &str) -> bool {
    use std::ptr::null_mut;
    use windows_sys::{
        core::w,
        Win32::{
            Foundation::GlobalFree,
            System::{
                DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
                Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
            },
            UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow},
        },
    };
    const CF_UNICODETEXT: u32 = 13;
    let text: Vec<u16> = code.encode_utf16().chain([0]).collect();
    unsafe {
        let owner = CreateWindowExW(0, w!("STATIC"), w!(""), 0, 0, 0, 0, 0,
            null_mut(), null_mut(), null_mut(), null_mut());
        if owner.is_null() {
            return false;
        }
        let mut copied = false;
        if OpenClipboard(owner) != 0 {
            let memory = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(text.as_slice()));
            if !memory.is_null() {
                let dest = GlobalLock(memory).cast::<u16>();
                if !dest.is_null() {
                    std::ptr::copy_nonoverlapping(text.as_ptr(), dest, text.len());
                    GlobalUnlock(memory);
                    copied = EmptyClipboard() != 0
                        && !SetClipboardData(CF_UNICODETEXT, memory).is_null();
                }
                if !copied {
                    GlobalFree(memory);
                }
            }
            CloseClipboard();
        }
        DestroyWindow(owner);
        copied
    }
}

#[cfg(not(windows))]
fn main() {
    match license_machine::identify() {
        Ok(machine) => println!("{} ({})", machine.code, machine.source),
        Err(error) => eprintln!("{error}"),
    }
}
