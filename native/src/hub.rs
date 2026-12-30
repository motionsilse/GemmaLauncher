use crate::catalog::{Artifact, Model, Resources};
use anyhow::{Context, Result, ensure};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{io::Read, time::Duration};

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Remote {
    repo: String,
    revision: String,
    path: String,
    bytes: u64,
    digest: String,
}
fn repository(input: &str) -> Result<&str> {
    let value = input.trim().trim_end_matches('/');
    let repo = value
        .strip_prefix("https://huggingface.co/")
        .unwrap_or(value);
    ensure!(
        repo.split('/').count() == 2
            && repo.split('/').all(|s| !s.is_empty()
                && s.len() <= 96
                && !s.starts_with('.')
                && !s.ends_with('.')
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))),
        "engine.library.hfUrl"
    );
    Ok(repo)
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|c| c.is_ascii_hexdigit())
}
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(25)))
        .build()
        .new_agent()
}
fn failure(error: ureq::Error) -> anyhow::Error {
    match error {
        ureq::Error::StatusCode(401 | 403) => anyhow::anyhow!("engine.library.hfAccess"),
        _ => anyhow::anyhow!("engine.library.hfMetadata"),
    }
}
pub fn files(input: &str) -> Result<Vec<Remote>> {
    let repo = repository(input)?;
    let mut list = metadata(repo)?;
    list.retain(|f| !f.is_draft());
    ensure!(!list.is_empty(), "engine.library.hfNoFiles");
    Ok(list)
}
pub(crate) fn metadata(repo: &str) -> Result<Vec<Remote>> {
    ensure!(repository(repo)? == repo, "engine.library.hfUrl");
    let mut res = agent()
        .get(format!(
            "https://huggingface.co/api/models/{repo}?blobs=true"
        ))
        .call()
        .map_err(failure)?;
    let data: Value = res
        .body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .read_json()
        .context("engine.library.hfMetadata")?;
    parse(repo, &data)
}
fn parse(repo: &str, data: &Value) -> Result<Vec<Remote>> {
    ensure!(
        data["gated"].as_str().is_none() && data["gated"] != true,
        "engine.library.hfAccess"
    );
    let rev = data["sha"].as_str().context("engine.library.hfMetadata")?;
    ensure!(hex(rev, 40), "engine.library.hfMetadata");
    let mut list = Vec::new();
    for row in data["siblings"]
        .as_array()
        .context("engine.library.hfMetadata")?
    {
        let Some(path) = row["rfilename"].as_str() else {
            continue;
        };
        let Some(bytes) = row["lfs"]["size"].as_u64() else {
            continue;
        };
        let Some(hash) = row["lfs"]["sha256"].as_str() else {
            continue;
        };
        let f = Remote {
            repo: repo.into(),
            revision: rev.into(),
            path: path.into(),
            bytes,
            digest: hash.to_ascii_lowercase(),
        };
        if f.valid() {
            list.push(f)
        }
    }
    ensure!(!list.is_empty(), "engine.library.hfNoFiles");
    list.sort_by(|a, b| a.bytes.cmp(&b.bytes).then(a.path.cmp(&b.path)));
    Ok(list)
}
impl Remote {
    fn is_draft(&self) -> bool {
        let name = self.path.to_ascii_lowercase();
        name.contains("mtp-") || name.contains("-mtp.") || name.contains("draft")
    }
    pub(crate) fn upgrade(&self, path: &str, a: &Artifact) -> Option<Artifact> {
        if self.path != path || self.digest == a.sha256 {
            return None;
        }
        Some(Artifact {
            url: self.url(),
            sha256: self.digest.clone(),
            bytes: self.bytes,
            ..a.clone()
        })
    }
    fn valid(&self) -> bool {
        let name = self.path.to_ascii_lowercase();
        repository(&self.repo).is_ok_and(|s| s == self.repo)
            && hex(&self.revision, 40)
            && hex(&self.digest, 64)
            && self.bytes >= 24
            && self.bytes < 1 << 48
            && self.path.len() <= 768
            && name.ends_with(".gguf")
            && !["mmproj", "-of-0", "-of-1"]
                .iter()
                .any(|p| name.contains(p))
            && self.path.split('/').all(|part| {
                !part.is_empty()
                    && part != "."
                    && part != ".."
                    && !part.contains(['\\', ':'])
                    && !part.chars().any(char::is_control)
            })
    }
    fn url(&self) -> String {
        const ESCAPE: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
            .remove(b'.')
            .remove(b'_')
            .remove(b'-')
            .remove(b'~');
        let path = self
            .path
            .split('/')
            .map(|s| utf8_percent_encode(s, ESCAPE).to_string())
            .collect::<Vec<_>>()
            .join("/");
        format!(
            "https://huggingface.co/{}/resolve/{}/{path}",
            self.repo, self.revision
        )
    }
    pub fn label(&self) -> String {
        format!("{:.2} GB    {}", self.bytes as f64 / 1e9, self.path)
    }
    pub fn inspect(&self) -> Result<()> {
        ensure!(self.valid(), "engine.library.hfMetadata");
        let mut res = agent()
            .get(self.url())
            .header("Range", "bytes=0-23")
            .header("Accept-Encoding", "identity")
            .call()
            .map_err(failure)?;
        ensure!(
            res.status() == 206
                && res
                    .headers()
                    .get("Content-Range")
                    .and_then(|h| h.to_str().ok())
                    .is_some_and(|s| s == format!("bytes 0-23/{}", self.bytes)),
            "engine.library.hfRange"
        );
        let mut header = [0; 24];
        res.body_mut()
            .as_reader()
            .read_exact(&mut header)
            .context("engine.library.invalidGguf")?;
        ensure!(
            &header[..4] == b"GGUF"
                && matches!(&header[4..8], [2 | 3, 0, 0, 0])
                && header[8..16] != [0; 8]
                && header[16..] != [0; 8],
            "engine.library.invalidGguf"
        );
        Ok(())
    }
    pub fn id(&self) -> String {
        format!("hf-{}", self.digest.chars().take(20).collect::<String>())
    }
    pub fn model(&self, base: &Model) -> Result<Model> {
        ensure!(self.valid(), "engine.library.hfMetadata");
        let mut m = base.clone();
        m.id = self.id();
        m.api_model_id = m.id.clone();
        m.display_name = self.path.rsplit('/').next().unwrap_or_default().to_owned();
        m.display_name.truncate(m.display_name.len() - 5);
        m.source_url = format!("https://huggingface.co/{}", self.repo);
        m.license_url = format!("{}/blob/{}/README.md", m.source_url, self.revision);
        m.architecture = "gguf".into();
        m.path = None;
        m.profile.mtp_draft_max = 0;
        m.profile.lazy = "auto".into();
        m.resources = Resources {
            ram_max_gb: 0.,
            vram_max_gb: 0.,
        };
        m.artifacts = vec![Artifact {
            version: String::new(),
            filename: format!("{}.gguf", m.id),
            url: self.url(),
            sha256: self.digest.clone(),
            bytes: self.bytes,
        }];
        Ok(m)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repo_and_artifact_validation() {
        assert_eq!(
            repository(" https://huggingface.co/a/b.c/ ").unwrap(),
            "a/b.c"
        );
        for bad in [
            "a",
            "a/..",
            "a/b#x",
            "https://elsewhere.example/a/b",
            "a/b?foo",
            "a/b/c",
        ] {
            assert!(repository(bad).is_err())
        }
        let rows=["README","sub/a b.gguf","../b.gguf","mmproj.gguf","q-00001-of-00002.gguf"].map(|path|serde_json::json!({"rfilename":path,"lfs":{"size":1024,"sha256":"e".repeat(64)}}));
        let list = parse(
            "a/b",
            &serde_json::json!({"sha":"a".repeat(40),"siblings":rows}),
        )
        .unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].url().ends_with("/sub/a%20b.gguf"));
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::state::State::new(dir.path().to_owned()).unwrap();
        app.add_remote(list[0].clone()).unwrap();
        app.add_remote(list[0].clone()).unwrap();
        let mut app = crate::state::State::new(dir.path().to_owned()).unwrap();
        assert_eq!(app.prefs.remote.len(), 1);
        assert_eq!(app.m().display_name, "a b");
        assert!(!app.m().supports_mtp());
        app.change(crate::state::Action::Unlink, 0).unwrap();
        assert!(app.prefs.remote.is_empty());
    }
    #[test]
    #[ignore = "uses the public Hugging Face catalog"]
    fn public_gguf() {
        let files = files("pfnet/plamo-3-translate-2b-GGUF").unwrap();
        files[0].inspect().unwrap();
    }
}
