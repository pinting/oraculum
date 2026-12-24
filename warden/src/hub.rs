//! Resolving a model from a local path or from Hugging Face.
//!
//! A `--model` argument may be a path to a GGUF file on this machine, or a
//! reference to one on Hugging Face, such as:
//!
//! - `owner/repo/blob/main/file.gguf`
//! - `owner/repo/resolve/main/file.gguf`
//! - `https://huggingface.co/owner/repo/blob/main/file.gguf`
//! - `hf://owner/repo/file.gguf`
//! - `owner/repo:file.gguf`
//!
//! Remote files are downloaded through the standard Hugging Face cache (which
//! honours `HF_HOME`, `HF_HUB_CACHE` and `HF_TOKEN`), so a model is fetched
//! once and reused across runs.

use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use hf_hub::repository::RepoTreeEntry;
use hf_hub::HFClientSync;

/// The model fetched when `--model` is not given.
pub const DEFAULT_MODEL: &str =
    "unsloth/gemma-4-E2B-it-qat-GGUF/blob/main/gemma-4-E2B-it-qat-UD-Q4_K_XL.gguf";

const DEFAULT_REVISION: &str = "main";

const HF_PREFIXES: &[&str] = &[
    "https://huggingface.co/",
    "http://huggingface.co/",
    "https://hf.co/",
    "http://hf.co/",
    "huggingface.co/",
    "hf.co/",
    "hf://",
];

/// Where a model comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A file on this machine.
    Local(PathBuf),
    /// A file in a Hugging Face model repository.
    HuggingFace(Reference),
}

/// One file in a Hugging Face model repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    pub owner: String,
    pub repo: String,
    pub revision: String,
    pub filename: String,
}

impl fmt::Display for Reference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}/{}/blob/{}/{}",
            self.owner, self.repo, self.revision, self.filename
        )
    }
}

impl Source {
    /// Decide whether `spec` names a local file or a file on Hugging Face.
    pub fn parse(spec: &str) -> Result<Self> {
        if let Some(rest) = strip_hf_prefix(spec) {
            return parse_hf(rest, spec).map(Self::HuggingFace);
        }

        if Path::new(spec).exists() || looks_local(spec) {
            return Ok(Self::Local(expand(spec)));
        }

        if let Some(reference) = try_shorthand(spec) {
            return Ok(Self::HuggingFace(reference));
        }

        Ok(Self::Local(PathBuf::from(spec)))
    }
}

/// `path` with the `~` a shell would have expanded.
pub fn expand(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(path),
    }
}

/// How many repositories a search answers with.
const FOUND: usize = 30;

/// The repositories on Hugging Face that `query` finds a GGUF model in, the
/// most popular first.
pub fn search(query: &str) -> Result<Vec<String>> {
    let models = client()?
        .list_models()
        .search(query)
        .filter("gguf")
        .sort("downloads")
        .limit(FOUND)
        .send()
        .context("cannot search Hugging Face")?;

    Ok(models.into_iter().map(|model| model.id).collect())
}

/// The models in `repository`, given as `owner/name`, with their sizes.
pub fn files(repository: &str) -> Result<Vec<(String, u64)>> {
    let (owner, name) = repository
        .split_once('/')
        .with_context(|| format!("{repository:?} is not a repository"))?;

    let entries = client()?
        .model(owner, name)
        .list_tree()
        .recursive(true)
        .send()
        .with_context(|| format!("cannot look into {repository}"))?;

    let mut files: Vec<(String, u64)> = entries
        .into_iter()
        .filter_map(|entry| match entry {
            RepoTreeEntry::File { path, size, .. } => Some((path, size)),
            RepoTreeEntry::Directory { .. } => None,
        })
        .filter(|(path, _)| is_model(path))
        .collect();

    files.sort_by_key(|(_, size)| *size);

    Ok(files)
}

/// Whether a file is a whole model that writes text. One may also be a part of
/// a model, or read images for it, or draft for it.
pub fn is_model(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();

    name.ends_with(".gguf")
        && !name.contains("mmproj")
        && !name.contains("imatrix")
        && !name.starts_with("mtp-")
        && !name.contains("-of-0")
}

fn client() -> Result<HFClientSync> {
    HFClientSync::new().context("cannot initialize the Hugging Face client")
}

fn strip_hf_prefix(spec: &str) -> Option<&str> {
    HF_PREFIXES
        .iter()
        .find_map(|prefix| spec.strip_prefix(prefix))
}

