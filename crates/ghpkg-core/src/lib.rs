//! Core domain types, GitHub API client, install candidate detection, pure-shell `PKGBUILD`
//! generation, phased `makepkg` build runner, and locked registry persistence for `ghpkg`.
//!
//! # Example
//!
//! ```
//! use ghpkg_core::RepoId;
//!
//! let id: RepoId = "https://github.com/sharkdp/bat".parse()?;
//! assert_eq!(id.owner(), "sharkdp");
//! assert_eq!(id.repo(), "bat");
//! assert_eq!(id.as_str(), "sharkdp/bat");
//! # Ok::<(), ghpkg_core::CoreError>(())
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod builder;
pub mod config;
pub mod detector;
pub mod domain;
pub mod error;
pub mod github;
pub mod helper_policy;
pub mod metadata;
pub mod pacman;
pub mod paths;
pub mod pkgbuild;
pub mod registry;
pub mod service;
pub mod terminal;
pub mod time;

pub use builder::{
    BuildEvent, BuildPhase, BuildPlan, BuildRunner, PrivilegeEscalator, SrcinfoDeps,
};
pub use config::{AppConfig, ThemeMode};
pub use detector::{InstallCandidate, SourceKind};
pub use domain::{
    CandidateFormat, ChecksumTrust, PackageOverrides, RepoId, TrackedPackage, TrackingMode,
};
pub use error::CoreError;
pub use github::{CommitInfo, FetchOutcome, GitHubClient, RateLimitStatus, ReleaseInfo, RepoInfo};
pub use metadata::ExtractedMetadata;
pub use pacman::{AurPackageInfo, ExistingPacmanPkg, OfficialRepoMatch};
pub use paths::AppPaths;
pub use pkgbuild::{PkgbuildInput, PkgbuildSyncState};
pub use registry::{REGISTRY_SCHEMA_VERSION, Registry, RegistryStore};
pub use service::{
    GhpkgService, InspectRequest, RegenerateOutcome, RepoInspection, TrackRequest,
    UpdateCheckError, UpdateCheckReport,
};
