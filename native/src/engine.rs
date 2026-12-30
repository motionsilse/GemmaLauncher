use crate::{
    catalog::{Artifact, Locations, Model, Options},
    gateway::{self, Gateway},
    install::{Event, Task},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    net::TcpListener,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::JobObjects::*;

pub const DEFAULT_GPT: &str = "gpt-6-luna";
pub const ROUTER: &str = "8.1.41";
fn router() -> Artifact {
    Artifact {
        version: ROUTER.into(),
        filename: String::new(),
        url: format!(
            "https://github.com/router-for-me/CLIProxyAPI/releases/download/v{ROUTER}/CLIProxyAPI_{ROUTER}_windows_amd64.zip"
        ),
        bytes: 31017354,
        sha256: "d343e7db6ad692ca459605f6c85c46688a322904bae05bc75089ac0815915798".into(),
    }
}

struct OwnedServer {
    child: Child,
    _job: OwnedHandle,
}
impl OwnedServer {
    fn spawn(command: &mut Command) -> Result<Self> {
        // SAFETY: passing null attributes and name creates a new private job, transferred once to OwnedHandle.
        let job = unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            ensure!(!h.is_null(), "Windows 작업 생성 실패");
            OwnedHandle::from_raw_handle(h)
        };
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        ensure!(
            // SAFETY: job owns a live handle, info has the layout and size of the requested information class.
            unsafe {
                SetInformationJobObject(
                    job.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    size_of_val(&info) as u32,
                )
            } != 0,
            "서버 종료 정책 설정 실패"
        );
        let mut child = command
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()?;
        // SAFETY: both handles are borrowed from living owners on this thread.
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
            let _ = child.kill();
            let _ = child.wait();
            bail!("서버 프로세스 관리 실패")
        }
        Ok(Self { child, _job: job })
    }
    fn running(&mut self) -> Result<()> {
        if let Some(s) = self.child.try_wait()? {
            bail!("엔진이 종료되었습니다 ({s}). 설정과 로그를 확인하세요.")
        }
        Ok(())
    }
    fn wait(&mut self, t: &Task) -> Result<()> {
        while !t.stopped() {
            self.running()?;
            thread::sleep(Duration::from_millis(200))
        }
        Ok(())
    }
}
impl Drop for OwnedServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(crate) fn prepare(cmd: &mut Command, t: &Task) -> Result<()> {
    t.check()?;
    let mut job = OwnedServer::spawn(cmd)?;
    let start = Instant::now();
    loop {
        t.check()?;
        if let Some(exit) = job.child.try_wait()? {
            ensure!(exit.success(), "engine.anis.invalidRuntime");
            return Ok(());
        }
        ensure!(
            start.elapsed() < Duration::from_secs(600),
            "engine.anis.invalidRuntime"
        );
        thread::sleep(Duration::from_millis(100));
    }
}

