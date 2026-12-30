use crate::catalog::{Artifact, Locations, Model};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    time::Duration,
};
use zip::ZipArchive;

pub enum Event {
    Changed(Change),
    Progress(String),
    Ready(Option<crate::account::Session>),
    End(Result<()>),
}
pub enum Change {
    Model(crate::model_updates::Replacement),
    Runtime(Artifact, bool),
}
pub struct Task {
    pub tx: Sender<Event>,
    pub cancel: Arc<AtomicBool>,
}
impl Task {
    pub fn progress(&self, s: impl Into<String>) {
        let _ = self.tx.send(Event::Progress(s.into()));
    }
    pub fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    pub fn check(&self) -> Result<()> {
        ensure!(!self.stopped(), "취소됨");
        Ok(())
    }
    fn hash(&self, mut input: impl Read) -> Result<String> {
        let mut buf = vec![0u8; 512 * 1024];
        let mut digest = Sha256::new();
        loop {
            self.check()?;
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            digest.update(&buf[..n]);
        }
        Ok(format!("{:x}", digest.finalize()))
    }
    pub(crate) fn matches(&self, path: &Path, a: &Artifact) -> Result<bool> {
        if !path.is_file() || fs::metadata(path)?.len() != a.bytes {
            return Ok(false);
        }
        self.progress("verify");
        Ok(self.hash(File::open(path)?)? == a.sha256)
    }
    pub fn model(&self, paths: &Locations, m: &Model, a: &Artifact) -> Result<PathBuf> {
        if let Some(p) = paths.locate(m, a)
            && (m.path.is_some() || self.matches(&p, a)?)
        {
            return Ok(p);
        }
        ensure!(!m.anis() && m.path.is_none(), "설치된 모델을 확인하세요.");
        let dst = paths.destination(m, a);
        self.download(&dst, a, "GGUF")?;
        Ok(dst)
    }
    pub(crate) fn download(&self, path: &Path, a: &Artifact, label: &str) -> Result<()> {
        self.fetch(path, a, label, None)
    }
    pub(crate) fn fetch(
        &self,
        path: &Path,
        a: &Artifact,
        label: &str,
        auth: Option<&str>,
    ) -> Result<()> {
        ensure!(
            a.url.starts_with("https://") && a.sha256.len() == 64,
            "잘못된 배포 정보"
        );
        fs::create_dir_all(path.parent().context("저장 경로 오류")?)?;
        let part = path.with_extension("part");
        let agent = ureq::Agent::config_builder()
            .https_only(true)
            .redirect_auth_headers(ureq::config::RedirectAuthHeaders::Never)
            .timeout_connect(Some(Duration::from_secs(12)))
            .timeout_recv_response(Some(Duration::from_secs(25)))
            .timeout_recv_body(Some(Duration::from_secs(20)))
            .build()
            .new_agent();
        for attempt in 0..3 {
            self.check()?;
            let start = part.metadata().map_or(0, |f| f.len());
            if start == a.bytes && self.matches(&part, a)? {
                fs::rename(&part, path)?;
                return Ok(());
            }
            let offset = if start < a.bytes { start } else { 0 };
            self.progress("status.preparing");
            let mut req = agent.get(&a.url).header("Accept-Encoding", "identity");
            if let Some(token) = auth {
                ensure!(
                    a.url
                        .starts_with("https://huggingface.co/jintigers/anis-trans/resolve/"),
                    "invalid model origin"
                );
                req = req.header("Authorization", format!("Bearer {token}"));
            }
            if offset > 0 {
                req = req.header("Range", format!("bytes={offset}-"));
            }
            let mut res = match req.call() {
                Err(ureq::Error::StatusCode(401 | 403)) if auth.is_some() => {
                    bail!("anis.oauthAccessDenied")
                }
                Err(ureq::Error::StatusCode(401 | 403))
                    if a.url.starts_with("https://huggingface.co/") =>
                {
                    bail!("engine.library.hfAccess")
                }
                result => result.context("다운로드 서버에 연결하지 못했습니다.")?,
            };
            let append = res.status() == 206;
            if append {
                ensure!(
                    res.headers()
                        .get("content-range")
                        .and_then(|v| v.to_str().ok())
                        .is_some_and(|v| v.starts_with(&format!("bytes {offset}-"))),
                    "이어받기 범위 오류"
                )
            } else {
                ensure!(res.status() == 200, "다운로드 응답 오류")
            }
            let mut out = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(!append)
                .append(append)
                .open(&part)?;
            let mut buf = vec![0u8; 256 * 1024];
            let mut current = if append { offset } else { 0 };
            let mut last = 101;
            let mut reader = res.body_mut().as_reader();
            loop {
                self.check()?;
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        current += n as u64;
                        ensure!(current <= a.bytes, "파일 크기가 배포 정보와 다릅니다.");
                        out.write_all(&buf[..n])?;
                        let pct = current * 100 / a.bytes;
                        if pct != last {
                            last = pct;
                            self.progress(format!("{label}:{pct}"))
                        }
                    }
                    Err(_) if attempt < 2 => break,
                    Err(e) => return Err(e.into()),
                }
            }
            out.sync_all()?;
            drop(out);
            if current == a.bytes {
                ensure!(
                    self.matches(&part, a)?,
                    "다운로드한 파일의 SHA-256이 다릅니다."
                );
                fs::rename(&part, path)?;
                return Ok(());
            }
        }
        bail!("다운로드가 중단되었습니다. 다시 시도하면 이어받습니다.")
    }
    pub fn runtime(&self, paths: &Locations, a: &Artifact, exe: &str) -> Result<PathBuf> {
        let root = paths.root.join("engines");
        let archive = root.join(format!("{}.zip", a.sha256));
        let existing = paths
            .old
            .join("runtime/downloads")
            .join(format!("{}.zip", a.sha256));
        let src = if self.matches(&existing, a)? {
            existing
        } else {
            if !self.matches(&archive, a)? {
                self.download(&archive, a, "engine")?
            }
            archive
        };
        self.progress("verify");
        let folder = root.join(format!("{}-{}", a.version, &a.sha256[..12]));
        fs::create_dir_all(&folder)?;
        let mut zip = ZipArchive::new(File::open(src)?)?;
        let mut names = Vec::with_capacity(zip.len());
        for i in 0..zip.len() {
            self.check()?;
            let mut entry = zip.by_index(i)?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.enclosed_name().context("잘못된 압축 파일 경로")?;
            ensure!(
                name.components().count() == 1 && !entry.is_symlink(),
                "지원하지 않는 압축 형식"
            );
            let dst = folder.join(&name);
            names.push(name);
            if dst.is_file() && dst.metadata()?.len() == entry.size() {
                let hash = self.hash(&mut entry)?;
                if self.hash(File::open(&dst)?)? == hash {
                    continue;
                }
                drop(entry);
                entry = zip.by_index(i)?;
            }
            let tmp = dst.with_extension("unpacking");
            let mut file = File::create(&tmp)?;
            let size = io::copy(&mut entry, &mut file)?;
            ensure!(size == entry.size(), "실행 엔진 압축 해제 실패");
            drop(file);
            fs::rename(tmp, &dst)?;
        }
        ensure!(
            names.iter().any(|n| n == Path::new(exe)),
            "실행 파일이 없습니다."
        );
        if exe == "llama-server.exe" {
            ensure!(
                names.iter().any(|n| n == Path::new("ggml-vulkan.dll")),
                "Vulkan 라이브러리가 없습니다."
            )
        } else if exe == "cli-proxy-api.exe" {
            ensure!(
                self.hash(File::open(folder.join(exe))?)?
                    == "8e54dde2292aac6ab70b31dd664b04f5e22932a87a5ece1a862c471030cb5073",
                "라우터 검증 실패"
            );
        }
        Ok(folder.join(exe))
    }
}
