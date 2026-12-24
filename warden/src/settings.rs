//! What a person has settled on, kept from one run to the next.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::language::Name;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// A GGUF file, or a reference to one on Hugging Face.
    pub model: String,
    pub language: Name,
    /// Whether to offer to run what was written, which is off until it is asked
    /// for.
    #[serde(default)]
    pub execute: bool,
    /// The schema SQL is written against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<PathBuf>,
}

/// Where the settings are kept: `~/.config/warden/settings.json` on Linux.
pub fn path() -> Result<PathBuf> {
    let directory = dirs::config_dir().context("there is no directory for settings")?;

    Ok(directory.join("warden").join("settings.json"))
}

impl Settings {
    /// The settings in the file at `path`, or `None` if there is none yet.
    pub fn load(path: &Path) -> Result<Option<Self>> {
        if !path.exists() {
            return Ok(None);
        }

        let text =
            fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;

        serde_json::from_str(&text).map(Some).with_context(|| {
            format!(
                "{} makes no sense; `warden setup` writes it anew",
                path.display()
            )
        })
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory)
                .with_context(|| format!("cannot create {}", directory.display()))?;
        }

        fs::write(path, serde_json::to_string_pretty(self)? + "\n")
            .with_context(|| format!("cannot write {}", path.display()))
    }
}
