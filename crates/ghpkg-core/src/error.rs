//! Error types for `ghpkg-core`.

use std::path::PathBuf;

use thiserror::Error;

/// Recoverable error returned by `ghpkg-core` operations.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum CoreError {
    /// Provided GitHub repository identifier or URL is invalid.
    #[error("invalid github repository identifier: {input}")]
    InvalidRepoId {
        /// Original raw input that failed validation.
        input: String,
    },

    /// URL is not on an allowlisted HTTPS GitHub host.
    #[error("unsupported or disallowed url: {url}")]
    UnsupportedHost {
        /// Disallowed URL string.
        url: String,
    },

    /// Required home directory environment variable is missing.
    #[error("could not determine user home directory from HOME")]
    MissingHomeDir,

    /// I/O error while reading, locking, or writing application files.
    #[error("io error at {path}: {source}")]
    Io {
        /// Path associated with the failing I/O operation.
        path: PathBuf,
        /// Underlying OS error.
        #[source]
        source: std::io::Error,
    },

    /// Failed to decode or encode `config.toml`.
    #[error("configuration error at {path}: {message}")]
    Config {
        /// Path to `config.toml`.
        path: PathBuf,
        /// Human-readable reason for failure.
        message: String,
    },

    /// Failed to decode or encode `registry.json`.
    #[error("registry error at {path}: {source}")]
    RegistryJson {
        /// Path to `registry.json`.
        path: PathBuf,
        /// Underlying JSON error.
        #[source]
        source: serde_json::Error,
    },

    /// Registry schema version on disk is newer than supported by this binary.
    #[error("unsupported registry schema version {found} (supported: {supported})")]
    UnsupportedSchemaVersion {
        /// Schema version read from disk.
        found: u32,
        /// Schema version supported by this build.
        supported: u32,
    },

    /// GitHub API request failed or returned an unexpected payload.
    #[error("github api error: {message}")]
    GitHub {
        /// Human-readable explanation.
        message: String,
        /// Optional HTTP status code.
        status: Option<u16>,
    },

    /// GitHub API rate limit was exhausted.
    #[error("github api rate limit exceeded; sign in with `gh auth login` or set GITHUB_TOKEN")]
    RateLimited {
        /// Optional RFC 3339 reset timestamp.
        reset_at: Option<String>,
    },

    /// No installable release asset or build system could be detected.
    #[error("no installable release asset or build system found for {repo}")]
    NoCandidates {
        /// Repository identifier (`owner/repo`).
        repo: String,
    },

    /// Referenced repository is not currently tracked in `registry.json`.
    #[error("package {repo} is not tracked")]
    NotTracked {
        /// Repository identifier (`owner/repo`).
        repo: String,
    },

    /// A required local command failed.
    #[error("command `{program}` failed: {message}")]
    CommandFailed {
        /// Program name invoked.
        program: String,
        /// Human-readable failure reason.
        message: String,
    },
}
