use crate::catalog::Artifact;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{os::windows::process::CommandExt, path::Path, process::Command, time::Duration};
const API: &str = "https://api.github.com/repos/ggml-org/llama.cpp/releases";
const REPO: &str = "https://github.com/ggml-org/llama.cpp/releases";

fn number(tag: &str) -> Option<u32> {
    let digits = tag.strip_prefix('b')?;
    if digits.starts_with('0') || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}
fn url(tag: &str) -> String {
    format!("{REPO}/download/{tag}/llama-{tag}-bin-win-vulkan-x64.zip")
}
pub fn valid(asset: &Artifact, base: &Artifact) -> bool {
    let Some(n) = number(&asset.version) else {
        return false;
    };
    n > number(&base.version).unwrap_or(u32::MAX)
        && asset.url == url(&asset.version)
        && (1024 * 1024..=512 * 1024 * 1024).contains(&asset.bytes)
        && asset.sha256.len() == 64
        && asset.sha256.bytes().all(|c| c.is_ascii_hexdigit())
}
fn release(v: &Value) -> Option<String> {
    if v["draft"] != false || v["prerelease"] != false {
        return None;
    }
    let name = v["tag_name"].as_str()?;
    if number(name).is_some() {
        return Some(name.into());
    }
    let version = name.strip_prefix('v')?;
    if version.split('.').count() != 3 || !version.split('.').all(|v| v.parse::<u32>().is_ok()) {
        return None;
    }
    // Stable vX.Y.Z notes link to exactly one corresponding Windows build tag.
    let line = v["body"]
        .as_str()?
        .lines()
        .find(|s| s.starts_with("**Nightly build:**"))?;
    let tag = line
        .trim()
        .strip_prefix("**Nightly build:** [")?
        .split_once(']')?
        .0;
    number(tag)?;
    (line.trim() == format!("**Nightly build:** [{tag}]({REPO}/tag/{tag})")).then(|| tag.to_owned())
}
fn get(endpoint: &str) -> Result<Value> {
    Ok(ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(6)))
        .build()
        .new_agent()
        .get(format!("{API}/{endpoint}"))
        .header(
            "User-Agent",
            concat!("CatLoader/", env!("CARGO_PKG_VERSION")),
        )
        .call()?
        .body_mut()
        .with_config()
        .limit(4 * 1024 * 1024)
        .read_json()?)
}
fn package(tag: &str, current: &Artifact) -> Result<Artifact> {
    let data = get(&format!("tags/{tag}"))?;
    ensure!(data["draft"] == false && data["tag_name"] == tag, "release");
    let link = url(tag);
    let asset = data["assets"]
        .as_array()
        .context("assets")?
        .iter()
        .find(|a| {
            a["browser_download_url"] == link
                && a["name"] == format!("llama-{tag}-bin-win-vulkan-x64.zip")
        })
        .context("Windows Vulkan x64")?;
    let hash = asset["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .context("digest")?;
    let file = Artifact {
        filename: String::new(),
        version: tag.into(),
        url: link,
        bytes: asset["size"].as_u64().context("size")?,
        sha256: hash.to_lowercase(),
    };
    ensure!(valid(&file, current), "release metadata");
    Ok(file)
}
pub fn latest(current: &Artifact) -> Result<Option<Artifact>> {
    let tag = release(&get("latest")?).context("stable release")?;
    if number(&tag) <= number(&current.version) {
        return Ok(None);
    }
    package(&tag, current).map(Some)
}
pub fn compatible(exe: &Path) -> Result<()> {
    let result = Command::new(exe)
        .current_dir(exe.parent().context("engine")?)
        .creation_flags(0x08000000)
        .arg("--help")
        .output()?;
    let help = String::from_utf8_lossy(&result.stdout);
    ensure!(
        result.status.success()
            && [
                "--host",
                "--fit",
                "--spec-type",
                "--spec-draft-n-max",
                "--spec-draft-ngl",
                "--load-mode",
                "--lazy-mode",
                "--no-prefill-assistant"
            ]
            .iter()
            .all(|flag| help.contains(flag)),
        "unsupported llama.cpp options"
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use serde_json::json;
    #[test]
    fn only_stable_windows_vulkan() {
        let mut v = json!({"tag_name":"v1.2.0","body":format!("**Nightly build:** [b13368]({REPO}/tag/b13368)"),"draft":false,"prerelease":false});
        assert_eq!(release(&v).unwrap(), "b13368");
        v["prerelease"] = true.into();
        assert!(release(&v).is_none());
        v["prerelease"] = false.into();
        v["body"] = "**Nightly build:** [b44444](https://example.com)".into();
        assert!(release(&v).is_none());
        let base = Catalog::load().unwrap().runtime;
        let mut new = base.clone();
        new.version = "b24444".into();
        assert!(!valid(&new, &base));
        new.url = url(&new.version);
        assert!(valid(&new, &base));
        assert!(!valid(&base, &new));
    }
    #[test]
    #[ignore = "checks the official stable release and Windows package"]
    fn official_package() -> Result<()> {
        let mut base = Catalog::load()?.runtime;
        base.version = "b1".into();
        let file = latest(&base)?.context("package")?;
        println!("stable Windows Vulkan {}", file.version);
        let temp = tempfile::tempdir()?;
        let dirs = crate::catalog::Locations::new(temp.path().to_owned())?;
        let task = crate::install::Task {
            tx: std::sync::mpsc::channel().0,
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        };
        compatible(&task.runtime(&dirs, &file, "llama-server.exe")?)
    }
}
