use crate::{
    catalog::*,
    engine::{self, AccountAction, Launch},
    install::{Change, Event, Task},
    lang::Lang,
    paint::Rect,
    update,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    #[default]
    Local,
    Chat,
    Settings,
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Installed,
    Pins,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Nav(Page),
    Filter(Filter),
    Select(usize),
    Pin,
    Add,
    Files,
    Folder,
    Download,
    Delete,
    Unlink,
    Source,
    License,
    Local,
    Chat,
    Login,
    Usage,
    Diagnostics,
    AnisFolder,
    Upgrade,
    AutoLlama,
    Logout,
    Web,
    Copy(u8),
    Scroll(i32),
    HeaderLanguage,
    Language,
    Context,
    Mtp,
    Tray,
    Update,
    Notices,
    Auto,
    Logs,
    Open,
    Quit,
    Startup,
    CloseMessage,
}
#[derive(Default)]
pub struct Service {
    change: Option<Change>,
    rx: Option<Receiver<Event>>,
    cancel: Option<Arc<AtomicBool>>,
    pub ready: bool,
    pub progress: String,
    pub session: Option<crate::account::Session>,
    pub login: bool,
}
impl Service {
    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }
    pub fn stop(&mut self) {
        if let Some(c) = &self.cancel {
            c.store(true, Ordering::Relaxed);
            self.progress = "action.stopping".into();
            self.ready = false;
            self.session = None;
        }
    }
    fn run(&mut self, login: bool, work: impl FnOnce(&Task) -> Result<()> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.rx = Some(rx);
        self.cancel = Some(cancel.clone());
        self.login = login;
        self.progress = "status.preparing".into();
        thread::spawn(move || {
            let t = Task { tx, cancel };
            let result = work(&t);
            let _ = t.tx.send(Event::End(result));
        });
    }
    pub fn label(&self, l: &Lang) -> String {
        if self.ready {
            return l.t("status.running").into();
        }
        if !self.busy() {
            return l.t("status.off").into();
        }
        if let Some((kind, pct)) = self.progress.split_once(':') {
            return format!(
                "{}  {pct}%",
                l.tip(
                    "engine.install.downloading",
                    if kind == "engine" {
                        l.t("engine")
                    } else {
                        kind
                    }
                )
            );
        }
        l.t(&self.progress).into()
    }
    fn poll(&mut self) -> Option<Result<()>> {
        let mut changed = false;
        let rx = self.rx.as_ref()?;
        loop {
            let stopping = self
                .cancel
                .as_ref()
                .is_some_and(|c| c.load(Ordering::Relaxed));
            match rx.try_recv() {
                Ok(Event::Changed(change)) => {
                    if !stopping {
                        self.change = Some(change);
                        return Some(Ok(()));
                    }
                }
                Ok(Event::Progress(s)) => {
                    if !stopping {
                        self.progress = s;
                        changed = true
                    }
                }
                Ok(Event::Ready(session)) => {
                    if !stopping {
                        self.ready = true;
                        self.session = session;
                        changed = true
                    }
                }
                Ok(Event::End(r)) => {
                    *self = Self::default();
                    return Some(if stopping { Ok(()) } else { r });
                }
                Err(mpsc::TryRecvError::Empty) => return changed.then_some(Ok(())),
                Err(_) => {
                    *self = Self::default();
                    return Some(Err(anyhow::anyhow!("task ended")));
                }
            }
        }
    }
}
pub enum Update {
    Idle,
    Checking(Receiver<Result<Option<update::Release>>>),
    Current,
    Failed,
    Available(update::Release),
    Download(Receiver<Result<update::Pending>>),
    Ready(update::Pending),
}
impl Update {
    pub fn label(&self, l: &Lang) -> String {
        match self {
            Self::Checking(_) => l.t("checking").into(),
            Self::Failed => l.t("updateError").into(),
            Self::Available(rel) => l.tip("update.available", &rel.version),
            Self::Download(_) => l.tip("engine.install.downloading", "Cat Loader"),
            Self::Ready(p) => format!("v{} · {}", p.release.version, l.t("staged")),
            Self::Current => l.t("current").into(),
            Self::Idle => l.t("refresh").into(),
        }
    }
    pub fn active(&self) -> bool {
        matches!(self, Self::Checking(_) | Self::Download(_))
    }
    pub fn check(&mut self) {
        if self.active() || matches!(self, Self::Ready(_)) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        *self = Self::Checking(rx);
        thread::spawn(move || {
            let _ = tx.send(update::check());
        });
    }
    pub fn fetch(&mut self) {
        if let Self::Available(rel) = self {
            let r = rel.clone();
            let (tx, rx) = mpsc::channel();
            *self = Self::Download(rx);
            thread::spawn(move || {
                let _ = tx.send(r.fetch());
            });
        } else {
            self.check()
        }
    }
    fn poll(&mut self, auto: bool) -> bool {
        match self {
            Self::Checking(rx) => match rx.try_recv() {
                Ok(Ok(Some(rel))) => {
                    *self = Self::Available(rel);
                    if auto {
                        self.fetch()
                    }
                }
                Ok(Ok(None)) => *self = Self::Current,
                Err(mpsc::TryRecvError::Empty) => return false,
                _ => *self = Self::Failed,
            },
            Self::Download(rx) => match rx.try_recv() {
                Ok(Ok(p)) => *self = Self::Ready(p),
                Err(mpsc::TryRecvError::Empty) => return false,
                _ => *self = Self::Failed,
            },
            _ => return false,
        }
        true
    }
}

