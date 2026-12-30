use crate::{lang::Lang, paint::wide, update::VERSION};
use anyhow::{Result, ensure};
use std::{io::Cursor, ptr};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

fn documents() -> Result<Vec<(String, String)>> {
    let mut docs = vec![
        (
            format!("Cat Loader {VERSION} · MIT"),
            include_str!("../../LICENSE").into(),
        ),
        (
            "llama.cpp · CLIProxyAPI · GGUF · ANIS Trans".into(),
            include_str!("../../THIRD-PARTY-NOTICES.md").into(),
        ),
    ];
    // Only unpack the embedded texts while the window is open.
    let mut archive = zip::ZipArchive::new(Cursor::new(include_bytes!("../licenses.zip")))?;
    let rust: Vec<(String, String)> = serde_json::from_reader(archive.by_name("notices.json")?)?;
    docs.extend(rust);
    Ok(docs)
}

struct Viewer<'a> {
    lang: &'a Lang,
    docs: Vec<(String, String)>,
}

pub fn show(parent: HWND, lang: &Lang) -> Result<()> {
    let viewer = Viewer {
        lang,
        docs: documents()?,
    };
    // SAFETY: the modal dialog and its callback end before the borrowed viewer is dropped.
    let result = unsafe {
        if parent.is_null() {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        DialogBoxParamW(
            GetModuleHandleW(ptr::null()),
            ptr::without_provenance(303),
            parent,
            Some(dialog),
            (&raw const viewer) as LPARAM,
        )
    };
    ensure!(result > 0, "license dialog");
    Ok(())
}

unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    // SAFETY: WM_INITDIALOG receives the immutable viewer from show. The controls copy
    // strings during these synchronous calls. The combo box stores no external pointers.
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
        }
        let view = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Viewer<'_>;
        let Some(view) = view.as_ref() else { return 0 };
        let id = (wp & 0xffff) as i32;
        if msg == WM_CLOSE || msg == WM_COMMAND && matches!(id, IDCANCEL | IDOK) {
            EndDialog(hwnd, 1);
            return 1;
        }
        if msg == WM_INITDIALOG {
            let title = format!("Cat Loader · {}", view.lang.t("source.license"));
            SetWindowTextW(hwnd, wide(&title).as_ptr());
            SetDlgItemTextW(hwnd, IDCANCEL, wide(view.lang.t("close")).as_ptr());
            for (name, _) in &view.docs {
                let text = wide(name);
                if SendDlgItemMessageW(hwnd, 10, CB_ADDSTRING, 0, text.as_ptr() as LPARAM) < 0 {
                    EndDialog(hwnd, 0);
                    return 1;
                }
            }
            SendDlgItemMessageW(hwnd, 10, CB_SETCURSEL, 0, 0);
        } else if !(msg == WM_COMMAND && id == 10 && (wp >> 16) == CBN_SELCHANGE as usize) {
            return 0;
        }
        let index = SendDlgItemMessageW(hwnd, 10, CB_GETCURSEL, 0, 0) as usize;
        if let Some((_, text)) = view.docs.get(index) {
            let text = wide(&text.replace("\r\n", "\n").replace('\n', "\r\n"));
            if SetDlgItemTextW(hwnd, 11, text.as_ptr()) == 0 {
                EndDialog(hwnd, 0);
            }
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_notices_cover_the_launcher_engines_and_rust() -> Result<()> {
        let docs = documents()?;
        assert!(docs[0].1.contains("Copyright (c) 2026 Drugged Cat"));
        for name in ["llama.cpp", "CLIProxyAPI", "ANIS Trans", "Built with PLaMo"] {
            assert!(docs[1].1.contains(name), "{name}");
        }
        assert!(
            docs[2]
                .1
                .contains("Copyright notices for The Rust Standard Library")
        );
        for name in [
            "windows-sys",
            "serde_json",
            "aws-lc-sys",
            "webpki-roots",
            "zip",
        ] {
            assert!(
                docs.iter()
                    .any(|(id, _)| id.starts_with(&format!("{name} v")))
            );
        }
        for (id, text) in docs {
            assert!(!text.contains('\0') && text.len() > 300, "{id}");
        }
        Ok(())
    }
}
