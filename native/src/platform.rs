use crate::paint::wide;
use anyhow::{Result, ensure};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{DataExchange::*, Memory::*, Registry::*},
    UI::{Controls::Dialogs::*, Shell::*, WindowsAndMessaging::*},
};

pub fn menu(
    hwnd: HWND,
    x: i32,
    y: i32,
    labels: &[String],
    selected: Option<usize>,
    right_align: bool,
) -> Option<usize> {
    // SAFETY: TrackPopupMenu runs on its owner thread, strings are copied by AppendMenuW and menu lifetime spans the call.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        for (i, s) in labels.iter().enumerate() {
            let style = if selected == Some(i) {
                MF_CHECKED
            } else {
                MF_STRING
            };
            AppendMenuW(menu, style, i + 1, wide(&s.replace('&', "&&")).as_ptr());
        }
        SetForegroundWindow(hwnd);
        let n = TrackPopupMenu(
            menu,
            TPM_RETURNCMD
                | TPM_NONOTIFY
                | TPM_RIGHTBUTTON
                | if right_align {
                    TPM_RIGHTALIGN
                } else {
                    TPM_LEFTALIGN
                },
            x,
            y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        (n as usize).checked_sub(1).filter(|i| *i < labels.len())
    }
}
pub fn pick(hwnd: HWND) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    let filter = wide("GGUF (*.gguf)\0*.gguf\0");
    let mut options = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
        ..Default::default()
    };
    // SAFETY: both filter and writable path buffer live until the Windows dialog returns.
    if unsafe { GetOpenFileNameW(&mut options) } == 0 {
        return None;
    }
    Some(OsString::from_wide(&buf[..buf.iter().position(|c| *c == 0)?]).into())
}
pub fn copy(hwnd: HWND, text: &str) -> Result<()> {
    let buf = wide(text);
    // SAFETY: allocate a movable block of the exact byte length. Ownership transfers only after SetClipboardData succeeds.
    unsafe {
        ensure!(OpenClipboard(hwnd) != 0, "clipboard busy");
        let mem = GlobalAlloc(GMEM_MOVEABLE, buf.len() * 2);
        if mem.is_null() {
            CloseClipboard();
            anyhow::bail!("clipboard allocation")
        }
        let ptr = GlobalLock(mem);
        let mut ok = false;
        if !ptr.is_null() {
            ptr.cast::<u16>()
                .copy_from_nonoverlapping(buf.as_ptr(), buf.len());
            GlobalUnlock(mem);
            ok = EmptyClipboard() != 0 && !SetClipboardData(13, mem).is_null();
        }
        if !ok {
            GlobalFree(mem);
        }
        CloseClipboard();
        ensure!(ok, "clipboard write");
    }
    Ok(())
}
pub fn open(hwnd: HWND, path: &str) -> Result<()> {
    ensure!(
        path.starts_with("https://")
            || path == "http://127.0.0.1:8080/"
            || std::path::Path::new(path).is_dir(),
        "invalid link"
    );
    // SAFETY: only the selected folder or trusted link is passed to ShellExecute; no command-line interpolation.
    let result = unsafe {
        ShellExecuteW(
            hwnd,
            wide("open").as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    ensure!((result as isize) > 32, "open failed");
    Ok(())
}
pub fn confirm(hwnd: HWND, title: &str, text: &str) -> bool {
    // SAFETY: the dialog borrows null-terminated strings synchronously.
    unsafe {
        MessageBoxW(
            hwnd,
            wide(text).as_ptr(),
            wide(title).as_ptr(),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        ) == IDYES
    }
}
pub fn fail(text: &str) {
    // SAFETY: the dialog borrows null-terminated strings synchronously.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(text).as_ptr(),
            wide("Cat Loader").as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
pub fn tray(hwnd: HWND, icon: HICON, action: u32, message: u32) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: message,
        hIcon: icon,
        ..Default::default()
    };
    let tip = wide("Cat Loader");
    data.szTip[..tip.len()].copy_from_slice(&tip);
    // SAFETY: the icon is a shared resource and the struct has the SDK size.
    unsafe { Shell_NotifyIconW(action, &data) != 0 }
}
const START: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub fn startup(set: Option<bool>) -> Result<bool> {
    let path = wide(START);
    let name = wide("Cat Loader Rust");
    // SAFETY: the registry entry belongs to this application and all buffers include the UTF-16 terminator.
    unsafe {
        let key = HKEY_CURRENT_USER;
        if let Some(enabled) = set {
            let code = if enabled {
                let value = wide(&format!(
                    "\"{}\" --start-in-tray",
                    std::env::current_exe()?.display()
                ));
                RegSetKeyValueW(
                    key,
                    path.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    value.as_ptr().cast(),
                    (value.len() * 2) as u32,
                )
            } else {
                RegDeleteKeyValueW(key, path.as_ptr(), name.as_ptr())
            };
            ensure!(
                code == ERROR_SUCCESS || (!enabled && code == ERROR_FILE_NOT_FOUND),
                "Windows startup"
            );
        }
        let mut len = 0;
        Ok(RegGetValueW(
            key,
            path.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut len,
        ) == ERROR_SUCCESS
            && len > 2)
    }
}

pub fn folder(hwnd: HWND, title: &str) -> Result<Option<PathBuf>> {
    use windows::{
        Win32::{Foundation::HWND as Owner, System::Com::*, UI::Shell::*},
        core::HSTRING,
    };
    // SAFETY: initialize the apartment on the calling thread. Release all COM objects and the
    // allocated display name before leaving it, including on cancel or failure.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| -> Result<Option<PathBuf>> {
            let picker: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            picker.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)?;
            picker.SetTitle(&HSTRING::from(title))?;
            if let Err(e) = picker.Show(Some(Owner(hwnd))) {
                if e.code().0 as u32 == 0x800704c7 {
                    return Ok(None);
                }
                return Err(e.into());
            }
            let raw = picker.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = PathBuf::from(OsString::from_wide(raw.as_wide()));
            CoTaskMemFree(Some(raw.0.cast()));
            Ok(Some(path))
        })();
        CoUninitialize();
        result
    }
}
pub fn recycle(hwnd: HWND, files: &[PathBuf]) -> Result<bool> {
    use windows::{
        Win32::{Foundation::HWND as Owner, System::Com::*, UI::Shell::*},
        core::HSTRING,
    };
    ensure!(
        !files.is_empty() && files.iter().all(|f| crate::catalog::regular_file(f)),
        "invalid file"
    );
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: created only after successful initialization on this same thread.
            unsafe { CoUninitialize() }
        }
    }
    // SAFETY: the modal file operation runs on its owner's UI thread. Interface references and all
    // input paths remain live through the synchronous operation. Never suppress permanent-delete warnings.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
        op.SetOwnerWindow(Owner(hwnd))?;
        op.SetOperationFlags(
            FOFX_RECYCLEONDELETE
                | FOFX_ADDUNDORECORD
                | FOF_WANTNUKEWARNING
                | FOF_NORECURSION
                | FOF_NO_CONNECTED_ELEMENTS,
        )?;
        for path in files {
            let item: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
            op.DeleteItem(&item, None)?;
        }
        op.PerformOperations()?;
        Ok(!op.GetAnyOperationsAborted()?.as_bool()
            && files.iter().all(|p| matches!(p.try_exists(), Ok(false))))
    }
}
