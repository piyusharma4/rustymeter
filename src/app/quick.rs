//! Opens things: shortcuts, project folders, a tool in a project. And adds shortcuts from a dialog, the clipboard or a drop.

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use rustymeter::Tool;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Threading::CREATE_NEW_CONSOLE;
use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, FOS_FORCEFILESYSTEM, FOS_NODEREFERENCELINKS, FOS_PICKFOLDERS, FileOpenDialog, HDROP, IFileOpenDialog, SIGDN_FILESYSPATH, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, Result, w};

use super::accounts;

/// The pages with your usage, for the tools' web side.
pub const CLAUDE_USAGE: &str = "https://claude.ai/settings/usage";
pub const CHATGPT_USAGE: &str = "https://chatgpt.com/settings/usage";

/// Where a tool is to be had.
pub const fn home(tool: Tool) -> &'static str {
    match tool {
        Tool::Claude => "https://code.claude.com/docs/en/setup",
        Tool::Codex => "https://developers.openai.com/codex/cli",
        Tool::Copilot => "https://docs.github.com/copilot/how-tos/copilot-cli",
        Tool::Gemini => "https://geminicli.com/docs/",
        Tool::OpenCode => "https://opencode.ai/docs/",
        Tool::Cline => "https://docs.cline.bot/",
        Tool::Kilo => "https://kilo.ai/docs/",
    }
}

/// Opens a file, a folder, a program or an address with what Windows has for it. A folder opens in rustyfiles where that is your
/// file manager.
pub fn open(target: &str) {
    let folder = Path::new(target).parent().map(|p| HSTRING::from(p.as_os_str())).unwrap_or_default();
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(target), PCWSTR::null(), &folder, SW_SHOWNORMAL) };
}

/// Starts a tool in a console window of its own, in this folder or your home. One that lives in an editor has no program to start:
/// then the folder opens.
pub fn start(tool: Tool, folder: Option<&str>) {
    let Some(program) = accounts::program(tool) else { return open(folder.unwrap_or(home(tool))) };
    let folder = folder.map(Into::into).or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default();
    let _ = Command::new(program).current_dir(folder).creation_flags(CREATE_NEW_CONSOLE.0).spawn();
}

/// Windows' own dialog for a file or a folder. `None` when it was cancelled.
pub fn choose(owner: HWND, folder: bool) -> Option<String> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        // (a shortcut file itself, not what it leads to: it can carry arguments)
        let how = dialog.GetOptions().ok()? | FOS_FORCEFILESYSTEM | FOS_NODEREFERENCELINKS;
        dialog.SetOptions(if folder { how | FOS_PICKFOLDERS } else { how }).ok()?;
        dialog.Show(Some(owner)).ok()?;
        let path = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        text
    }
}

pub fn dropped(drop: HDROP) -> Vec<String> {
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, None);
        let mut all = Vec::new();
        for i in 0..count.min(20) {
            let mut path = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
            let n = DragQueryFileW(drop, i, Some(&mut path)) as usize;
            all.push(String::from_utf16_lossy(&path[..n]));
        }
        DragFinish(drop);
        all
    }
}

/// The clipboard's text, read only when you choose to add a copied link.
pub fn copied(owner: HWND) -> Option<String> {
    unsafe {
        OpenClipboard(Some(owner)).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT.0.into()).ok().and_then(|h| {
            let h = HGLOBAL(h.0);
            let at = GlobalLock(h).cast::<u16>();
            if at.is_null() {
                return None;
            }
            // (a link is not longer than this)
            let units = std::slice::from_raw_parts(at, (GlobalSize(h) / 2).min(4000));
            let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
            let text = String::from_utf16_lossy(&units[..end]);
            let _ = GlobalUnlock(h);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}

pub fn copy(owner: HWND, text: &str) -> Result<()> {
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2)?;
        let at = GlobalLock(memory).cast::<u16>();
        if !at.is_null() {
            std::ptr::copy_nonoverlapping(units.as_ptr(), at, units.len());
            let _ = GlobalUnlock(memory);
        }
        let done = OpenClipboard(Some(owner)).and_then(|()| {
            let put = EmptyClipboard().and_then(|()| SetClipboardData(CF_UNICODETEXT.0.into(), Some(HANDLE(memory.0))).map(drop));
            let _ = CloseClipboard();
            put
        });
        // (the clipboard owns the memory once it took it)
        if done.is_err() {
            let _ = GlobalFree(Some(memory));
        }
        done
    }
}
