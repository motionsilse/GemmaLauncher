use anyhow::{Context, Result, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::Path,
    time::Duration,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const REPO: &str = "motionsilse/GemmaLauncher";
#[derive(Debug, Clone)]
pub struct Release {
    pub version: String,
    url: String,
    bytes: u64,
    hash: String,
}
fn numbers(value: &str) -> Option<[u32; 3]> {
    let mut it = value.split('.');
    let mut result = [0; 3];
    for x in &mut result {
        let s = it.next()?;
        if !s.bytes().all(|b| b.is_ascii_digit()) || s.len() > 1 && s.starts_with('0') {
            return None;
        }
        *x = s.parse().ok()?;
    }
    it.next().is_none().then_some(result)
}
fn parse(v: &Value, current: &str) -> Option<Release> {
    if v["draft"] != false || v["prerelease"] != false {
        return None;
    }
    let version = v["tag_name"].as_str()?.strip_prefix('v')?;
    let installed = numbers(current.split('-').next()?)?;
    if numbers(version)? < installed || numbers(version)? == installed && !current.contains('-') {
        return None;
    }
    let file = format!("CatLoader-{version}-win-x64.exe");
    let url = format!("https://github.com/{REPO}/releases/download/v{version}/{file}");
    let asset = v["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"] == file && a["browser_download_url"] == url)?;
    let bytes = asset["size"].as_u64()?;
    let hash = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    if !(1024..=128 * 1024 * 1024).contains(&bytes)
        || hash.len() != 64
        || !hash.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    Some(Release {
        version: version.into(),
        url,
        bytes,
        hash: hash.to_ascii_lowercase(),
    })
}
pub fn check() -> Result<Option<Release>> {
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .new_agent();
    let v: Value = agent
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases/latest"
        ))
        .header(
            "User-Agent",
            concat!("CatLoader/", env!("CARGO_PKG_VERSION")),
        )
        .call()?
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_json()?;
    Ok(parse(&v, VERSION))
}
pub struct Pending {
    pub release: Release,
    data: Vec<u8>,
}
impl Release {
    pub fn fetch(self) -> Result<Pending> {
        let agent = ureq::Agent::config_builder()
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(120)))
            .build()
            .new_agent();
        let mut data = Vec::with_capacity(self.bytes as usize);
        agent
            .get(&self.url)
            .call()?
            .body_mut()
            .as_reader()
            .take(self.bytes + 1)
            .read_to_end(&mut data)?;
        ensure!(
            data.starts_with(b"MZ")
                && data.len() as u64 == self.bytes
                && format!("{:x}", Sha256::digest(&data)) == self.hash,
            "invalid package"
        );
        Ok(Pending {
            release: self,
            data,
        })
    }
}
impl Pending {
    pub fn apply(self, exe: &Path) -> Result<()> {
        let parent = exe.parent().context("directory")?;
        let stem = exe.file_name().context("file")?.to_string_lossy();
        let temp = parent.join(format!("{stem}.{}.new", std::process::id()));
        let old = parent.join(format!("{stem}.{VERSION}.bak"));
        ensure!(!old.try_exists()?, "backup already present");
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let swap = (|| -> Result<()> {
            out.write_all(&self.data)?;
            out.sync_all()?;
            drop(out);
            ensure!(
                format!("{:x}", Sha256::digest(fs::read(&temp)?)) == self.release.hash,
                "checksum mismatch"
            );
            fs::rename(exe, &old)?;
            if let Err(error) = fs::rename(&temp, exe) {
                fs::rename(&old, exe)?;
                return Err(error.into());
            }
            Ok(())
        })();
        if swap.is_err() {
            let _ = fs::remove_file(&temp);
        }
        swap
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn one_windows_exe_works_across_versions() {
        let v = release("0.1.7", "CatLoader-0.1.7-win-x64.exe");
        assert_eq!(parse(&v, "0.1.6").unwrap().version, "0.1.7");
        assert!(parse(&v, "0.1.7").is_none());
        let next = release("0.1.8", "CatLoader-0.1.8-win-x64.exe");
        assert!(parse(&next, "0.1.6").is_some());
        assert!(parse(&next, "0.1.7").is_some());
        let other = release("0.1.8", "CatLoader-0.1.8-rust-win-x64.exe");
        assert!(parse(&other, "0.1.7").is_none());
    }

    fn release(version: &str, name: &str) -> Value {
        json!({
            "tag_name": format!("v{version}"), "prerelease": false, "draft": false,
            "assets": [{
                "name": name, "size": 9000,
                "browser_download_url": format!("https://github.com/{REPO}/releases/download/v{version}/{name}"),
                "digest": format!("sha256:{}", "1".repeat(64))
            }]
        })
    }

    #[test]
    fn official_releases_only() {
        let mut v = release("0.1.10", "CatLoader-0.1.10-win-x64.exe");
        assert!(parse(&v, "0.1.9").is_some());
        assert!(parse(&v, "0.1.10").is_none());
        assert!(parse(&v, "0.2.0").is_none());
        for (field, bad) in [
            (
                "browser_download_url",
                json!("https://example.org/file.exe"),
            ),
            ("name", json!("CatLoader-0.1.10-win-x64.exe.sha256")),
            ("size", json!(0)),
            ("digest", json!("sha256:123")),
        ] {
            let mut copy = v.clone();
            copy["assets"][0][field] = bad;
            assert!(parse(&copy, "0.1.9").is_none());
        }
        for flag in ["draft", "prerelease"] {
            v[flag] = true.into();
            assert!(parse(&v, "0.1.9").is_none());
            v[flag] = false.into();
        }
    }

    #[test]
    fn swap_checks_the_payload_and_preserves_the_previous_file() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let exe = dir.path().join("sample.bin");
        fs::write(&exe, b"previous")?;
        let sample = |data: &[u8]| Pending {
            release: Release {
                version: "2.0.0".into(),
                bytes: 4,
                hash: format!("{:x}", Sha256::digest(b"next")),
                url: String::new(),
            },
            data: data.to_owned(),
        };
        assert!(sample(b"fake").apply(&exe).is_err());
        assert_eq!(fs::read(&exe)?, b"previous");
        assert_eq!(fs::read_dir(dir.path())?.count(), 1);
        sample(b"next").apply(&exe)?;
        assert_eq!(fs::read(&exe)?, b"next");
        let backup = dir.path().join(format!("sample.bin.{VERSION}.bak"));
        assert_eq!(fs::read(&backup)?, b"previous");
        assert!(sample(b"next").apply(&exe).is_err());
        assert_eq!(fs::read(backup)?, b"previous");
        Ok(())
    }
}
