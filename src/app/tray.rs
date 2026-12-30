//! The icon in the tray, there only while the Dock has no room for the capsule (or there is no Dock).

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_NONE, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW};
use windows::Win32::UI::WindowsAndMessaging::HICON;

/// The window's message for a click on the icon.
pub const WM_TRAY: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 4;

pub struct Tray {
    window: HWND,
    icon: HICON,
    /// The text of the icon that is there.
    shown: Option<String>,
    /// The hint is given once in a run.
    told: bool,
}

impl Tray {
    pub fn new(window: HWND, icon: HICON) -> Tray {
        Tray { window, icon, shown: None, told: false }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.window, uID: 1, ..Default::default() }
    }

    /// `hint` is a notification for the first time it comes.
    pub fn show(&mut self, tip: &str, hint: Option<(&str, &str)>) {
        if self.shown.as_deref() == Some(tip) {
            return;
        }
        let mut d = self.data();
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        d.uCallbackMessage = WM_TRAY;
        d.hIcon = self.icon;
        put(&mut d.szTip, tip);
        if let Some((title, text)) = hint.filter(|_| !self.told) {
            self.told = true;
            d.uFlags |= NIF_INFO;
            d.dwInfoFlags = NIIF_NONE;
            put(&mut d.szInfoTitle, title);
            put(&mut d.szInfo, text);
        }
        let how = if self.shown.is_some() { NIM_MODIFY } else { NIM_ADD };
        if unsafe { Shell_NotifyIconW(how, &d) }.as_bool() {
            self.shown = Some(tip.into());
        }
    }

    pub fn hide(&mut self) {
        if self.shown.take().is_some() {
            let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &self.data()) };
        }
    }

    /// The taskbar was made anew and has lost its icons.
    pub fn lost(&mut self) {
        self.shown = None;
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.hide();
    }
}

/// Text into one of Windows' fixed fields, cut between two characters where it is too long.
fn put(field: &mut [u16], text: &str) {
    let mut at = 0;
    for c in text.chars() {
        let mut two = [0; 2];
        let units = c.encode_utf16(&mut two);
        if at + units.len() >= field.len() {
            break;
        }
        field[at..at + units.len()].copy_from_slice(units);
        at += units.len();
    }
    field[at..].fill(0);
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_long_text_is_cut_between_characters_and_ends_with_a_zero() {
        let mut f = [7u16; 5];
        super::put(&mut f, "abc😀");
        assert_eq!(f, [97, 98, 99, 0, 0]);
        super::put(&mut f, "ab😀d");
        assert_eq!((f[1], f[4]), (98, 0));
    }
}