fn arguments(
    cmd: &mut Command,
    m: &Model,
    opt: &Options,
    main: &Path,
    draft: Option<&Path>,
    port: u16,
) {
    let p = &m.profile;
    let layers = "auto";
    cmd.arg("--model").arg(main).args([
        "--alias",
        &m.api_model_id,
        "--host",
        "127.0.0.1",
        "--port",
        &port.to_string(),
        "--ctx-size",
        &opt.context(m).to_string(),
        "--n-gpu-layers",
        layers,
        "--flash-attn",
        "on",
        "--cache-type-k",
        "q8_0",
        "--cache-type-v",
        "q8_0",
        "--batch-size",
        "512",
        "--ubatch-size",
        "256",
        "--parallel",
        "1",
        "--load-mode",
        "mmap",
        "--lazy-mode",
        &p.lazy,
        "--jinja",
        "--reasoning",
        "off",
        "--metrics",
        "--temperature",
        &p.temperature.to_string(),
        "--top-p",
        &p.top_p.to_string(),
        "--top-k",
        &p.top_k.to_string(),
        "--min-p",
        &p.min_p.to_string(),
        "--repeat-penalty",
        &p.repeat_penalty.unwrap_or(1.).to_string(),
        "--fit",
        "on",
    ]);
    if m.plamo() {
        cmd.arg("--no-prefill-assistant");
    }
    if let Some(draft) = draft.filter(|_| !opt.no_mtp) {
        cmd.arg("--spec-draft-model").arg(draft).args([
            "--spec-type",
            "draft-mtp",
            "--spec-draft-n-max",
            &p.mtp_draft_max.to_string(),
            "--spec-draft-ngl",
            layers,
        ]);
    } else {
        cmd.args(["--spec-type", "none"]);
    }
}
pub struct Launch {
    pub m: Model,
    pub opt: Options,
    pub runtime: Artifact,
    pub port: u16,
}
impl Launch {
    pub fn start(
        mut self,
        paths: &Locations,
        t: &Task,
        original: Artifact,
        auto: bool,
    ) -> Result<()> {
        if self.m.anis() {
            return self.run(paths, t);
        }
        let current = self.runtime.clone();
        if auto {
            t.progress("checking");
            if let Ok(Some(new)) = crate::llama::latest(&current) {
                self.runtime = new;
            }
        }
        t.check()?;
        if self.runtime.version == original.version {
            return self.run(paths, t);
        }
        let mut retry_engine = false;
        let result = self.run_once(paths, t, &mut retry_engine, true);
        if result.is_ok() || !retry_engine || t.stopped() {
            return result;
        }
        self.runtime = if self.runtime.version != current.version {
            current
        } else {
            original
        };
        let _ = t.tx.send(Event::Changed(crate::install::Change::Runtime(
            self.runtime.clone(),
            true,
        )));
        self.run(paths, t)
    }
    pub fn run(&self, paths: &Locations, t: &Task) -> Result<()> {
        self.run_once(paths, t, &mut false, false)
    }
    fn run_once(
        &self,
        paths: &Locations,
        t: &Task,
        retry_engine: &mut bool,
        updated: bool,
    ) -> Result<()> {
        let m = &self.m;
        let probe = TcpListener::bind(("127.0.0.1", self.port))
            .context("API 포트가 이미 사용 중입니다.")?;
        let port = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
        let mut cmd = if m.anis() {
            let path = crate::anis::model(paths, m, t)?;
            let (python, source) = crate::anis::runtime(paths, t)?;
            let mut cmd = Command::new(python);
            cmd.args(["-I","-X","utf8","-c","import sys,runpy;sys.path.insert(0,sys.argv.pop(1));runpy.run_module('anis_trans.server',run_name='__main__')"])
                .arg(source).args(["--host","127.0.0.1","--port",&port.to_string(),"--model"])
                .arg(path).args(["--device","auto"]);
            cmd
        } else {
            let main = t.model(paths, m, &m.artifacts[0])?;
            let draft = m
                .artifacts
                .get(1)
                .filter(|_| !self.opt.no_mtp)
                .map(|a| t.model(paths, m, a))
                .transpose()?;
            *retry_engine = updated;
            let exe = t.runtime(paths, &self.runtime, "llama-server.exe")?;
            if updated {
                crate::llama::compatible(&exe)?;
            }
            let mut cmd = Command::new(&exe);
            cmd.current_dir(exe.parent().context("엔진 경로")?);
            arguments(&mut cmd, m, &self.opt, &main, draft.as_deref(), port);
            cmd
        };
        t.check()?;
        t.progress("status.loading");
        let dir = paths.root.join("logs");
        fs::create_dir_all(&dir)?;
        cmd.stderr(fs::File::create(dir.join("local.log"))?);
        let mut owned = OwnedServer::spawn(&mut cmd)?;
        let agent = gateway::agent(3);
        let start = Instant::now();
        let model_url = if m.anis() {
            format!("http://127.0.0.1:{port}/v1/models/{}", m.api_model_id)
        } else {
            format!("http://127.0.0.1:{port}/v1/models")
        };
        loop {
            t.check()?;
            owned.running()?;
            ensure!(
                start.elapsed().as_secs() < 180,
                "모델 시작 시간을 초과했습니다."
            );
            if let Ok(mut res) = agent.get(&model_url).call()
                && let Ok(body) = res.body_mut().read_json::<Value>()
                && (body["id"] == m.api_model_id
                    || body["data"]
                        .as_array()
                        .is_some_and(|l| l.iter().any(|v| v["id"] == m.api_model_id)))
            {
                break;
            }
            thread::sleep(Duration::from_millis(180));
        }
        t.progress("warmup");
        let warmup = json!({"model":m.api_model_id,"messages":[{"role":"user","content":if m.anis(){"おはよう。"}else{"Good morning."}}],"max_tokens":2,"stream":false});
        let mut res = gateway::agent(60)
            .post(format!("http://127.0.0.1:{port}/v1/chat/completions"))
            .send_json(warmup)
            .context("모델 예열 실패")?;
        let result: Value = res.body_mut().read_json()?;
        ensure!(result["choices"].is_array(), "모델을 준비하지 못했습니다.");
        t.check()?;
        owned.running()?;
        *retry_engine = false;
        drop(probe);
        let _gateway = Gateway::open(self.port, port, m.plamo())?;
        if updated {
            let _ = t.tx.send(Event::Changed(crate::install::Change::Runtime(
                self.runtime.clone(),
                false,
            )));
        }
        let _ = t.tx.send(Event::Ready(None));
        owned.wait(t)
    }
}

