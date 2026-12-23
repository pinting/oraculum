//! Reading and updating a tiktoken vocabulary file.
//!
//! `warden debug` reads a vocabulary file so it can start without loading a
//! model. Whenever `warden` loads a model, it updates that file if the
//! vocabulary changed, keeping the two in step automatically.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result};
use common::{TokenId, Vocabulary};

/// Where a vocabulary is read from and written to by default.
pub const DEFAULT_PATH: &str = "vocabulary.tiktoken";

/// Read a tiktoken vocabulary file from `path`.
pub fn read(path: &Path, eos_id: TokenId) -> Result<Vocabulary<TokenId>> {
    path.to_str()
        .and_then(|path| Vocabulary::from_file_path(path, eos_id))
        .with_context(|| format!("cannot read a vocabulary from {}", path.display()))
}

/// Write `vocabulary` to `path` in tiktoken format if the file is missing or
/// differs. Returns `true` if `path` was updated.
pub fn update(path: &Path, vocabulary: &Vocabulary<TokenId>) -> Result<bool> {
    let mut encoded = Vec::new();
    vocabulary
        .write_tiktoken(&mut encoded)
        .context("cannot encode the vocabulary")?;

    if fs::read(path).ok().as_deref() == Some(encoded.as_slice()) {
        return Ok(false);
    }

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
    }

    let temporary = temporary_path(path);
    fs::write(&temporary, &encoded)
        .with_context(|| format!("cannot write {}", temporary.display()))?;

    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error).with_context(|| {
            format!(
                "cannot replace {} with the updated vocabulary",
                path.display()
            )
        });
    }

    Ok(true)
}

fn temporary_path(path: &Path) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("vocabulary.tiktoken");
    let pid = std::process::id();
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);

    path.with_file_name(format!(".{name}.tmp.{pid}.{count}"))
}
