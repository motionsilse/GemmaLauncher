use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
pub struct Catalog {
    pub runtime: Artifact,
    pub models: Vec<Model>,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub order: u32,
    pub id: String,
    pub display_name: String,
    pub api_model_id: String,
    pub architecture: String,
    pub localization_prefix: String,
    pub profile: Profile,
    pub artifacts: Vec<Artifact>,
    pub resources: Resources,
    pub source_url: String,
    pub license_url: String,
    #[serde(skip)]
    pub path: Option<PathBuf>,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resources {
    pub ram_max_gb: f64,
    pub vram_max_gb: f64,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub default_context: u32,
    pub context_sizes: Vec<u32>,
    pub lazy: String,
    pub mtp_draft_max: u32,
    pub temperature: f64,
    pub top_p: f64,
    pub top_k: u32,
    pub min_p: f64,
    pub repeat_penalty: Option<f64>,
}
#[derive(Clone, Deserialize, Serialize, Debug, PartialEq)]
pub struct Artifact {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub filename: String,
    pub url: String,
    pub bytes: u64,
    pub sha256: String,
}
impl Catalog {
    pub fn load() -> Result<Self> {
        let mut c: Self = serde_json::from_str(include_str!("../../config/launcher-models.json"))?;
        c.models.sort_by_key(|m| m.order);
        for model in &c.models {
            ensure!(
                !model.artifacts.is_empty() && !model.profile.context_sizes.is_empty(),
                "잘못된 모델 정보"
            );
        }
        Ok(c)
    }
}
impl Model {
    pub fn supports_mtp(&self) -> bool {
        self.profile.mtp_draft_max > 0 && self.artifacts.len() > 1
    }
    pub fn anis(&self) -> bool {
        self.id == "anis-trans"
    }
    pub fn plamo(&self) -> bool {
        self.architecture == "plamo3"
    }
    pub fn gb(&self) -> f64 {
        self.artifacts.iter().map(|a| a.bytes).sum::<u64>() as f64 / 1e9
    }
    pub fn custom(path: &Path, base: &Self) -> Result<Self> {
        use sha2::{Digest, Sha256};
        use std::io::Read;
        let mut f = fs::File::open(path)?;
        let mut header = [0u8; 8];
        f.read_exact(&mut header)?;
        ensure!(
            &header[..4] == b"GGUF" && matches!(&header[4..], [2 | 3, 0, 0, 0]),
            "지원하는 GGUF 파일이 아닙니다."
        );
        let mut m = base.clone();
        m.display_name = path
            .file_stem()
            .context("잘못된 파일 이름")?
            .to_string_lossy()
            .into_owned();
        m.id = format!(
            "local-{:x}",
            Sha256::digest(path.as_os_str().as_encoded_bytes())
        )[..22]
            .to_string();
        m.api_model_id = m.id.clone();
        m.architecture = "gguf".into();
        m.path = Some(path.into());
        m.profile.mtp_draft_max = 0;
        m.profile.lazy = "auto".into();
        m.source_url.clear();
        m.license_url.clear();
        m.resources = Resources {
            ram_max_gb: 0.,
            vram_max_gb: 0.,
        };
        m.artifacts = vec![Artifact {
            version: String::new(),
            filename: m.display_name.clone(),
            url: String::new(),
            bytes: f.metadata()?.len(),
            sha256: String::new(),
        }];
        Ok(m)
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub context: u32,
    pub no_mtp: bool,
    // Keep older preferences for rollback, without applying hidden settings.
    #[serde(flatten)]
    legacy: BTreeMap<String, Value>,
}
impl Options {
    pub fn context(&self, m: &Model) -> u32 {
        if m.profile.context_sizes.contains(&self.context) {
            self.context
        } else {
            m.profile.default_context
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub language: String,
    pub auto_update: bool,
    pub disable_llama_update: bool,
    pub llama: Option<Artifact>,
    pub model_versions: BTreeMap<String, Vec<Artifact>>,
    pub last: String,
    pub pinned: BTreeSet<String>,
    pub profiles: BTreeMap<String, Options>,
    pub imports: Vec<PathBuf>,
    pub remote: Vec<crate::hub::Remote>,
    pub anis_folder: Option<PathBuf>,
    pub quit_on_close: bool,
    #[serde(flatten)]
    legacy: BTreeMap<String, Value>,
    pub installed_only: bool,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            language: String::new(),
            auto_update: true,
            disable_llama_update: false,
            llama: None,
            model_versions: BTreeMap::new(),
            last: String::new(),
            pinned: BTreeSet::new(),
            profiles: BTreeMap::new(),
            imports: Vec::new(),
            remote: Vec::new(),
            anis_folder: None,
            quit_on_close: false,
            legacy: BTreeMap::new(),
            installed_only: false,
        }
    }
}
impl Prefs {
    pub fn load(root: &Path) -> Result<Self> {
        let file = root.join("preferences.json");
        if !file.exists() {
            return Ok(Self::default());
        }
        let mut prefs: Self = serde_json::from_slice(&fs::read(file)?)?;
        // Carry over UI choices only. Cached file revisions belong to the old weights.
        for (old, new) in [
            ("hy-mt2-1.8b-q4-k-m", "hy-mt3-1.8b-q4-k-m"),
            ("hy-mt2-7b-q4-k-m", "hy-mt3-7b-q4-k-m"),
        ] {
            if prefs.last == old {
                prefs.last = new.into();
            }
            if prefs.pinned.remove(old) {
                prefs.pinned.insert(new.into());
            }
            if let Some(opts) = prefs.profiles.remove(old) {
                prefs.profiles.entry(new.into()).or_insert(opts);
            }
        }
        Ok(prefs)
    }
    pub fn save(&self, root: &Path) -> Result<()> {
        fs::create_dir_all(root)?;
        fs::write(
            root.join("preferences.tmp"),
            serde_json::to_vec_pretty(self)?,
        )?;
        fs::rename(root.join("preferences.tmp"), root.join("preferences.json"))?;
        Ok(())
    }
    pub fn options(&self, m: &Model) -> Options {
        self.profiles.get(&m.id).cloned().unwrap_or_default()
    }
}

#[derive(Clone)]
pub struct Locations {
    pub anis_folder: Option<PathBuf>,
    pub root: PathBuf,
    pub old: PathBuf,
    pub folders: Vec<PathBuf>,
    pub inherited: Value,
}
impl Locations {
    pub fn new(root: PathBuf) -> Result<Self> {
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA")?);
        let old = local.join("GemmaLauncher");
        let inherited = fs::read(old.join("settings.json"))
            .ok()
            .and_then(|x| serde_json::from_slice::<Value>(&x).ok())
            .unwrap_or_default();
        let mut folders: Vec<_> = inherited["ModelFolders"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(PathBuf::from))
            .collect();
        if let Ok(entries) = fs::read_dir(local.join("Microsoft/WinGet/Packages")) {
            folders.extend(
                entries
                    .flatten()
                    .filter(|x| {
                        x.file_name()
                            .to_string_lossy()
                            .starts_with("ggml.llamacpp_")
                    })
                    .map(|x| x.path().join("models")),
            );
        }
        Ok(Self {
            anis_folder: None,
            root,
            old,
            folders,
            inherited,
        })
    }
    pub fn destination(&self, m: &Model, a: &Artifact) -> PathBuf {
        self.root
            .join("models")
            .join(&m.id)
            .join(&a.sha256[..12])
            .join(&a.filename)
    }
    pub fn locate(&self, m: &Model, a: &Artifact) -> Option<PathBuf> {
        if let Some(path) = &m.path {
            return path.is_file().then(|| path.to_owned());
        }
        let mut candidates = Vec::with_capacity(self.folders.len() * 2 + 5);
        if m.anis() {
            return crate::anis::locate(self, m).map(|d| d.join("ct2/model.bin"));
        } else {
            candidates.push(self.destination(m, a));
            candidates.push(
                self.old
                    .join("models")
                    .join(&m.id)
                    .join(&a.sha256[..12])
                    .join(&a.filename),
            );
            if let Some(p) = self.inherited["ModelFiles"][&a.sha256].as_str() {
                candidates.push(p.into())
            }
            for folder in &self.folders {
                candidates.push(folder.join(&a.filename));
                candidates.push(folder.join(&m.id).join(&a.filename));
            }
        }
        candidates.into_iter().find(|p| {
            p.metadata()
                .is_ok_and(|meta| meta.is_file() && meta.len() == a.bytes)
        })
    }
    // External catalogs, WinGet folders and user imports are read-only in this app.
    pub fn managed_files(&self, m: &Model) -> Vec<PathBuf> {
        if m.anis() {
            return crate::anis::managed(self, m);
        }
        if m.path.is_some() {
            return vec![];
        }
        let mut files = Vec::new();
        for a in &m.artifacts {
            let target = self.destination(m, a);
            for p in [target.with_extension("part"), target] {
                if regular_file(&p) && p.starts_with(self.root.join("models")) {
                    files.push(p)
                }
            }
        }
        files
    }
    pub fn ready(&self, m: &Model, opt: &Options) -> bool {
        m.artifacts
            .iter()
            .take(if opt.no_mtp { 1 } else { 2 })
            .all(|a| self.locate(m, a).is_some())
    }
}

pub fn regular_file(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    path.is_absolute()
        && path.is_file()
        && !path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        && path.ancestors().all(|p| {
            p.symlink_metadata()
                .is_ok_and(|info| info.file_attributes() & 0x400 == 0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn app_updates_default_on_without_overriding_saved_preferences() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        assert!(Prefs::load(root)?.auto_update);
        fs::write(root.join("preferences.json"), r#"{"language":"ko"}"#)?;
        let mut settings = Prefs::load(root)?;
        assert!(settings.auto_update);
        settings.auto_update = false;
        settings.save(root)?;
        let reloaded = Prefs::load(root)?;
        assert!(!reloaded.auto_update);
        assert!(!reloaded.disable_llama_update);
        Ok(())
    }
    #[test]
    fn hy_mt3_keeps_ui_choices_but_never_inherits_old_weights() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = "hy-mt2-1.8b-q4-k-m";
        let new = "hy-mt3-1.8b-q4-k-m";
        let mut prefs = Prefs {
            last: old.into(),
            ..Prefs::default()
        };
        prefs.pinned.insert(old.into());
        prefs.profiles.entry(old.into()).or_default().context = 4096;
        prefs.model_versions.insert(old.into(), vec![]);
        prefs.save(dir.path())?;
        let migrated = Prefs::load(dir.path())?;
        assert_eq!(migrated.last, new);
        assert!(migrated.pinned.contains(new));
        assert_eq!(migrated.profiles[new].context, 4096);
        assert!(!migrated.model_versions.contains_key(new));
        Ok(())
    }
    #[test]
    fn hy_mt3_uses_tencent_gguf_translation_defaults() -> Result<()> {
        let catalog = Catalog::load()?;
        let mut hy = catalog.models.iter().filter(|m| m.id.starts_with("hy-mt"));
        for size in ["1.8B", "7B"] {
            let m = hy.next().unwrap();
            assert_eq!(m.api_model_id, format!("HY-MT3-{size}"));
            assert_eq!(m.id, format!("hy-mt3-{}-q4-k-m", size.to_lowercase()));
            assert_eq!(
                m.source_url,
                format!("https://huggingface.co/tencent/Hy-MT3-{size}-GGUF")
            );
            assert_eq!(m.artifacts.len(), 1);
            assert!(
                m.artifacts[0]
                    .url
                    .starts_with(&format!("{}/resolve/", m.source_url))
            );
            assert_eq!(
                m.artifacts[0].filename,
                format!("Hy-MT3-{size}-Q4_K_M.gguf")
            );
            assert!(!m.supports_mtp());
            let p = &m.profile;
            assert_eq!(p.default_context, 8192);
            assert_eq!(
                (p.temperature, p.top_p, p.top_k, p.repeat_penalty),
                (0.7, 0.6, 20, Some(1.05))
            );
        }
        assert!(hy.next().is_none());
        Ok(())
    }
    #[test]
    fn shipped_models_have_valid_profiles() {
        let c = Catalog::load().unwrap();
        assert_eq!(c.models.len(), 10);
        assert_eq!(c.models.iter().filter(|m| m.plamo()).count(), 2);
        assert_eq!(
            c.models.iter().filter(|m| m.artifacts.len() == 2).count(),
            5
        );
        for m in c.models {
            assert!(m.profile.context_sizes.contains(&m.profile.default_context));
        }
    }
}