fn looks_local(spec: &str) -> bool {
    spec.starts_with('/')
        || spec.starts_with("./")
        || spec.starts_with("../")
        || spec.starts_with('~')
        || spec.starts_with('\\')
}

fn strip_query_and_fragment(text: &str) -> &str {
    let text = text.split_once('#').map_or(text, |(before, _)| before);
    text.split_once('?').map_or(text, |(before, _)| before)
}

fn parse_hf(rest: &str, original: &str) -> Result<Reference> {
    let rest = strip_query_and_fragment(rest).trim_start_matches('/');

    if let Some(reference) = parse_colon(rest) {
        return Ok(reference);
    }

    if let Some(reference) = parse_blob_or_resolve(rest) {
        return Ok(reference);
    }

    if let Some(reference) = parse_owner_repo_file(rest) {
        return Ok(reference);
    }

    bail!(
        "cannot parse Hugging Face model {original:?}: expected <owner>/<repo>/blob/<revision>/<file>"
    );
}

fn try_shorthand(spec: &str) -> Option<Reference> {
    let clean = strip_query_and_fragment(spec);

    if let Some(reference) = parse_blob_or_resolve(clean) {
        return Some(reference);
    }

    if let Some(reference) = parse_colon(clean) {
        return Some(reference);
    }

    // `owner/repo/file.gguf`, provided `owner` is not a directory here.
    let reference = parse_owner_repo_file(clean)?;

    if !Path::new(&reference.owner).is_dir() && reference.filename.ends_with(".gguf") {
        return Some(reference);
    }

    None
}

fn parse_blob_or_resolve(text: &str) -> Option<Reference> {
    let parts: Vec<&str> = text.split('/').collect();

    if parts.len() < 5 || !matches!(parts[2], "blob" | "resolve") {
        return None;
    }

    let (owner, repo, revision) = (parts[0], parts[1], parts[3]);
    let file_parts = &parts[4..];

    if owner.is_empty()
        || repo.is_empty()
        || revision.is_empty()
        || file_parts.iter().any(|part| part.is_empty())
    {
        return None;
    }

    Some(Reference {
        owner: owner.to_string(),
        repo: repo.to_string(),
        revision: revision.to_string(),
        filename: file_parts.join("/"),
    })
}

fn parse_colon(text: &str) -> Option<Reference> {
    let (left, filename) = text.split_once(':')?;

    if filename.is_empty() || left.contains('\\') {
        return None;
    }

    let (owner, repo_and_rev) = left.split_once('/')?;

    if owner.is_empty() || repo_and_rev.contains('/') {
        return None;
    }

    let (repo, revision) = match repo_and_rev.split_once('@') {
        Some((repo, revision)) => (repo, revision),
        None => (repo_and_rev, DEFAULT_REVISION),
    };

    if repo.is_empty() || revision.is_empty() {
        return None;
    }

    Some(Reference {
        owner: owner.to_string(),
        repo: repo.to_string(),
        revision: revision.to_string(),
        filename: filename.to_string(),
    })
}

fn parse_owner_repo_file(text: &str) -> Option<Reference> {
    let parts: Vec<&str> = text.split('/').collect();

    if parts.len() < 3 {
        return None;
    }

    let (owner, repo) = (parts[0], parts[1]);
    let file_parts = &parts[2..];

    if owner.is_empty() || repo.is_empty() || file_parts.iter().any(|part| part.is_empty()) {
        return None;
    }

    Some(Reference {
        owner: owner.to_string(),
        repo: repo.to_string(),
        revision: DEFAULT_REVISION.to_string(),
        filename: file_parts.join("/"),
    })
}

/// Resolve `spec` to a file on disk, downloading it from Hugging Face if needed.
pub fn resolve(spec: &str) -> Result<PathBuf> {
    match Source::parse(spec)? {
        Source::Local(path) => Ok(path),
        Source::HuggingFace(reference) => fetch(&reference),
    }
}

/// Fetch `reference` from Hugging Face into the local cache and return its path.
pub fn fetch(reference: &Reference) -> Result<PathBuf> {
    let client = client()?;
    let progress = StderrProgress::new(&reference.filename);

    client
        .model(&reference.owner, &reference.repo)
        .download_file()
        .filename(&reference.filename)
        .revision(&reference.revision)
        .progress(progress)
        .send()
        .with_context(|| format!("cannot download {reference} from Hugging Face"))
}

