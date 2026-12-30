// Native modal controls retain Windows keyboard navigation, clipboard and IME support.
use crate::{
    account::{Query, Session},
    hub::{self, Remote},
    lang::Lang,
    paint::wide,
    platform,
};
use anyhow::{Result, ensure};
use std::{
    cell::RefCell,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::EnableWindow, WindowsAndMessaging::*},
};
enum Reply {
    Files(Vec<Remote>),
    Selected(Remote),
    Report(String),
}
struct Dialog {
    l: Lang,
    session: Option<Session>,
    mode: Query,
    pending: Option<Receiver<Result<Reply>>>,
    files: Vec<Remote>,
    selection: Option<Remote>,
}
pub fn repository(hwnd: HWND, l: &Lang) -> Result<Option<Remote>> {
    show(hwnd, l, None, Query::Models)
}
pub fn chat(hwnd: HWND, l: &Lang, session: &Session, usage: bool) -> Result<()> {
    show(
        hwnd,
        l,
        Some(session.clone()),
        if usage { Query::Usage } else { Query::Models },
    )?;
    Ok(())
}
fn show(parent: HWND, l: &Lang, session: Option<Session>, mode: Query) -> Result<Option<Remote>> {
    let resource = if session.is_some() { 302 } else { 301 };
    let mut state = RefCell::new(Dialog {
        l: l.clone(),
        session,
        mode,
        pending: None,
        files: Vec::new(),
        selection: None,
    });
    // SAFETY: the modal call keeps the cell alive until after WM_NCDESTROY. The IDs are in dialogs.rc.
    let status = unsafe {
        DialogBoxParamW(
            GetModuleHandleW(std::ptr::null()),
            std::ptr::without_provenance(resource),
            parent,
            Some(proc),
            (&raw mut state) as isize,
        )
    };
    ensure!(status != -1, "dialog");
    Ok(state.into_inner().selection)
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    // SAFETY: each modal window owns the passed cell for its lifetime. Ignore nested control notifications.
    unsafe {
        if msg == WM_INITDIALOG {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<Dialog>;
        if let Some(cell) = ptr.as_ref()
            && let Ok(mut d) = cell.try_borrow_mut()
        {
            return d.message(hwnd, msg, wp) as isize;
        }
    }
    0
}
fn text(hwnd: HWND, id: i32, value: &str) {
    // SAFETY: SetDlgItemTextW copies the temporary UTF-16 buffer.
    unsafe {
        SetDlgItemTextW(hwnd, id, wide(value).as_ptr());
    }
}
fn enable(hwnd: HWND, id: i32, enabled: bool) {
    // SAFETY: the dialog owns these controls.
    unsafe {
        EnableWindow(GetDlgItem(hwnd, id), enabled.into());
    }
}
impl Dialog {
    fn start(
        &mut self,
        h: HWND,
        progress: &str,
        work: impl FnOnce() -> Result<Reply> + Send + 'static,
    ) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        text(h, 13, self.l.t(progress));
        enable(h, 12, false);
        if self.session.is_some() {
            enable(h, 15, false)
        } else {
            enable(h, 11, false);
            enable(h, 1, false);
            enable(h, 14, false)
        }
        thread::spawn(move || {
            let _ = tx.send(work());
        });
        // SAFETY: dialog-owned timer has no external callback.
        unsafe {
            SetTimer(h, 1, 90, None);
        }
    }
    fn query(&mut self, h: HWND, op: Query) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let l = self.l.clone();
        let title = match op {
            Query::Test => "account.testingRequest",
            Query::Usage => "account.usageLoading",
            Query::Models => "account.checkingModels",
        };
        self.start(h, title, move || session.query(op, &l).map(Reply::Report))
    }
    fn message(&mut self, h: HWND, msg: u32, wp: usize) -> bool {
        let chat = self.session.is_some();
        let id = wp & 65535;
        let event = wp >> 16;
        // SAFETY: h is the active dialog, control IDs come from the matching resource.
        // Buffers for messages are sized in UTF-16 units and borrowed only synchronously.
        unsafe {
            match msg {
                WM_INITDIALOG => {
                    if chat {
                        let usage = self.mode == Query::Usage;
                        SetWindowTextW(
                            h,
                            wide(self.l.t(if usage {
                                "account.usageHeading"
                            } else {
                                "account.details"
                            }))
                            .as_ptr(),
                        );
                        text(
                            h,
                            10,
                            self.l.t(if usage {
                                "account.usageHint"
                            } else {
                                "account.diagnosticsHint"
                            }),
                        );
                        text(
                            h,
                            12,
                            self.l.t(if usage {
                                "account.usage"
                            } else {
                                "account.refresh"
                            }),
                        );
                        text(h, 2, self.l.t("close"));
                        if usage {
                            ShowWindow(GetDlgItem(h, 15), SW_HIDE);
                        } else {
                            text(h, 15, self.l.t("account.test"))
                        }
                        self.query(h, self.mode);
                    } else {
                        text(h, 10, self.l.t("library.hfHint"));
                        text(h, 12, self.l.t("library.findFiles"));
                        text(h, 13, self.l.t("library.downloadFile"));
                        text(h, 1, self.l.t("library.register"));
                        text(h, 2, self.l.t("preset.cancel"));
                        enable(h, 1, false);
                    }
                }
                WM_CLOSE => {
                    EndDialog(h, 0);
                }
                WM_COMMAND if id == 2 => {
                    EndDialog(h, 0);
                }
                WM_COMMAND if self.pending.is_some() => return false,
                WM_COMMAND if chat && id == 12 => self.query(h, self.mode),
                WM_COMMAND if chat && id == 15 && self.mode == Query::Models => {
                    if platform::confirm(h, self.l.t("account.test"), self.l.t("account.testHint"))
                    {
                        self.query(h, Query::Test)
                    }
                }
                WM_COMMAND if !chat && (id == 12 || id == 11 && event == EN_CHANGE as usize) => {
                    self.files.clear();
                    SendDlgItemMessageW(h, 14, LB_RESETCONTENT, 0, 0);
                    enable(h, 1, false);
                    text(h, 13, self.l.t("library.downloadFile"));
                    if id == 12 {
                        let mut buf = [0; 1024];
                        let len = GetDlgItemTextW(h, 11, buf.as_mut_ptr(), buf.len() as i32);
                        let value = String::from_utf16_lossy(&buf[..len as usize]);
                        self.start(h, "library.finding", move || {
                            hub::files(&value).map(Reply::Files)
                        });
                    }
                }
                WM_COMMAND if !chat && (id == 1 || id == 14 && event == LBN_DBLCLK as usize) => {
                    let idx = SendDlgItemMessageW(h, 14, LB_GETCURSEL, 0, 0) as usize;
                    if let Some(file) = self.files.get(idx).cloned() {
                        self.start(h, "library.inspecting", move || {
                            file.inspect()?;
                            Ok(Reply::Selected(file))
                        });
                    }
                }
                WM_TIMER if wp == 1 => {
                    let Some(rx) = &self.pending else {
                        return false;
                    };
                    let result = match rx.try_recv() {
                        Ok(r) => r,
                        Err(TryRecvError::Empty) => return true,
                        Err(_) => Err(anyhow::anyhow!("status.taskFailedTitle")),
                    };
                    KillTimer(h, 1);
                    self.pending = None;
                    enable(h, 12, true);
                    if chat {
                        enable(h, 15, true)
                    } else {
                        enable(h, 11, true);
                        enable(h, 14, true)
                    }
                    match result {
                        Ok(Reply::Selected(file)) => {
                            self.selection = Some(file);
                            EndDialog(h, 1);
                            return true;
                        }
                        Ok(Reply::Report(s)) => text(h, 13, &s),
                        Ok(Reply::Files(rows)) => {
                            self.files = rows;
                            text(h, 13, self.l.t("library.downloadFile"));
                            let mut extent = 0;
                            for file in &self.files {
                                let label = wide(&file.label());
                                extent = extent.max(label.len() * 12);
                                SendDlgItemMessageW(
                                    h,
                                    14,
                                    LB_ADDSTRING,
                                    0,
                                    label.as_ptr() as isize,
                                );
                            }
                            SendDlgItemMessageW(h, 14, LB_SETHORIZONTALEXTENT, extent, 0);
                            SendDlgItemMessageW(h, 14, LB_SETCURSEL, 0, 0);
                        }
                        Err(e) => {
                            let key = e.to_string();
                            let message = if self.l.t(&key) != "—" {
                                self.l.tip(&key, crate::engine::DEFAULT_GPT)
                            } else {
                                self.l
                                    .t(if chat {
                                        "account.failed"
                                    } else {
                                        "engine.library.hfMetadata"
                                    })
                                    .into()
                            };
                            text(h, 13, &message);
                        }
                    }
                    if !chat {
                        enable(h, 1, !self.files.is_empty())
                    }
                }
                _ => return false,
            }
        }
        true
    }
}
