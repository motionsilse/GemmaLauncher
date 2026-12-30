use crate::{
    catalog::{Artifact, Locations, Model, regular_file},
    engine, hf_auth,
    install::Task,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};
const REV: &str = "c99c0367790cb82e76bb4edc948b5d6353e29454";
const SOURCE: &str = "1165f0cda25a9afdd0c8e0491038e949d9446e6e";
const SOURCE_HASH: &str = "ef664aa5d77ff53bb8c0d57c2d4188b474c86ace0f61a6c5d4ea88c1027b19f9";
const RUNTIME: &str = "runtime/anis-1165f0cda25a";
const PYTHON: &str = "environment/Scripts/python.exe";
const LOCK: &str = include_str!("anis-requirements.txt");
const PROBE: &str = "import sys,ctranslate2,sentencepiece,numpy,yaml;assert sys.version_info[:3]==(3,12,12);assert ctranslate2.__version__=='4.8.5';assert sentencepiece.__version__=='0.2.3';assert numpy.__version__=='2.4.3';assert yaml.__version__=='6.0.3'";
const SUPPORT: [(&str, u64, &str); 3] = [
    (
        "ct2/config.json",
        224,
        "8b3cd546ae4b67f83451185921cfef35ccf485246f30fe01a68bb2928f33b903",
    ),
    (
        "ct2/shared_vocabulary.json",
        354853,
        "6e87d59a609b87959e8fe8a5fda75a6617a44efe8a82876b5d233015ec0aff4d",
    ),
    (
        "tokenizer.model",
        275719,
        "32a11bc0c1c45a477d4a4cdbc0dbc04935063b849e25a7c5d94f1294a1e3a15c",
    ),
];
fn files(m: &Model) -> Vec<Artifact> {
    let mut list: Vec<_> = SUPPORT
        .iter()
        .map(|&(filename, bytes, hash)| Artifact {
            filename: filename.into(),
            bytes,
            sha256: hash.into(),
            version: String::new(),
            url: format!("https://huggingface.co/jintigers/anis-trans/resolve/{REV}/{filename}"),
        })
        .collect();
    let mut weights = m.artifacts[0].clone();
    weights.filename = "ct2/model.bin".into();
    list.push(weights);
    list
}
fn destination(root: &Path) -> PathBuf {
    root.join("models/anis-trans").join(REV)
}
pub fn managed(paths: &Locations, m: &Model) -> Vec<PathBuf> {
    files(m)
        .into_iter()
        .flat_map(|a| {
            let f = destination(&paths.root).join(a.filename);
            [f.with_extension("part"), f]
        })
        .filter(|p| regular_file(p))
        .collect()
}
pub fn find_folder(root: &Path, m: &Model) -> Option<PathBuf> {
    [root.to_owned(), root.join("model")].into_iter().find(|d| {
        files(m).iter().all(|a| {
            d.join(&a.filename)
                .metadata()
                .is_ok_and(|meta| meta.is_file() && meta.len() == a.bytes)
        })
    })
}
pub fn locate(paths: &Locations, m: &Model) -> Option<PathBuf> {
    paths
        .anis_folder
        .iter()
        .cloned()
        .chain([destination(&paths.root)])
        .chain(
            paths.inherited["AnisModelFolder"]
                .as_str()
                .map(PathBuf::from),
        )
        .chain([destination(&paths.old)])
        .find_map(|p| find_folder(&p, m))
}
pub fn model(paths: &Locations, m: &Model, t: &Task) -> Result<PathBuf> {
    let list = files(m);
    if let Some(folder) = locate(paths, m) {
        let mut valid = true;
        for a in &list {
            if !t.matches(&folder.join(&a.filename), a)? {
                valid = false;
                break;
            }
        }
        if valid {
            return Ok(folder);
        }
    }
    let root = destination(&paths.root);
    let mut token = None;
    for a in &list {
        let path = root.join(&a.filename);
        if t.matches(&path, a)? {
            continue;
        }
        // Only request browser authorization when a required file is missing.
        if token.is_none() {
            token = Some(hf_auth::login(t)?)
        }
        t.fetch(&path, a, "ANIS", token.as_deref())?;
    }
    Ok(root)
}
fn extract(path: &Path, source: &Path, t: &Task) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(path)?)?;
    let top = format!("anis-trans-{SOURCE}");
    let mut total = 0;
    for i in 0..zip.len() {
        t.check()?;
        let mut f = zip.by_index(i)?;
        if f.is_dir() {
            continue;
        }
        ensure!(
            !f.is_symlink() && f.size() <= 2_000_000,
            "engine.anis.invalidSource"
        );
        total += f.size();
        ensure!(total <= 20_000_000, "engine.anis.invalidSource");
        let name = f.enclosed_name().context("engine.anis.invalidSource")?;
        let out = source.join(name.strip_prefix(&top)?);
        fs::create_dir_all(out.parent().context("engine.anis.invalidSource")?)?;
        let mut dest = fs::File::create(out)?;
        ensure!(
            io::copy(&mut f, &mut dest)? == f.size(),
            "engine.anis.invalidSource"
        );
    }
    ensure!(
        source.join("src/anis_trans/server.py").is_file(),
        "engine.anis.invalidSource"
    );
    Ok(())
}
fn run(cmd: &mut Command, root: &Path, t: &Task) -> Result<()> {
    cmd.current_dir(root)
        .env_remove("PYTHONHOME")
        .env_remove("PYTHONPATH")
        .env("UV_PYTHON_INSTALL_DIR", root.join("python"))
        .env("UV_PYTHON_BIN_DIR", root.join("bin"))
        .env("UV_CACHE_DIR", root.join("cache"))
        .env("UV_NO_PROGRESS", "1")
        .stderr(fs::File::create(root.join("anis-prepare.log"))?);
    engine::prepare(cmd, t)
}
pub fn runtime(paths: &Locations, t: &Task) -> Result<(PathBuf, PathBuf)> {
    let root = paths.root.join(RUNTIME);
    let old = paths.old.join(RUNTIME);
    fs::create_dir_all(&root)?;
    let src = Artifact {
        version: SOURCE.into(),
        filename: "official-source.zip".into(),
        bytes: 71071,
        sha256: SOURCE_HASH.into(),
        url: format!("https://codeload.github.com/jintigers/anis-trans/zip/{SOURCE}"),
    };
    let archive = [root.join(&src.filename), old.join(&src.filename)];
    let path = if t.matches(&archive[0], &src)? {
        &archive[0]
    } else if t.matches(&archive[1], &src)? {
        &archive[1]
    } else {
        t.download(&archive[0], &src, "ANIS")?;
        &archive[0]
    };
    let source = root.join("source");
    extract(path, &source, t)?;
    let source = source.join("src");
    let requirements = LOCK.replace("\r\n", "\n");
    let receipt = format!("{SOURCE_HASH}{requirements}");
    t.progress("status.preparing");
    for base in [&root, &old] {
        let python = base.join(PYTHON);
        if python.is_file()
            && fs::read_to_string(base.join("ready.receipt"))
                .is_ok_and(|s| s.replace("\r\n", "\n") == receipt)
            && run(Command::new(&python).args(["-I", "-c", PROBE]), &root, t).is_ok()
        {
            return Ok((python, source));
        }
    }
    t.check()?;
    let package = Artifact {
        version: "uv-0.13.7".into(),
        filename: String::new(),
        bytes: 15236317,
        sha256: "0cdc5b38fe5a8168ed6a25814f5ba43c21d313dd3187314fccb37b7cec46e021".into(),
        url:
            "https://github.com/astral-sh/uv/releases/download/0.13.7/uv-x86_64-pc-windows-msvc.zip"
                .into(),
    };
    let uv = t.runtime(paths, &package, "uv.exe")?;
    let python = root.join(PYTHON);
    t.progress("status.preparing");
    run(
        Command::new(&uv)
            .args([
                "--no-config",
                "venv",
                "--python",
                "3.12.12",
                "--managed-python",
                "--allow-existing",
            ])
            .arg(root.join("environment")),
        &root,
        t,
    )?;
    let lock = root.join("requirements.lock");
    fs::write(&lock, requirements)?;
    run(
        Command::new(&uv)
            .args(["--no-config", "pip", "install", "--python"])
            .arg(&python)
            .args([
                "--index-url",
                "https://pypi.org/simple",
                "--only-binary",
                ":all:",
                "--no-deps",
                "--require-hashes",
                "--reinstall",
                "-r",
            ])
            .arg(lock),
        &root,
        t,
    )?;
    run(Command::new(&python).args(["-I", "-c", PROBE]), &root, t)?;
    t.check()?;
    fs::write(root.join("ready.receipt"), receipt)?;
    Ok((python, source))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        catalog::{Catalog, Options},
        engine::Launch,
        gateway,
        install::Event,
    };
    use std::{
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        time::Duration,
    };
    #[test]
    fn complete_folder_required() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let c = Catalog::load()?;
        let m = c.models.iter().find(|m| m.anis()).unwrap();
        let paths = Locations::new(dir.path().to_owned())?;
        for a in files(m) {
            assert_eq!(a.sha256.len(), 64);
            let f = destination(dir.path()).join(a.filename);
            assert!(find_folder(&destination(dir.path()), m).is_none());
            fs::create_dir_all(f.parent().unwrap())?;
            fs::File::create(f)?.set_len(a.bytes)?;
        }
        assert!(find_folder(&destination(dir.path()), m).is_some());
        assert_eq!(managed(&paths, m).len(), 4);
        Ok(())
    }
    #[test]
    #[ignore = "downloads and installs the isolated ANIS Python runtime"]
    fn new_runtime() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut paths = Locations::new(dir.path().to_owned())?;
        paths.old = dir.path().join("no-old-installation");
        let task = Task {
            tx: mpsc::channel().0,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        let (python, src) = runtime(&paths, &task).inspect_err(|_| {
            if let Ok(log) = fs::read_to_string(dir.path().join(RUNTIME).join("anis-prepare.log")) {
                eprintln!("{}", log.chars().take(500).collect::<String>())
            }
        })?;
        assert!(python.is_file() && src.join("anis_trans/server.py").is_file());
        Ok(())
    }
    #[test]
    #[ignore = "requires existing authorized ANIS files"]
    fn translation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = Locations::new(dir.path().to_owned())?;
        let c = Catalog::load()?;
        let m = c.models.iter().find(|m| m.anis()).unwrap();
        let root = locate(&paths, m).context("ANIS model missing")?;
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let t = Task {
            tx,
            cancel: cancel.clone(),
        };
        for a in files(m) {
            ensure!(
                t.matches(&root.join(&a.filename), &a)?,
                "ANIS mismatch {}",
                a.filename
            )
        }
        let port = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
        let launch = Launch {
            m: m.clone(),
            opt: Options::default(),
            runtime: c.runtime.clone(),
            port,
        };
        let h = std::thread::spawn(move || launch.run(&paths, &t));
        let result = (|| -> Result<()> {
            while !matches!(rx.recv_timeout(Duration::from_secs(120))?, Event::Ready(_)) {}
            let body:serde_json::Value=gateway::agent(25).post(format!("http://127.0.0.1:{port}/v1/chat/completions"))
                .send_json(serde_json::json!({"model":"anis-trans:auto","messages":[{"role":"user","content":"おはようございます。"}],"stream":false}))?.body_mut().read_json()?;
            let text = body["choices"][0]["message"]["content"]
                .as_str()
                .context("ANIS response")?;
            println!("ANIS: {text}");
            ensure!(
                text.chars().any(|c| ('가'..='힣').contains(&c)),
                "Translation failed"
            );
            Ok(())
        })();
        cancel.store(true, Ordering::Relaxed);
        h.join().unwrap()?;
        result
    }
}