struct StderrProgress {
    label: String,
    is_tty: bool,
    state: std::sync::Mutex<ProgressState>,
}

#[derive(Default)]
struct ProgressState {
    started: bool,
    total_bytes: u64,
    last_completed: Option<u64>,
    last_update: Option<std::time::Instant>,
    last_bucket: Option<u64>,
}

impl StderrProgress {
    fn new(filename: &str) -> Self {
        use std::io::IsTerminal as _;

        let label = Path::new(filename)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(filename)
            .to_string();

        Self {
            label,
            is_tty: std::io::stderr().is_terminal(),
            state: std::sync::Mutex::new(ProgressState::default()),
        }
    }

    fn render(&self, completed: u64, total: u64) {
        use std::io::Write as _;

        let mut stderr = std::io::stderr();
        let line = match completed.saturating_mul(100).checked_div(total) {
            Some(percent) => format!(
                "Downloading {}: {:>3}% ({} / {})",
                self.label,
                percent.min(100),
                format_bytes(completed),
                format_bytes(total),
            ),
            None => format!("Downloading {}: {}", self.label, format_bytes(completed)),
        };

        if self.is_tty {
            let _ = write!(stderr, "\r{line}\x1b[K");
            let _ = stderr.flush();
        } else {
            let _ = writeln!(stderr, "{line}");
        }
    }
}

impl hf_hub::progress::ProgressHandler for StderrProgress {
    fn on_progress(&self, event: &hf_hub::progress::ProgressEvent) {
        use std::io::Write as _;
        use std::time::{Duration, Instant};

        use hf_hub::progress::{DownloadEvent, ProgressEvent};

        let ProgressEvent::Download(event) = event else {
            return;
        };

        let Ok(mut state) = self.state.lock() else {
            return;
        };

        match event {
            DownloadEvent::Start { total_bytes, .. } => {
                state.started = true;
                state.total_bytes = *total_bytes;
                state.last_completed = Some(0);
                state.last_update = Some(Instant::now());
                state.last_bucket = Some(0);
                self.render(0, *total_bytes);
            }
            DownloadEvent::Progress { files } => {
                if !state.started {
                    return;
                }

                let Some(file) = files.last() else {
                    return;
                };

                let total = if file.total_bytes > 0 {
                    file.total_bytes
                } else {
                    state.total_bytes
                };

                self.maybe_render(
                    &mut state,
                    file.bytes_completed,
                    total,
                    Duration::from_millis(100),
                );
            }
            DownloadEvent::AggregateProgress {
                bytes_completed,
                total_bytes,
                ..
            } => {
                if !state.started {
                    return;
                }

                let total = if *total_bytes > 0 {
                    *total_bytes
                } else {
                    state.total_bytes
                };

                self.maybe_render(
                    &mut state,
                    *bytes_completed,
                    total,
                    Duration::from_millis(100),
                );
            }
            DownloadEvent::Complete => {
                if !state.started {
                    return;
                }

                state.started = false;
                if state.total_bytes > 0 && state.last_completed != Some(state.total_bytes) {
                    self.render(state.total_bytes, state.total_bytes);
                }

                if self.is_tty {
                    let mut stderr = std::io::stderr();
                    let _ = writeln!(stderr);
                }
            }
        }
    }
}

impl StderrProgress {
    fn maybe_render(
        &self,
        state: &mut ProgressState,
        completed: u64,
        total: u64,
        interval: std::time::Duration,
    ) {
        if state.last_completed == Some(completed) {
            return;
        }

        let now = std::time::Instant::now();

        if self.is_tty {
            if state
                .last_update
                .is_some_and(|last| now.duration_since(last) < interval)
            {
                return;
            }
            state.last_completed = Some(completed);
            state.last_update = Some(now);
            self.render(completed, total);
        } else if let Some(bucket) = completed.saturating_mul(10).checked_div(total) {
            let bucket = bucket.min(10);
            if state.last_bucket.is_some_and(|last| bucket <= last) {
                return;
            }
            state.last_completed = Some(completed);
            state.last_bucket = Some(bucket);
            self.render(completed, total);
        }
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = MIB * 1024.0;

    let value = bytes as f64;
    if value >= GIB {
        format!("{:.2} GiB", value / GIB)
    } else {
        format!("{:.1} MiB", value / MIB)
    }
}
