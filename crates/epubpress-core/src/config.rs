use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeId {
    #[default]
    Vintage,
    EditorialNyt,
    Academic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PipelineMode {
    #[default]
    RecookFast,
    RecookAi,
    PdfOcr,
    MangaOpt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FontSelection {
    #[default]
    BundledThemeDefault,
    CustomTtfPath(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecookRules {
    pub strip_legacy_css: bool,
    pub remove_repeated_headers_footers: bool,
    pub reflow_hard_line_breaks: bool,
    pub filter_junk_images: bool,
    pub enable_drop_cap: bool,
    pub convert_images_grayscale: bool,
}

impl Default for RecookRules {
    fn default() -> Self {
        Self {
            strip_legacy_css: true,
            remove_repeated_headers_footers: true,
            reflow_hard_line_breaks: true,
            filter_junk_images: true,
            enable_drop_cap: false,
            convert_images_grayscale: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookPreset {
    pub mode: PipelineMode,
    pub theme: ThemeId,
    pub font: FontSelection,
    pub recook_rules: RecookRules,
    pub protected_terms: Vec<String>,
    pub flm_base_url: String,
    pub flm_model: Option<String>,
    pub onedrive_output_dir: Option<PathBuf>,
}

impl Default for BookPreset {
    fn default() -> Self {
        Self {
            mode: PipelineMode::RecookFast,
            theme: ThemeId::Vintage,
            font: FontSelection::BundledThemeDefault,
            recook_rules: RecookRules::default(),
            protected_terms: Vec::new(),
            flm_base_url: "http://localhost:52625/v1".to_string(),
            flm_model: None,
            onedrive_output_dir: None,
        }
    }
}

pub fn save_config(path: &Path, cfg: &BookPreset) -> Result<(), CoreError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let json = serde_json::to_string_pretty(cfg)?;
    fs::write(path, json)?;
    Ok(())
}

pub fn load_config_or_default(path: &Path) -> Result<BookPreset, CoreError> {
    if !path.exists() {
        return Ok(BookPreset::default());
    }
    let raw = fs::read_to_string(path)?;
    let cfg = serde_json::from_str(&raw)?;
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn config_default_and_roundtrip() {
        let dir = tempdir().expect("tempdir");
        let cfg_path = dir.path().join("nested").join("config.json");
        let initial = load_config_or_default(&cfg_path).expect("load default");
        assert_eq!(initial.flm_base_url, "http://localhost:52625/v1");
        let r = &initial.recook_rules;
        assert!(r.strip_legacy_css);
        assert!(r.remove_repeated_headers_footers);
        assert!(r.reflow_hard_line_breaks);
        assert!(r.filter_junk_images);
        assert!(r.convert_images_grayscale);

        let mut custom = initial;
        custom.mode = PipelineMode::RecookAi;
        custom.theme = ThemeId::EditorialNyt;
        custom.protected_terms = vec!["Boox Savi 6S".to_string()];

        save_config(&cfg_path, &custom).expect("save");
        let reloaded = load_config_or_default(&cfg_path).expect("reload");
        assert_eq!(custom, reloaded);
    }
}
