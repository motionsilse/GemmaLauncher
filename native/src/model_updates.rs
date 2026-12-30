use crate::{
    catalog::{Artifact, Locations, Model, Prefs, regular_file},
    hub,
    install::Task,
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};
fn origin(a: &Artifact) -> Option<(&str, String)> {
    let (repo, rest) = a
        .url
        .strip_prefix("https://huggingface.co/")?
        .split_once("/resolve/")?;
    let (rev, path) = rest.split_once('/')?;
    if rev.len() != 40 || !rev.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some((
        repo,
        percent_encoding::percent_decode_str(path)
            .decode_utf8()
            .ok()?
            .into_owned(),
    ))
}
pub fn valid(m: &Model, files: &[Artifact]) -> bool {
    !m.anis()
        && m.path.is_none()
        && m.artifacts.len() == files.len()
        && m.artifacts.iter().zip(files).all(|(a, b)| {
            origin(a).is_some()
                && origin(a) == origin(b)
                && b.filename == a.filename
                && b.bytes >= 24
                && b.sha256.len() == 64
                && b.sha256.bytes().all(|c| c.is_ascii_hexdigit())
        })
}
fn latest(m: &Model) -> Result<Option<Vec<Artifact>>> {
    let mut repos = HashMap::new();
    let mut files = m.artifacts.clone();
    for file in &mut files {
        let (repo, path) = origin(file).context("source")?;
        if !repos.contains_key(repo) {
            repos.insert(repo.to_string(), hub::metadata(repo)?);
        }
        if let Some(new) = repos[repo].iter().find_map(|v| v.upgrade(&path, file)) {
            *file = new
        }
    }
    Ok((valid(m, &files) && files != m.artifacts).then_some(files))
}
type Check = Receiver<(String, Result<Option<Vec<Artifact>>>)>;
#[derive(Default)]
pub struct Checks {
    pending: Vec<Check>,
    checked: HashSet<String>,
    pub available: HashMap<String, Vec<Artifact>>,
}
impl Checks {
    pub fn check(&mut self, m: &Model) {
        if m.path.is_some() || m.anis() || self.checked.contains(&m.id) || self.pending.len() >= 4 {
            return;
        }
        self.checked.insert(m.id.clone());
        let model = m.clone();
        let (tx, rx) = mpsc::channel();
        self.pending.push(rx);
        thread::spawn(move || {
            let result = latest(&model);
            let _ = tx.send((model.id, result));
        });
    }
    pub fn active(&self) -> bool {
        !self.pending.is_empty()
    }
    pub fn poll(&mut self) -> bool {
        let n = self.pending.len();
        self.pending.retain(|rx| match rx.try_recv() {
            Ok((id, Ok(Some(files)))) => {
                self.available.insert(id, files);
                false
            }
            Ok((id, Err(_))) => {
                self.checked.remove(&id);
                false
            }
            Err(TryRecvError::Empty) => true,
            _ => false,
        });
        n != self.pending.len()
    }
}
pub struct Replacement {
    pub id: String,
    files: Vec<Artifact>,
    old: Vec<PathBuf>,
}
pub fn prepare(
    m: &Model,
    files: Vec<Artifact>,
    paths: &Locations,
    t: &Task,
) -> Result<Replacement> {
    ensure!(valid(m, &files), "source");
    let mut old = Vec::new();
    for (before, after) in m.artifacts.iter().zip(&files) {
        if before == after {
            continue;
        }
        let path = paths.destination(m, after);
        let previous = paths.destination(m, before);
        ensure!(previous != path, "version conflict");
        // Always stage replacements under a new managed path, even with an external file of the same size.
        if !t.matches(&path, after)? {
            t.download(&path, after, "GGUF")?
        }
        let mut header = [0; 8];
        std::fs::File::open(&path)?.read_exact(&mut header)?;
        ensure!(
            &header[..4] == b"GGUF" && matches!(&header[4..], [2 | 3, 0, 0, 0]),
            "engine.library.invalidGguf"
        );
        if regular_file(&previous) && t.matches(&previous, before)? {
            old.push(previous)
        }
    }
    t.check()?;
    Ok(Replacement {
        id: m.id.clone(),
        files,
        old,
    })
}
impl Replacement {
    pub fn apply(
        self,
        m: &mut Model,
        prefs: &mut Prefs,
        paths: &Locations,
    ) -> Result<Vec<PathBuf>> {
        ensure!(m.id == self.id && valid(m, &self.files), "model changed");
        let before = prefs
            .model_versions
            .insert(self.id.clone(), self.files.clone());
        if let Err(e) = prefs.save(&paths.root) {
            prefs.model_versions.remove(&self.id);
            if let Some(prior) = before {
                prefs.model_versions.insert(self.id, prior);
            }
            return Err(e);
        }
        m.artifacts = self.files;
        Ok(self.old)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use sha2::{Digest, Sha256};
    use std::{
        fs,
        sync::{Arc, atomic::AtomicBool},
    };
    #[test]
    fn upgrades_preserve_external_files_and_stay_atomic() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut m = Catalog::load()?.models[0].clone();
        let paths = Locations::new(dir.path().to_owned())?;
        let t = Task {
            tx: mpsc::channel().0,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        let mut next = m.artifacts.clone();
        let mut prefs = Prefs::default();
        for (i, (a, b)) in m.artifacts.iter_mut().zip(&mut next).enumerate() {
            for (j, f) in [a, b].into_iter().enumerate() {
                let mut data = b"GGUF\x03\0\0\0".to_vec();
                data.resize(48, (i * 2 + j) as u8);
                f.bytes = data.len() as u64;
                f.sha256 = format!("{:x}", Sha256::digest(&data));
            }
        }
        let first = paths.destination(&m, &m.artifacts[0]);
        for (i, a) in m.artifacts.iter().chain(&next).enumerate() {
            if i == 1 {
                continue;
            }
            let path = paths.destination(&m, a);
            fs::create_dir_all(path.parent().unwrap())?;
            let mut data = b"GGUF\x03\0\0\0".to_vec();
            data.resize(48, [0, 2, 1, 3][i]);
            fs::write(path, data)?;
        }
        let mut other = next.clone();
        other[0].url = other[0].url.replace("huggingface.co", "example.com");
        assert!(!valid(&m, &other));
        let result = prepare(&m, next.clone(), &paths, &t)?;
        assert!(first.exists() && prefs.model_versions.is_empty());
        let old = result.apply(&mut m, &mut prefs, &paths)?;
        assert_eq!(old, vec![first]);
        assert_eq!(Prefs::load(dir.path())?.model_versions[&m.id], next);
        Ok(())
    }
    #[test]
    #[ignore = "uses public catalog metadata"]
    fn bundled_updates() -> Result<()> {
        for m in Catalog::load()?.models.iter().filter(|m| !m.anis()) {
            println!("{} changed {}", m.id, latest(m)?.is_some());
        }
        Ok(())
    }
}
