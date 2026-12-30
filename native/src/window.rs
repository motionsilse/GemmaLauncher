use crate::{
    engine::DEFAULT_GPT,
    lang::{Lang, NAMES},
    paint::{Paint, wide},
    platform,
    state::{Action as A, Page, State, Update},
    ui,
};
use anyhow::{Result, ensure};
use std::{
    cell::RefCell,
    fs,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{
        Controls::{WM_MOUSEHOVER, WM_MOUSELEAVE},
        HiDpi::*,
        Input::KeyboardAndMouse::*,
        Shell::{NIM_ADD, NIM_DELETE},
        WindowsAndMessaging::*,
    },
};

const TRAY: u32 = WM_APP + 1;
const RESTORE: u32 = WM_APP + 2;
const TICK: usize = 1;
const HOURLY: usize = 2;
const CHECK: usize = 3;
struct Window {
    v: State,
    hwnd: HWND,
    icon: HICON,
    tray: bool,
    canvas: Option<Paint>,
    scale: f32,
    dirty: bool,
    taskbar_created: u32,
}
thread_local! {static WINDOW:RefCell<Option<Window>>=const{RefCell::new(None)};}
impl Window {
    fn refresh(&mut self) {
        self.dirty = true;
        // SAFETY: only called for the owner HWND during message dispatch.
        unsafe {
            InvalidateRect(self.hwnd, null(), 0);
            if self.v.busy()
                || self.v.checks.active()
                || self.v.update.active()
                || self.v.toast.as_ref().is_some_and(|v| !v.2)
            {
                SetTimer(self.hwnd, TICK, 120, None);
            } else {
                KillTimer(self.hwnd, TICK);
            }
            if self.v.quit && !self.v.busy() {
                PostQuitMessage(0)
            }
        }
    }
    fn draw(&mut self) -> Result<()> {
        let mut rc = RECT::default();
        // SAFETY: rc is a writable output rectangle for the window.
        unsafe {
            GetClientRect(self.hwnd, &mut rc);
        }
        if rc.right < 1 || rc.bottom < 1 {
            return Ok(());
        }
        // SAFETY: query the window's current display scale. Fit the minimum layout on small work areas.
        let dpi = unsafe { GetDpiForWindow(self.hwnd) } as f32 / 96.;
        self.scale = dpi
            .min(rc.right as f32 / 870.)
            .min(rc.bottom as f32 / 640.)
            .max(0.5);
        if self
            .canvas
            .as_ref()
            .is_none_or(|p| p.dims() != (rc.right, rc.bottom))
        {
            self.canvas = Some(Paint::new(rc.right, rc.bottom, self.scale)?);
            self.dirty = true;
        }
        if let Some(p) = &self.canvas {
            if self.dirty {
                ui::render(&mut self.v, p);
                self.dirty = false
            }
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: matched BeginPaint / EndPaint for the same live window.
            unsafe {
                let dc = BeginPaint(self.hwnd, &mut ps);
                p.show(dc);
                EndPaint(self.hwnd, &ps);
            }
        }
        Ok(())
    }
    fn show(&mut self) {
        // SAFETY: self.hwnd is the current UI window.
        unsafe {
            ShowWindow(self.hwnd, SW_RESTORE);
            ShowWindow(self.hwnd, SW_SHOW);
            SetForegroundWindow(self.hwnd);
        }
        self.v.refresh();
        self.refresh();
    }
    fn hide(&mut self) {
        // SAFETY: hiding an owned window does not destroy it.
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
        self.canvas = None;
        self.v.focus = None;
        self.v.hover = None;
        self.v.tooltip = None;
    }
    fn select(&self, a: A, items: &[String], initial: usize) -> Option<usize> {
        let r = self.v.hits.iter().find(|v| v.1 == a)?.0;
        let right_align = a == A::HeaderLanguage;
        let anchor = if right_align { r.0 + r.2 } else { r.0 };
        let mut pt = POINT {
            x: (anchor as f32 * self.scale) as i32,
            y: ((r.1 + r.3) as f32 * self.scale) as i32,
        };
        // SAFETY: convert this window's logical anchor point to desktop pixels.
        unsafe {
            ClientToScreen(self.hwnd, &mut pt);
        }
        platform::menu(self.hwnd, pt.x, pt.y, items, Some(initial), right_align)
    }
    fn files(&mut self) -> Result<()> {
        let v = &self.v;
        let m = v.m();
        let l = &v.l;
        let managed = v.dirs.managed_files(m);
        let mut items = Vec::new();
        if !v.local.busy() && !v.dirs.ready(m, &v.prefs.options(m)) && m.path.is_none() {
            items.push((A::Download, l.t("onlyDownload").to_owned(), None));
        }
        let mut seen = Vec::new();
        if m.anis() && !v.local.busy() {
            items.push((A::AnisFolder, l.t("picker.modelFolder").to_owned(), None));
        }
        for (i, artifact) in m.artifacts.iter().enumerate() {
            let found = v.dirs.locate(m, artifact).or_else(|| {
                managed
                    .iter()
                    .find(|p| p.file_stem() == std::path::Path::new(&artifact.filename).file_stem())
                    .cloned()
            });
            if let Some(path) = found
                && let Some(parent) = path.parent()
                && !seen.contains(&parent.to_owned())
            {
                seen.push(parent.to_owned());
                let mut label = l.t("files.folder").to_owned();
                if !managed.contains(&path) && m.path.is_none() {
                    label.push_str(&format!("  ({})", l.t("external")));
                }
                if i > 0 {
                    label.push_str("  ·  MTP")
                }
                items.push((A::Folder, label, Some(parent.to_owned())));
            }
        }
        if m.path.is_none() {
            items.push((A::Source, l.t("files.info").to_owned(), None));
            items.push((A::License, l.t("source.license").to_owned(), None));
        }
        if !v.local.busy() {
            if m.path.is_some() || (m.id.starts_with("hf-") && managed.is_empty()) {
                items.push((A::Unlink, l.t("library.remove").to_owned(), None));
            }
            if !managed.is_empty() {
                items.push((A::Delete, l.t("model.deleteFiles").to_owned(), None));
            }
        }
        if items.is_empty() {
            self.v.notify("library.checkFiles", true);
            return Ok(());
        }
        let labels: Vec<_> = items.iter().map(|x| x.1.clone()).collect();
        let Some(index) = self.select(A::Files, &labels, usize::MAX) else {
            return Ok(());
        };
        let (action, title, dir) = &items[index];
        match action {
            A::Folder => {
                if let Some(dir) = dir {
                    platform::open(self.hwnd, &dir.to_string_lossy())?
                }
            }
            A::Delete => {
                ensure!(!v.local.busy() && !managed.is_empty(), "busy");
                let paths = managed
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join("\n");
                let prompt = format!("{}\n\n{}\n\n{}", m.display_name, l.t("recycle"), paths);
                if platform::confirm(self.hwnd, title, &prompt) {
                    ensure!(managed == v.dirs.managed_files(m), "files changed");
                    let result = platform::recycle(self.hwnd, &managed);
                    self.v.refresh();
                    if result? {
                        self.v.notify("model.filesDeleted", false)
                    }
                }
            }
            A::Unlink => {
                if platform::confirm(
                    self.hwnd,
                    title,
                    &format!("{}\n\n{}", m.display_name, l.t("library.mineHint")),
                ) {
                    self.v.change(A::Unlink, 0)?;
                }
            }
            _ => self.action(*action)?,
        }
        Ok(())
    }
    fn action(&mut self, a: A) -> Result<()> {
        if self.v.local.busy() && matches!(a, A::Mtp | A::Context) {
            return Ok(());
        }
        let v = &self.v;
        let l = &v.l;
        let m = v.m();
        let opt = v.prefs.options(m);
        let mut value = 0;
        let choices = match a {
            A::HeaderLanguage | A::Language => Some((
                std::iter::once(l.t("language.auto"))
                    .chain(NAMES)
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
                l.menu_index(),
            )),
            A::Context => Some((
                m.profile
                    .context_sizes
                    .iter()
                    .map(|&s| v.context_label(s))
                    .collect(),
                m.profile
                    .context_sizes
                    .iter()
                    .position(|&s| s == opt.context(m))
                    .unwrap_or(0),
            )),
            A::Mtp => Some((vec![l.t("mtpOn").into(), "OFF".into()], opt.no_mtp as usize)),
            _ => None,
        };
        if let Some((labels, i)) = choices {
            let Some(selected) = self.select(a, &labels, i) else {
                return Ok(());
            };
            if i == selected {
                return Ok(());
            }
            value = selected;
        }
        match a {
            A::Open => self.show(),
            A::Upgrade if !v.local.busy() => {
                if let Some(files) = v.checks.available.get(&m.id) {
                    let size = files
                        .iter()
                        .zip(&m.artifacts)
                        .filter(|(a, b)| a != b)
                        .map(|(a, _)| a.bytes)
                        .sum::<u64>() as f64
                        / 1e9;
                    let message = format!(
                        "{}    {:.2} GB\n\n{}",
                        m.display_name,
                        size,
                        l.t("modelUpgradeHint")
                    );
                    if platform::confirm(self.hwnd, l.t("modelUpgrade"), &message) {
                        self.v.change(a, 0)?;
                    }
                }
            }
            A::Add => {
                if self.v.local.busy() {
                    return Ok(());
                }
                let choices = [
                    l.t("library.localGguf").to_string(),
                    "Hugging Face…".to_string(),
                ];
                let Some(index) = self.select(a, &choices, usize::MAX) else {
                    return Ok(());
                };
                if index == 1 {
                    if let Some(file) = crate::dialog::repository(self.hwnd, l)? {
                        self.v.add_remote(file)?;
                    }
                } else if let Some(path) = platform::pick(self.hwnd)
                    && self.v.import(path).is_err()
                {
                    self.v.notify("error.ggufNotRecognized", true)
                }
            }
            A::AnisFolder if m.anis() && !v.local.busy() => {
                if let Some(folder) = platform::folder(self.hwnd, l.t("picker.modelFolder"))? {
                    if let Some(path) = crate::anis::find_folder(&folder, m) {
                        self.v.prefs.anis_folder = Some(path.clone());
                        self.v.dirs.anis_folder = Some(path);
                        self.v.prefs.save(&self.v.dirs.root)?;
                        self.v.refresh();
                    } else {
                        self.v.notify("engine.anis.invalidFolder", true)
                    }
                }
            }
            A::Usage | A::Diagnostics => {
                if let Some(session) = v.chat.session.as_ref().filter(|_| v.chat.ready) {
                    crate::dialog::chat(self.hwnd, l, session, a == A::Usage)?
                }
            }
            A::Copy(i) => {
                let text = match (v.page, i) {
                    (Page::Chat, 0) => "http://127.0.0.1:8319/v1",
                    (Page::Chat, 1) => DEFAULT_GPT,
                    (Page::Chat, 2) => v.chat.session.as_ref().map_or("", |s| s.api.as_str()),
                    (_, 0) => "http://127.0.0.1:8080/v1",
                    _ => &m.api_model_id,
                };
                if !text.is_empty() {
                    platform::copy(self.hwnd, text)?;
                    self.v.notify("account.copied", false);
                }
            }
            A::Web => platform::open(self.hwnd, "http://127.0.0.1:8080/")?,
            A::Notices => crate::notices::show(self.hwnd, l)?,
            A::Logs => {
                let d = v.dirs.root.join("logs");
                fs::create_dir_all(&d)?;
                platform::open(self.hwnd, &d.to_string_lossy())?
            }
            A::Source => platform::open(self.hwnd, &m.source_url)?,
            A::License => platform::open(self.hwnd, &m.license_url)?,
            A::Files => self.files()?,
            A::Logout => {
                if platform::confirm(
                    self.hwnd,
                    l.t("account.signOut"),
                    l.t("account.signOutHint"),
                ) {
                    self.v.change(a, 0)?
                }
            }
            A::Startup => self.v.startup = platform::startup(Some(!v.startup))?,
            A::Nav(_) => {
                self.v.refresh();
                self.v.change(a, 0)?;
            }
            _ => self.v.change(a, value)?,
        }
        Ok(())
    }
    fn invoke(&mut self, a: A) {
        if self.v.quit {
            return;
        }
        self.v.tooltip = None;
        if a != A::CloseMessage {
            self.v.toast = None;
        }
        if self.action(a).is_err() {
            self.v.notify("status.taskFailedTitle", true)
        } else if matches!(a, A::Select(_) | A::Add | A::Local | A::Download) {
            self.v.checks.check(&self.v.catalog.models[self.v.selected]);
        }
        self.v.hover = None;
        self.v.tooltip = None;
        self.refresh()
    }
    fn tray_menu(&mut self) {
        let v = &self.v;
        let l = &v.l;
        let mut items = vec![
            (A::Open, l.t("tray.open").to_owned()),
            (
                A::Local,
                format!(
                    "{}  ·  {}",
                    v.m().display_name,
                    l.t(if v.local.ready {
                        "action.stop"
                    } else if v.local.busy() {
                        "action.cancelTask"
                    } else if v.installed[v.selected] {
                        "action.start"
                    } else {
                        "action.download"
                    })
                ),
            ),
        ];
        if v.local.ready && !v.m().anis() {
            items.push((A::Web, l.t("connection.web").to_owned()));
        }
        if v.signed || v.chat.busy() {
            items.push((
                A::Chat,
                format!(
                    "ChatGPT  ·  {}",
                    l.t(if v.chat.ready {
                        "account.stop"
                    } else if v.chat.busy() {
                        "account.cancel"
                    } else {
                        "account.start"
                    })
                ),
            ))
        }
        items.push((A::Quit, l.t("tray.exit").to_owned()));
        let mut pt = POINT::default();
        // SAFETY: pt is writable for the call.
        unsafe {
            GetCursorPos(&mut pt);
        }
        let labels: Vec<_> = items.iter().map(|x| x.1.clone()).collect();
        if let Some(i) = platform::menu(self.hwnd, pt.x, pt.y, &labels, None, false) {
            self.invoke(items[i].0)
        }
    }
    fn key(&mut self, k: u16) {
        let v = &mut self.v;
        v.tooltip = None;
        match k {
            VK_ESCAPE => {
                if v.toast.is_some() {
                    v.toast = None
                } else if v.page != Page::Local {
                    v.page = Page::Local
                }
                v.focus = None;
            }
            VK_RETURN | VK_SPACE => {
                if let Some(a) = v.focus.filter(|a| v.hits.iter().any(|x| x.1 == *a)) {
                    self.invoke(a)
                }
                return;
            }
            VK_TAB => {
                let mut order = Vec::new();
                for (_, a) in &v.hits {
                    if !order.contains(a) {
                        order.push(*a)
                    }
                }
                if order.is_empty() {
                    return;
                }
                // SAFETY: GetKeyState takes only a virtual key code.
                let rev = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
                let pos = v.focus.and_then(|a| order.iter().position(|x| *x == a));
                let n = order.len();
                v.focus = Some(
                    order[if rev {
                        (pos.unwrap_or(0) + n - 1) % n
                    } else {
                        pos.map_or(0, |i| (i + 1) % n)
                    }],
                );
                v.tooltip = v.focus;
            }
            VK_DOWN | VK_UP if matches!(v.focus, Some(A::HeaderLanguage | A::Language)) => {
                if let Some(a) = v.focus {
                    self.invoke(a);
                }
                return;
            }
            VK_UP | VK_DOWN if v.page == Page::Local && !v.local.busy() => {
                let list = v.list();
                if list.is_empty() {
                    return;
                }
                let i = list.iter().position(|x| *x == v.selected).map_or(0, |i| {
                    if k == VK_DOWN {
                        (i + 1) % list.len()
                    } else {
                        (i + list.len() - 1) % list.len()
                    }
                });
                let a = A::Select(list[i]);
                v.focus = Some(a);
                self.invoke(a);
                return;
            }
            _ => return,
        }
        self.refresh()
    }
    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let h = self.hwnd;
        match msg {
            WM_PAINT => {
                if self.draw().is_err() {
                    return None;
                }
            }
            WM_ERASEBKGND => return Some(1),
            WM_GETMINMAXINFO => {
                // SAFETY: WM_GETMINMAXINFO supplies a writable MINMAXINFO valid until this callback returns.
                unsafe {
                    (*(lp as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                        x: (886. * self.scale) as i32,
                        y: (679. * self.scale) as i32,
                    };
                }
            }
            WM_DPICHANGED => {
                self.scale = (wp & 65535) as f32 / 96.;
                self.canvas = None;
                // SAFETY: WM_DPICHANGED supplies the suggested outer bounds for the new monitor.
                unsafe {
                    let rc = *(lp as *const RECT);
                    SetWindowPos(
                        h,
                        null_mut(),
                        rc.left,
                        rc.top,
                        rc.right - rc.left,
                        rc.bottom - rc.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                self.refresh();
            }
            WM_SIZE => {
                if wp == SIZE_MINIMIZED as usize && self.tray && !self.v.prefs.quit_on_close {
                    self.hide()
                } else {
                    self.refresh()
                }
            }
            WM_TIMER => {
                if wp == HOURLY || wp == CHECK {
                    // SAFETY: timer belongs to this window.
                    unsafe {
                        KillTimer(h, CHECK);
                    }
                    self.v.update.check();
                    self.v.checks.check(&self.v.catalog.models[self.v.selected]);
                    self.refresh()
                } else if self.v.tick() {
                    if !self.v.cleanup.is_empty() {
                        let paths = std::mem::take(&mut self.v.cleanup);
                        if !matches!(platform::recycle(h, &paths), Ok(true)) {
                            self.v.notify("cleanupFailed", true)
                        }
                    }
                    self.refresh()
                }
            }
            WM_SETCURSOR if lp as u16 == HTCLIENT as u16 => {
                // SAFETY: Windows owns the standard shared cursors.
                unsafe {
                    SetCursor(LoadCursorW(
                        null_mut(),
                        if self.v.hover.is_some() {
                            IDC_HAND
                        } else {
                            IDC_ARROW
                        },
                    ));
                }
                return Some(1);
            }
            WM_MOUSEHOVER => {
                if self.v.press.is_none() && self.v.hover.is_some() {
                    self.v.tooltip = self.v.hover;
                    self.refresh();
                }
            }
            WM_MOUSELEAVE | WM_KILLFOCUS => {
                self.v.hover = None;
                self.v.tooltip = None;
                self.refresh();
                return None;
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE => {
                let x = (lp as i16 as f32 / self.scale) as i32;
                let y = ((lp >> 16) as i16 as f32 / self.scale) as i32;
                let hit = self.v.hit(x, y);
                if msg == WM_LBUTTONDOWN {
                    self.v.focus = None;
                    self.v.press = hit;
                    // SAFETY: capture is requested for the current window and released on button up.
                    unsafe {
                        SetCapture(h);
                    }
                } else if msg == WM_LBUTTONUP {
                    // SAFETY: release this UI thread's capture.
                    unsafe {
                        ReleaseCapture();
                    }
                    let press = self.v.press.take();
                    if let Some(a) = hit.filter(|a| Some(*a) == press) {
                        self.invoke(a);
                        return Some(0);
                    }
                } else if hit == self.v.hover {
                    return Some(0);
                }
                self.v.tooltip = None;
                if msg == WM_MOUSEMOVE && hit.is_some() {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_HOVER | TME_LEAVE,
                        hwndTrack: h,
                        dwHoverTime: 350,
                    };
                    // SAFETY: the tracking request is for this window, and Windows copies the structure.
                    unsafe {
                        TrackMouseEvent(&mut track);
                    }
                }
                self.v.hover = hit;
                self.refresh();
            }
            WM_MOUSEWHEEL if self.v.page == Page::Local => {
                self.invoke(A::Scroll(if (wp >> 16) as i16 > 0 { -1 } else { 1 }))
            }
            WM_KEYDOWN => self.key(wp as u16),
            WM_CLOSE => {
                if self.v.prefs.quit_on_close || !self.tray {
                    self.invoke(A::Quit)
                } else {
                    self.hide()
                }
            }
            RESTORE => self.show(),
            TRAY => match lp as u32 {
                WM_LBUTTONUP => self.show(),
                WM_RBUTTONUP | WM_CONTEXTMENU => self.tray_menu(),
                _ => {}
            },
            x if x == self.taskbar_created => {
                self.tray = platform::tray(h, self.icon, NIM_ADD, TRAY);
                if !self.tray {
                    self.show()
                }
            }
            _ => return None,
        }
        Some(0)
    }
}
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(n) = WINDOW.with(|cell| cell.try_borrow_mut().ok()?.as_mut()?.handle(msg, wp, lp)) {
        return n;
    }
    // SAFETY: forward the unchanged Win32 message when unhandled, including nested modal-loop callbacks.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}
pub fn run(root: PathBuf, start_hidden: bool) -> Result<()> {
    let class = wide("CatLoader.Native.Window");
    let title = wide("Cat Loader");
    // SAFETY: no window exists yet. The mutex name is constant and the handle lives through the message loop.
    let instance = unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let lock = CreateMutexW(
            null(),
            0,
            wide("Local\\CatLoader.Native.SingleInstance").as_ptr(),
        );
        ensure!(!lock.is_null(), "Windows mutex");
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let prev = FindWindowW(class.as_ptr(), null());
            if !prev.is_null() && !start_hidden {
                PostMessageW(prev, RESTORE, 0, 0);
            }
            CloseHandle(lock);
            return Ok(());
        }
        use std::os::windows::io::{FromRawHandle, OwnedHandle};
        OwnedHandle::from_raw_handle(lock)
    };
    let mut v = State::new(root)?;
    v.startup = platform::startup(None).unwrap_or(false);
    // SAFETY: class strings remain live through registration and creation. The process owns both class and window.
    let (hwnd, icon, scale, taskbar_created) = unsafe {
        let handle = GetModuleHandleW(null());
        let icon = LoadIconW(handle, std::ptr::without_provenance(1));
        let wc = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: handle,
            lpszClassName: class.as_ptr(),
            hIcon: icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            style: CS_HREDRAW | CS_VREDRAW,
            ..Default::default()
        };
        ensure!(RegisterClassW(&wc) != 0, "RegisterClassW");
        let scale = GetDpiForSystem() as f32 / 96.;
        let mut rc = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut rc).cast(), 0);
        let w = ((1136. * scale) as i32).min(rc.right - rc.left);
        let h = ((795. * scale) as i32).min(rc.bottom - rc.top);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            (rc.left + rc.right - w) / 2,
            (rc.top + rc.bottom - h) / 2,
            w,
            h,
            null_mut(),
            null_mut(),
            handle,
            null(),
        );
        ensure!(!hwnd.is_null(), "CreateWindowExW");
        (
            hwnd,
            icon,
            GetDpiForWindow(hwnd) as f32 / 96.,
            RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        )
    };
    let tray = platform::tray(hwnd, icon, NIM_ADD, TRAY);
    WINDOW.with(|cell| {
        *cell.borrow_mut() = Some(Window {
            v,
            hwnd,
            icon,
            tray,
            canvas: None,
            scale,
            dirty: true,
            taskbar_created,
        })
    });
    // SAFETY: messages are dispatched on the same UI thread that owns the window. The event loop ends before resource teardown.
    unsafe {
        SetTimer(hwnd, CHECK, 2400, None);
        SetTimer(hwnd, HOURLY, 3600000, None);
        if !start_hidden || !tray {
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        platform::tray(hwnd, icon, NIM_DELETE, TRAY);
        DestroyWindow(hwnd);
    }
    let Some(win) = WINDOW.with(|cell| cell.borrow_mut().take()) else {
        return Ok(());
    };
    if let Update::Ready(p) = win.v.update
        && p.apply(&std::env::current_exe()?).is_err()
    {
        platform::fail(win.v.l.t("updateError"));
    }
    drop(instance);
    Ok(())
}
pub fn report_failure() {
    platform::fail(Lang::new("auto").t("status.taskFailedTitle"))
}
