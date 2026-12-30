//! Start with Windows: one value in the registry, there only when the user turned it on. `--uninstall` takes it away.

use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("rustymeter");

pub fn is_on() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, None, None, None) }.is_ok()
}

pub fn set(on: bool) -> Result<()> {
    unsafe {
        if !on {
            let gone = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
            return if gone == ERROR_FILE_NOT_FOUND { Ok(()) } else { gone.ok() };
        }
        let line = HSTRING::from(format!("\"{}\" --autostart", std::env::current_exe()?.display()));
        let bytes = (line.len() as u32 + 1) * 2;
        RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(line.as_ptr().cast()), bytes).ok()
    }
}