pub struct State {
    pub checks: crate::model_updates::Checks,
    pub cleanup: Vec<PathBuf>,
    pub original: Artifact,
    last_llama_check: Option<Instant>,
    pub dirs: Locations,
    pub catalog: Catalog,
    pub prefs: Prefs,
    pub l: Lang,
    pub page: Page,
    pub selected: usize,
    pub filter: Filter,
    pub scroll: usize,
    pub capacity: usize,
    pub installed: Vec<bool>,
    pub local: Service,
    pub chat: Service,
    pub signed: bool,
    pub startup: bool,
    pub update: Update,
    pub toast: Option<(String, Instant, bool)>,
    pub quit: bool,
    pub hits: Vec<(Rect, Action)>,
    pub hover: Option<Action>,
    pub tooltip: Option<Action>,
    pub focus: Option<Action>,
    pub press: Option<Action>,
}
impl State {
    pub fn new(root: PathBuf) -> Result<Self> {
        let mut dirs = Locations::new(root)?;
        let mut catalog = Catalog::load()?;
        let prefs = Prefs::load(&dirs.root)?;
        dirs.anis_folder = prefs.anis_folder.clone();
        for file in &prefs.remote {
            if let Ok(model) = file.model(&catalog.models[0])
                && !catalog.models.iter().any(|m| m.id == model.id)
            {
                catalog.models.push(model);
            }
        }
        for path in &prefs.imports {
            if let Ok(m) = Model::custom(path, &catalog.models[0]) {
                catalog.models.push(m);
            }
        }
        for m in &mut catalog.models {
            if let Some(files) = prefs.model_versions.get(&m.id)
                && crate::model_updates::valid(m, files)
            {
                m.artifacts = files.clone();
            }
        }
        let original = catalog.runtime.clone();
        if let Some(engine) = &prefs.llama
            && crate::llama::valid(engine, &original)
        {
            catalog.runtime = engine.clone()
        }
        let installed: Vec<_> = catalog
            .models
            .iter()
            .map(|m| dirs.ready(m, &prefs.options(m)))
            .collect();
        let selected = catalog
            .models
            .iter()
            .position(|m| m.id == prefs.last)
            .unwrap_or_default();
        let l = Lang::new(&prefs.language);
        let signed = engine::logged_in(&dirs.root);
        let filter = if prefs.installed_only {
            Filter::Installed
        } else {
            Filter::All
        };
        let mut app = Self {
            original,
            last_llama_check: None,
            checks: Default::default(),
            cleanup: Vec::new(),
            dirs,
            catalog,
            prefs,
            l,
            selected,
            installed,
            filter,
            page: Page::Local,
            scroll: 0,
            capacity: 8,
            local: Service::default(),
            chat: Service::default(),
            signed,
            startup: false,
            update: Update::Idle,
            toast: None,
            quit: false,
            hits: Vec::with_capacity(42),
            hover: None,
            tooltip: None,
            focus: None,
            press: None,
        };
        app.reveal();
        Ok(app)
    }
    pub fn m(&self) -> &Model {
        &self.catalog.models[self.selected]
    }
    pub fn list(&self) -> Vec<usize> {
        self.catalog
            .models
            .iter()
            .enumerate()
            .filter(|(i, m)| match self.filter {
                Filter::All => true,
                Filter::Installed => self.installed[*i],
                Filter::Pins => self.prefs.pinned.contains(&m.id),
            })
            .map(|(i, _)| i)
            .collect()
    }
    pub fn refresh(&mut self) {
        self.installed = self
            .catalog
            .models
            .iter()
            .map(|m| self.dirs.ready(m, &self.prefs.options(m)))
            .collect();
        self.signed = engine::logged_in(&self.dirs.root);
    }
    pub fn reveal(&mut self) {
        if let Some(i) = self.list().iter().position(|&v| v == self.selected) {
            self.scroll = self
                .scroll
                .min(i)
                .max((i + 1).saturating_sub(self.capacity));
        }
    }
    pub fn notify(&mut self, key: &str, error: bool) {
        self.toast = Some((self.l.t(key).to_owned(), Instant::now(), error));
    }
    pub fn busy(&self) -> bool {
        self.local.busy() || self.chat.busy()
    }
    pub fn tick(&mut self) -> bool {
        let mut changed = self.update.poll(self.prefs.auto_update) | self.checks.poll();
        if let Some(result) = self.local.poll() {
            match self.local.change.take() {
                Some(Change::Model(update)) => {
                    let id = update.id.clone();
                    if let Some(m) = self.catalog.models.iter_mut().find(|m| m.id == id) {
                        match update.apply(m, &mut self.prefs, &self.dirs) {
                            Ok(paths) => {
                                self.cleanup = paths;
                                self.checks.available.remove(&id);
                                self.notify("updatedModel", false);
                                self.refresh();
                            }
                            Err(_) => self.notify("status.failedTitle", true),
                        }
                    }
                }
                Some(Change::Runtime(runtime, rolled_back)) => {
                    self.catalog.runtime = runtime.clone();
                    self.prefs.llama = Some(runtime);
                    if rolled_back {
                        self.notify("rollback", true);
                    }
                    if self.prefs.save(&self.dirs.root).is_err() {
                        self.notify("status.failedTitle", true)
                    }
                }
                _ => {}
            }
            if let Err(e) = result {
                let text = format!("{e:#}");
                let reason = e.to_string();
                let label = if self.l.t(&reason) != "—" {
                    reason.as_str()
                } else if text.contains("포트") {
                    "engine.session.portInUse"
                } else if text.contains("SHA-256") {
                    "engine.install.verificationFailed"
                } else if text.contains("다운로드") {
                    "engine.install.unsupportedResponse"
                } else {
                    "status.failedTitle"
                };
                self.toast = Some((self.l.tip(label, "8080"), Instant::now(), true));
            }
            if !self.local.busy() || self.local.ready {
                self.refresh()
            }
            changed = true;
        }
        if let Some(result) = self.chat.poll() {
            if result.is_err() {
                self.notify("account.failed", true)
            }
            self.signed = engine::logged_in(&self.dirs.root);
            changed = true;
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|(_, when, err)| !*err && when.elapsed() > Duration::from_secs(3))
        {
            self.toast = None;
            changed = true;
        }
        changed
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<Action> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.has(x, y))
            .map(|&(_, a)| a)
    }
    pub fn change(&mut self, a: Action, value: usize) -> Result<()> {
        use Action::*;
        let id = self.m().id.clone();
        match a {
            Nav(page) => {
                self.page = page;
                self.focus = None;
                self.hover = None;
                return Ok(());
            }
            Scroll(n) => {
                self.scroll = self
                    .scroll
                    .saturating_add_signed(n as isize)
                    .min(self.list().len().saturating_sub(self.capacity));
                return Ok(());
            }
            Filter(f) => {
                self.scroll = 0;
                self.filter = f;
                self.prefs.installed_only = f == crate::state::Filter::Installed;
                self.refresh();
            }
            Select(i) => {
                if self.local.busy() {
                    return Ok(());
                }
                self.selected = i;
                self.prefs.last = self.m().id.clone();
                self.reveal();
            }
            Pin => {
                if !self.prefs.pinned.remove(&id) {
                    self.prefs.pinned.insert(id);
                }
            }
            Unlink => {
                ensure!(!self.local.busy(), "running");
                if let Some(path) = self.m().path.clone() {
                    self.prefs.imports.retain(|p| p != &path);
                } else {
                    ensure!(
                        id.starts_with("hf-") && self.dirs.managed_files(self.m()).is_empty(),
                        "custom GGUF"
                    );
                    self.prefs.remote.retain(|f| f.id() != id);
                }
                self.prefs.pinned.remove(&id);
                self.prefs.profiles.remove(&id);
                self.prefs.model_versions.remove(&id);
                self.checks.available.remove(&id);
                self.catalog.models.remove(self.selected);
                self.refresh();
                self.selected = self.list().first().copied().unwrap_or_default();
                self.prefs.last = self.m().id.clone();
                self.reveal();
            }
            Upgrade => {
                ensure!(!self.local.busy(), "busy");
                let files = self.checks.available.get(&id).context("version")?.clone();
                let m = self.m().clone();
                let paths = self.dirs.clone();
                self.local.run(false, move |t| {
                    let upgrade = crate::model_updates::prepare(&m, files, &paths, t)?;
                    let _ = t.tx.send(Event::Changed(Change::Model(upgrade)));
                    Ok(())
                });
                return Ok(());
            }
            Download => {
                ensure!(!self.local.busy() && self.m().path.is_none(), "model");
                let (paths, m, opt) = (
                    self.dirs.clone(),
                    self.m().clone(),
                    self.prefs.options(self.m()),
                );
                self.local.run(false, move |t| {
                    if m.anis() {
                        crate::anis::model(&paths, &m, t)?;
                        return Ok(());
                    }
                    for a in m.artifacts.iter().take(if opt.no_mtp { 1 } else { 2 }) {
                        t.model(&paths, &m, a)?;
                    }
                    Ok(())
                });
                return Ok(());
            }
            Local => {
                if self.local.busy() {
                    self.local.stop();
                    return Ok(());
                }
                let opt = self.prefs.options(self.m());
                let launch = Launch {
                    m: self.m().clone(),
                    opt,
                    runtime: self.catalog.runtime.clone(),
                    port: 8080,
                };
                let paths = self.dirs.clone();
                let original = self.original.clone();
                let auto = !self.m().anis()
                    && !self.prefs.disable_llama_update
                    && self
                        .last_llama_check
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(3600));
                if auto {
                    self.last_llama_check = Some(Instant::now())
                }
                self.local
                    .run(false, move |t| launch.start(&paths, t, original, auto));
                return Ok(());
            }
            Chat | Login => {
                if self.chat.busy() {
                    self.chat.stop();
                    return Ok(());
                }
                let paths = self.dirs.clone();
                let login = a == Login;
                self.chat.run(login, move |t| {
                    engine::account(
                        &paths,
                        t,
                        if login {
                            AccountAction::Login
                        } else {
                            AccountAction::Start
                        },
                        8319,
                    )
                });
                return Ok(());
            }
            Logout => {
                ensure!(!self.chat.busy(), "server running");
                let folder = self.dirs.root.join("account/auth");
                if folder.exists() {
                    ensure!(
                        !folder.symlink_metadata()?.file_type().is_symlink(),
                        "invalid folder"
                    );
                    for entry in fs::read_dir(&folder)? {
                        let e = entry?;
                        if engine::is_account_file(&e.path()) {
                            fs::remove_file(e.path())?;
                        }
                    }
                }
                self.refresh();
                return Ok(());
            }
            HeaderLanguage | Language => {
                self.prefs.language = value
                    .checked_sub(1)
                    .and_then(|n| crate::lang::PACKS.get(n))
                    .map_or("auto", |v| v.0)
                    .into();
                self.l = Lang::new(&self.prefs.language);
            }
            Context | Mtp => {
                if self.local.busy() || self.m().anis() {
                    return Ok(());
                }
                let mut opt = self.prefs.options(self.m());
                match a {
                    Context => {
                        opt.context = *self
                            .m()
                            .profile
                            .context_sizes
                            .get(value)
                            .context("context size")?
                    }
                    Mtp if self.m().supports_mtp() && value < 2 => opt.no_mtp = value == 1,
                    _ => return Ok(()),
                }
                self.prefs.profiles.insert(id, opt);
                self.refresh();
            }
            Tray => self.prefs.quit_on_close = !self.prefs.quit_on_close,
            AutoLlama => {
                self.prefs.disable_llama_update = !self.prefs.disable_llama_update;
                self.last_llama_check = None;
            }
            Auto => {
                self.prefs.auto_update = !self.prefs.auto_update;
                if self.prefs.auto_update {
                    self.update.fetch()
                } else if let crate::state::Update::Ready(p) = &self.update {
                    self.update = crate::state::Update::Available(p.release.clone())
                } else if self.update.active() {
                    self.update = crate::state::Update::Idle;
                    self.update.check();
                }
            }
            Update => {
                self.update.fetch();
                return Ok(());
            }
            CloseMessage => {
                self.toast = None;
                return Ok(());
            }
            Quit => {
                self.quit = true;
                self.local.stop();
                self.chat.stop();
                return Ok(());
            }
            _ => return Ok(()),
        }
        self.prefs.save(&self.dirs.root)
    }
    pub fn add_remote(&mut self, file: crate::hub::Remote) -> Result<()> {
        ensure!(!self.local.busy(), "running");
        let m = file.model(&self.catalog.models[0])?;
        if !self.prefs.remote.iter().any(|f| f.id() == m.id) {
            self.prefs.remote.push(file);
        }
        self.select_import(m)
    }
    pub fn import(&mut self, p: PathBuf) -> Result<()> {
        ensure!(!self.local.busy(), "running");
        let m = Model::custom(&p, &self.catalog.models[0])?;
        if !self.prefs.imports.contains(&p) {
            self.prefs.imports.push(p);
        }
        self.select_import(m)
    }
    fn select_import(&mut self, m: Model) -> Result<()> {
        let id = m.id.clone();
        if !self.catalog.models.iter().any(|v| v.id == id) {
            self.catalog.models.push(m);
        }
        let index = self
            .catalog
            .models
            .iter()
            .position(|v| v.id == id)
            .context("model")?;
        self.filter = Filter::All;
        self.prefs.installed_only = false;
        self.refresh();
        self.change(Action::Select(index), 0)
    }
    pub fn context_label(&self, tokens: u32) -> String {
        if tokens == self.m().profile.default_context {
            self.l
                .tip("context.recommended", &(tokens / 1024).to_string())
        } else {
            format!("{}K", tokens / 1024)
        }
    }
    pub fn help(&self, a: Action) -> Option<String> {
        let key = match a {
            Action::AutoLlama => "autoLlamaTip",
            Action::Context => {
                return Some(self.l.tip(
                    "contextTip",
                    &format!("{}K", self.m().profile.default_context / 1024),
                ));
            }
            Action::Mtp if self.m().supports_mtp() => "mtpTip",
            Action::Source => "files.info",
            Action::Pin => "pins",
            Action::Files => "files.title",
            Action::Copy(0) => "connection.copy",
            Action::Copy(_) => "connection.copyValue",
            _ => return None,
        };
        Some(self.l.t(key).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_settings_preserve_legacy_data() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let id = Catalog::load()?.models[0].id.clone();
        let previous = serde_json::json!({"profiles":{(&id):{"mode":"Cpu","preset":2,"cache":1,"no_mtp":true}}});
        fs::write(
            root.join("preferences.json"),
            serde_json::to_vec(&previous)?,
        )?;
        let mut app = State::new(root.to_owned())?;
        assert!(app.prefs.options(app.m()).no_mtp);
        app.change(Action::Mtp, 0)?;
        app.change(Action::Mtp, 0)?;
        app.change(Action::Context, 0)?;
        let saved = Prefs::load(root)?;
        let opts = saved.options(app.m());
        assert!(!opts.no_mtp);
        assert_eq!(opts.context(app.m()), app.m().profile.context_sizes[0]);
        let stored = serde_json::to_value(saved)?;
        for key in ["mode", "preset", "cache"] {
            assert_eq!(stored["profiles"][&id][key], previous["profiles"][&id][key]);
        }
        Ok(())
    }
    #[test]
    fn importing_and_unlinking_preserves_original() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut v = State::new(dir.path().to_owned())?;
        let file = dir.path().join("모델 한 개.gguf");
        let content = b"GGUF\x03\x00\x00\x00";
        fs::write(&file, content)?;
        v.import(file.clone())?;
        v.import(file.clone())?;
        assert_eq!(v.catalog.models.len(), 11);
        assert!(v.installed[v.selected]);
        assert!(v.dirs.managed_files(v.m()).is_empty());
        v.change(Action::Pin, 0)?;
        v.change(Action::Unlink, 0)?;
        assert!(v.prefs.imports.is_empty());
        assert!(Prefs::load(dir.path())?.pinned.is_empty());
        assert_eq!(fs::read(file)?, content);
        Ok(())
    }
    #[test]
    fn download_only_verifies_a_resumed_file_without_launching() -> Result<()> {
        use sha2::{Digest, Sha256};
        let dir = tempfile::tempdir()?;
        let mut v = State::new(dir.path().to_owned())?;
        v.dirs.folders.clear();
        v.dirs.inherited = serde_json::Value::Null;
        v.dirs.old = dir.path().join("legacy");
        let bytes = b"GGUF\x03\x00\x00\x00model";
        let model = &mut v.catalog.models[0];
        model.artifacts.truncate(1);
        let a = &mut model.artifacts[0];
        a.sha256 = format!("{:x}", Sha256::digest(bytes));
        a.bytes = bytes.len() as u64;
        a.url = "https://example.invalid/model.gguf".into();
        let file = v.dirs.destination(v.m(), &v.m().artifacts[0]);
        fs::create_dir_all(file.parent().unwrap())?;
        let part = file.with_extension("part");
        fs::write(&part, bytes)?;
        fs::write(file.with_file_name("unrelated.gguf"), bytes)?;
        assert_eq!(v.dirs.managed_files(v.m()), std::slice::from_ref(&part));
        v.change(Action::Download, 0)?;
        let start = Instant::now();
        while v.local.busy() {
            assert!(start.elapsed() < Duration::from_secs(5));
            v.tick();
            assert!(!v.local.ready);
            thread::sleep(Duration::from_millis(4));
        }
        assert!(v.toast.is_none() && v.installed[0] && !part.exists());
        assert_eq!(v.dirs.managed_files(v.m()), std::slice::from_ref(&file));
        assert_eq!(fs::read(&file)?, bytes);
        assert!(!v.dirs.root.join("engines").exists());
        v.dirs.folders.push(file.parent().unwrap().to_owned());
        v.dirs.root = dir.path().join("alternate");
        assert!(v.dirs.ready(v.m(), &Options::default()));
        assert!(v.dirs.managed_files(v.m()).is_empty());
        Ok(())
    }
}