pub fn is_account_file(p: &Path) -> bool {
    p.extension().is_some_and(|ext| ext == "json")
        && crate::catalog::regular_file(p)
        && fs::read(p)
            .ok()
            .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
            .is_some_and(|v| v["type"] == "codex")
}
pub fn logged_in(root: &Path) -> bool {
    fs::read_dir(root.join("account/auth"))
        .is_ok_and(|mut entries| entries.any(|x| x.is_ok_and(|e| is_account_file(&e.path()))))
}
pub enum AccountAction {
    Login,
    Start,
    Check,
}
struct ConfigFile(std::path::PathBuf);
impl Drop for ConfigFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
pub fn account(paths: &Locations, t: &Task, action: AccountAction, port: u16) -> Result<()> {
    let login = matches!(action, AccountAction::Login);
    let check = matches!(action, AccountAction::Check);
    if !login && !check {
        ensure!(logged_in(&paths.root), "먼저 ChatGPT에 로그인하세요.")
    }
    let guard = TcpListener::bind(("127.0.0.1", port)).context("라우터 포트 사용 중")?;
    let exe = t.runtime(paths, &router(), "cli-proxy-api.exe")?;
    t.check()?;
    let dir = paths
        .root
        .join(if check { "test-account" } else { "account" });
    let auth = dir.join("auth");
    fs::create_dir_all(&auth)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("session.lock"))?;
    lock.try_lock().context("다른 라우터가 사용 중입니다.")?;
    let key = local_key(&dir)?;
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("account.failed"))?;
    let session = crate::account::Session {
        port,
        api: key.clone(),
        management: bytes.iter().map(|b| format!("{b:02x}")).collect(),
    };
    let config = json!({"config-version":8,"server":{"host":"127.0.0.1","port":port,"commercial-mode":true,"discovery":{"enabled":false}},
        "management":{"allow-remote":false,"secret-key":session.management,"disable-control-panel":true,"disable-auto-update-panel":true},
        "access":{"api-keys":[key]},"oauth":{"auth-dir":auth.to_string_lossy().replace('\\',"/")},
        "routing":{"strategy":"fill-first","retry":{"request-retry":0,"max-retry-credentials":1}},
        "observability":{"logs":{"debug":false,"logging-to-file":false,"request-log":false},"usage":{"usage-statistics-enabled":false}}});
    let file = ConfigFile(dir.join("config.yaml"));
    fs::write(&file.0, serde_json::to_vec(&config)?)?;
    let mut cmd = Command::new(&exe);
    cmd.current_dir(&dir)
        .arg("-config")
        .arg(&file.0)
        .arg("-local-model")
        .stderr(Stdio::null());
    for (k, _) in std::env::vars_os() {
        let name = k.to_string_lossy().to_uppercase();
        if ["PGSTORE", "GITSTORE", "OBJECTSTORE"]
            .iter()
            .any(|p| name.starts_with(p))
            || matches!(
                name.as_str(),
                "HOME_JWT" | "DEPLOY" | "MANAGEMENT_PASSWORD" | "GITHUB_TOKEN" | "WRITABLE_PATH"
            )
        {
            cmd.env_remove(k);
        }
    }
    if login {
        cmd.arg("-codex-login");
        t.progress("browser");
    } else {
        t.progress("account.preparing");
    }
    drop(guard);
    let mut owned = OwnedServer::spawn(&mut cmd)?;
    let start = Instant::now();
    let client = gateway::agent(3);
    loop {
        t.check()?;
        if login {
            if let Some(exit) = owned.child.try_wait()? {
                ensure!(
                    exit.success() && logged_in(&paths.root),
                    "로그인을 완료하지 못했습니다."
                );
                return Ok(());
            }
            ensure!(
                start.elapsed().as_secs() < 300,
                "로그인 시간이 만료되었습니다."
            );
        } else {
            owned.running()?;
            ensure!(
                start.elapsed().as_secs() < 25,
                "라우터에 연결하지 못했습니다."
            );
            let url = format!("http://127.0.0.1:{port}/v1/models");
            if let Ok(mut res) = client
                .get(&url)
                .header("Authorization", format!("Bearer {key}"))
                .call()
            {
                let result: Value = res.body_mut().read_json()?;
                let data = result["data"].as_array().context("모델 목록 오류")?;
                if check {
                    ensure!(
                        session.accounts()?["files"]
                            .as_array()
                            .is_some_and(|a| a.is_empty()),
                        "account.failed"
                    );
                    ensure!(
                        data.is_empty()
                            && matches!(client.get(url).call(), Err(ureq::Error::StatusCode(401))),
                        "API 인증 확인 실패"
                    );
                    return Ok(());
                }
                ensure!(
                    data.iter().any(|v| v["id"] == DEFAULT_GPT),
                    "계정에서 기본 모델을 사용할 수 없습니다."
                );
                let _ = t.tx.send(Event::Ready(Some(session)));
                return owned.wait(t);
            }
        }
        thread::sleep(Duration::from_millis(180));
    }
}
fn local_key(dir: &Path) -> Result<String> {
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let file = dir.join("api-key.dpapi");
    let new = !file.exists();
    let mut input = if new {
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("로컬 키 생성 실패"))?;
        bytes
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
            .into_bytes()
    } else {
        fs::read(&file)?
    };
    let data = CRYPT_INTEGER_BLOB {
        cbData: input.len().try_into()?,
        pbData: input.as_mut_ptr(),
    };
    let mut result = CRYPT_INTEGER_BLOB::default();
    // SAFETY: data borrows input throughout, DPAPI allocates result on success, released below via LocalFree.
    let output = unsafe {
        let ok = if new {
            CryptProtectData(
                &data,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut result,
            )
        } else {
            CryptUnprotectData(
                &data,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut result,
            )
        };
        ensure!(
            ok != 0 && !result.pbData.is_null(),
            "Windows에서 로컬 키를 처리하지 못했습니다."
        );
        let b = std::slice::from_raw_parts(result.pbData, result.cbData as usize).to_owned();
        LocalFree(result.pbData.cast());
        b
    };
    let key = if new {
        fs::write(file, output)?;
        input
    } else {
        output
    };
    ensure!(
        key.len() == 64 && key.iter().all(u8::is_ascii_hexdigit),
        "잘못된 로컬 키"
    );
    Ok(String::from_utf8(key)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "runs the official router with an isolated empty account directory"]
    fn isolated_router() -> Result<()> {
        let d = tempfile::tempdir()?;
        let dirs = Locations::new(d.path().to_owned())?;
        let task = Task {
            tx: std::sync::mpsc::channel().0,
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        };
        let port = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
        account(&dirs, &task, AccountAction::Check, port)?;
        assert!(!d.path().join("test-account/config.yaml").exists());
        Ok(())
    }
    #[test]
    #[ignore = "starts the previously installed small GGUF after a simulated engine failure"]
    fn broken_candidate_rolls_back_before_ready() -> Result<()> {
        use crate::{catalog::Catalog, install::Change};
        use sha2::{Digest, Sha256};
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        };
        let dir = tempfile::tempdir()?;
        let dirs = Locations::new(dir.path().to_owned())?;
        let c = Catalog::load()?;
        let m = c
            .models
            .iter()
            .find(|m| m.id == "plamo-3-translate-2b")
            .unwrap()
            .clone();
        ensure!(dirs.ready(&m, &Options::default()), "local model required");
        let data = b"not a valid release archive";
        let mut runtime = c.runtime.clone();
        runtime.version = "b99999".into();
        runtime.sha256 = format!("{:x}", Sha256::digest(data));
        runtime.bytes = data.len() as u64;
        let root = dir.path().join("engines");
        fs::create_dir_all(&root)?;
        fs::write(root.join(format!("{}.zip", runtime.sha256)), data)?;
        let port = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
        let launch = Launch {
            m,
            opt: Options::default(),
            runtime,
            port,
        };
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let task = Task {
            tx,
            cancel: cancel.clone(),
        };
        let expected = c.runtime.version.clone();
        let h = thread::spawn(move || launch.start(&dirs, &task, c.runtime, false));
        let mut restored = false;
        let mut ready = false;
        while let Ok(event) = rx.recv_timeout(Duration::from_secs(90)) {
            match event {
                Event::Changed(Change::Runtime(r, true)) => restored = r.version == expected,
                Event::Ready(_) => {
                    ready = true;
                    break;
                }
                _ => {}
            }
        }
        cancel.store(true, Ordering::Relaxed);
        h.join().unwrap()?;
        ensure!(restored && ready, "fallback failed");
        Ok(())
    }
    #[test]
    fn automatic_gpu_and_cache_keep_mtp_and_context() {
        let m = &crate::catalog::Catalog::load().unwrap().models[0];
        let mut cmd = Command::new("llama-server.exe");
        arguments(
            &mut cmd,
            m,
            &Options::default(),
            Path::new("model"),
            Some(Path::new("draft")),
            7777,
        );
        let args: Vec<_> = cmd.get_args().collect();
        for pair in [
            ["--spec-type", "draft-mtp"],
            ["--fit", "on"],
            ["--n-gpu-layers", "auto"],
            ["--cache-type-k", "q8_0"],
            ["--cache-type-v", "q8_0"],
            ["--ctx-size", "8192"],
            ["--host", "127.0.0.1"],
        ] {
            assert!(args.windows(2).any(|w| w == pair))
        }
    }
}
