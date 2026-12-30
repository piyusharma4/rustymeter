//! A stand-in for the rustyfiles Dock, to try the capsule on a computer without rustyfiles: three rounded islands along the bottom of
//! the main monitor, the right one with a clock. The capsule only looks at windows of `rustyfiles.exe`, so copy the built program to
//! that name first:
//!
//! ```powershell
//! cargo build --example fake_dock
//! copy target\debug\examples\fake_dock.exe target\debug\examples\rustyfiles.exe
//! target\debug\examples\rustyfiles.exe
//! ```
//!
//! `--hide-after SECONDS` hides the islands after a while and `--top` puts them at the top edge. `--neighbour` shows another add-on's
//! capsule instead of the islands: run it as `fake_dock.exe` beside the first one.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                WM_TIMER => {
                    let _ = ShowWindow(h, SW_HIDE);
                    let _ = KillTimer(Some(h), 1);
                }
                WM_PAINT => {
                    let mut p = PAINTSTRUCT::default();
                    let dc = BeginPaint(h, &mut p);
                    let mut text = [0u16; 32];
                    let n = GetWindowTextW(h, &mut text) as usize;
                    let mut area = RECT::default();
                    let _ = GetClientRect(h, &mut area);
                    SetBkMode(dc, TRANSPARENT);
                    SetTextColor(dc, COLORREF(0xF0F0F0));
                    DrawTextW(dc, &mut text[..n], &mut area, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                    let _ = EndPaint(h, &p);
                }
                WM_DESTROY => PostQuitMessage(0),
                _ => return DefWindowProcW(h, msg, wp, lp),
            }
        }
        LRESULT(0)
    }

    let args: Vec<String> = std::env::args().collect();
    let hide = args.iter().position(|a| a == "--hide-after").and_then(|i| args.get(i + 1)?.parse::<u32>().ok());
    let at_top = args.iter().any(|a| a == "--top");
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let brush = CreateSolidBrush(COLORREF(0x1E1C1C));
        for class in [w!("GPUI::Window"), w!("fake.Neighbour")] {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: class, hbrBackground: brush, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
        }
        let (width, height) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let top = if at_top { 3 } else { height - 51 };
        let mut islands = vec![(w!("GPUI::Window"), w!("Start"), 10, 160), (w!("GPUI::Window"), w!("app icons"), width / 2 - 215, 430), (w!("GPUI::Window"), w!("12:30   Wed 30 Dec"), width - 252, 242)];
        if args.iter().any(|a| a == "--neighbour") {
            islands = vec![(w!("fake.Neighbour"), w!("another add-on"), width - 252 - 8 - 200, 200)];
        }
        for (class, title, left, wide) in islands {
            let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, class, title, WS_POPUP, left, top, wide, 48, None, None, Some(instance), None)?;
            SetWindowRgn(h, Some(CreateRoundRectRgn(0, 0, wide + 1, 49, 48, 48)), true);
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            if let Some(seconds) = hide {
                SetTimer(Some(h), 1, seconds * 1000, None);
            }
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
