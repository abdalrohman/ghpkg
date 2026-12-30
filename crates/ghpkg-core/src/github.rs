//! Async GitHub REST API client with `ETag` caching, rate-limit tracking, and host allowlists.

use std::env;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::header::{ACCEPT, AUTHORIZATION, ETAG, HeaderMap, IF_NONE_MATCH, USER_AGENT};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::domain::RepoId;
use crate::error::CoreError;
use crate::pacman::AurPackageInfo;
use crate::time::format_unix_rfc3339;

const MAX_API_BYTES: usize = 2 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 512 * 1024;
const GITHUB_API_BASE: &str = "https://api.github.com";
const AUR_RPC_BASE: &str = "https://aur.archlinux.org/rpc/v5/info";
const ALLOWED_TEXT_PREFIXES: &[&str] = &[
    "https://github.com/",
    "https://raw.githubusercontent.com/",
    "https://objects.githubusercontent.com/",
    "https://release-assets.githubusercontent.com/",
];

/// Latest GitHub REST API rate-limit telemetry captured from response headers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateLimitStatus {
    /// Remaining requests in the current window.
    pub remaining: u32,
    /// Total requests allowed per window.
    pub limit: u32,
    /// RFC 3339 UTC timestamp when the quota resets.
    pub reset_at: Option<String>,
}

/// Conditional HTTP fetch result respecting `ETag` / `304 Not Modified`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FetchOutcome<T> {
    /// Server returned `304 Not Modified`; cached data remains current.
    NotModified,
    /// Server returned fresh data alongside an optional new `ETag`.
    Fresh {
        /// Parsed payload.
        value: T,
        /// Response `ETag` header, if provided.
        etag: Option<String>,
    },
}

/// Core metadata for a GitHub repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoInfo {
    /// Canonical `owner/repo` identifier.
    pub id: RepoId,
    /// Repository description.
    pub description: String,
    /// Default branch name.
    pub default_branch: String,
    /// SPDX license ID, if known.
    pub license: Option<String>,
    /// Star count.
    pub stars: u64,
    /// HTML repository URL.
    pub html_url: String,
}

/// Downloadable asset attached to a GitHub release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseAsset {
    /// Asset filename.
    pub name: String,
    /// File size in bytes.
    pub size: u64,
    /// Direct HTTPS download URL.
    pub download_url: String,
}

/// Normalized GitHub release metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseInfo {
    /// Release tag name.
    pub tag_name: String,
    /// Release title.
    pub name: String,
    /// RFC 3339 publication timestamp.
    pub published_at: String,
    /// Release notes body in Markdown.
    pub body: String,
    /// Whether this release is marked as a prerelease.
    pub prerelease: bool,
    /// Attached release assets.
    pub assets: Vec<ReleaseAsset>,
    /// Whether synthesized from a tag fallback without a full release object.
    pub is_tag_fallback: bool,
}

/// Normalized latest commit metadata for a branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitInfo {
    /// Full 40-character commit SHA.
    pub sha: String,
    /// Short 9-character commit SHA.
    pub short_sha: String,
    /// Commit timestamp.
    pub date: String,
    /// First line of the commit message.
    pub message: String,
    /// Branch name queried.
    pub branch: String,
}

/// Async HTTP client for GitHub REST API and optional AUR RPC v5 checks.
#[derive(Debug, Clone)]
pub struct GitHubClient {
    http: Client,
    token: Option<String>,
    rate_limit: Arc<Mutex<Option<RateLimitStatus>>>,
}

impl GitHubClient {
    /// Creates a new client using an optional bearer token.
    pub fn new(token: Option<String>) -> Result<Self, CoreError> {
        let http = Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent("ghpkg/0.1")
            .build()
            .map_err(|err| CoreError::GitHub {
                message: err.to_string(),
                status: None,
            })?;
        Ok(Self {
            http,
            token: token.filter(|t| !t.trim().is_empty()),
            rate_limit: Arc::new(Mutex::new(None)),
        })
    }

    /// Creates a client discovering a token from `GITHUB_TOKEN`, `GH_TOKEN`, or `gh auth token`.
    pub async fn from_env() -> Result<Self, CoreError> {
        let token = discover_token().await;
        Self::new(token)
    }

    /// Returns the most recently observed GitHub API rate-limit status.
    pub fn latest_rate_limit(&self) -> Option<RateLimitStatus> {
        self.rate_limit.lock().ok().and_then(|guard| guard.clone())
    }

    /// Fetches repository metadata.
    pub async fn get_repo(&self, id: &RepoId) -> Result<RepoInfo, CoreError> {
        let path = format!("/repos/{}/{}", id.owner(), id.repo());
        let FetchOutcome::Fresh { value, .. } = self.api_get_json(&path, None).await? else {
            return Err(CoreError::GitHub {
                message: format!("unexpected 304 for {id}"),
                status: Some(304),
            });
        };
        let description = json_str(&value, "description").trim().to_owned();
        let default_branch = {
            let b = json_str(&value, "default_branch").trim();
            if b.is_empty() {
                "main".to_owned()
            } else {
                b.to_owned()
            }
        };
        let license = value
            .get("license")
            .and_then(|v| v.get("spdx_id"))
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.is_empty() && *s != "NOASSERTION")
            .map(str::to_owned);
        let stars = value
            .get("stargazers_count")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        let html_url = {
            let u = json_str(&value, "html_url").trim();
            if u.is_empty() {
                format!("https://github.com/{id}")
            } else {
                u.to_owned()
            }
        };

        Ok(RepoInfo {
            id: id.clone(),
            description,
            default_branch,
            license,
            stars,
            html_url,
        })
    }

    /// Fetches the latest release (honoring `include_prereleases` and falling back to tags).
    pub async fn get_latest_release(
        &self,
        id: &RepoId,
        etag: Option<&str>,
        include_prereleases: bool,
    ) -> Result<Option<FetchOutcome<ReleaseInfo>>, CoreError> {
        if !include_prereleases {
            let path = format!("/repos/{}/{}/releases/latest", id.owner(), id.repo());
            match self.api_get_json(&path, etag).await {
                Ok(FetchOutcome::NotModified) => return Ok(Some(FetchOutcome::NotModified)),
                Ok(FetchOutcome::Fresh { value, etag }) => {
                    return Ok(Some(FetchOutcome::Fresh {
                        value: normalize_release(&value),
                        etag,
                    }));
                }
                Err(CoreError::GitHub {
                    status: Some(404), ..
                }) => {}
                Err(err) => return Err(err),
            }
        }

        let list_path = format!("/repos/{}/{}/releases?per_page=10", id.owner(), id.repo());
        match self.api_get_json(&list_path, etag).await {
            Ok(FetchOutcome::NotModified) => return Ok(Some(FetchOutcome::NotModified)),
            Ok(FetchOutcome::Fresh { value, etag }) => {
                if let Some(arr) = value.as_array()
                    && let Some(rel) = arr.iter().find(|item| {
                        let draft = item
                            .get("draft")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false);
                        let pre = item
                            .get("prerelease")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false);
                        !draft && (include_prereleases || !pre)
                    })
                {
                    return Ok(Some(FetchOutcome::Fresh {
                        value: normalize_release(rel),
                        etag,
                    }));
                }
            }
            Err(CoreError::GitHub {
                status: Some(404), ..
            }) => {}
            Err(err) => return Err(err),
        }

        let tags_path = format!("/repos/{}/{}/tags?per_page=1", id.owner(), id.repo());
        match self.api_get_json(&tags_path, None).await {
            Ok(FetchOutcome::Fresh { value, etag }) => {
                let Some(first) = value.as_array().and_then(|arr| arr.first()) else {
                    return Ok(None);
                };
                let tag_name = json_str(first, "name").trim().to_owned();
                if tag_name.is_empty() {
                    return Ok(None);
                }
                Ok(Some(FetchOutcome::Fresh {
                    value: ReleaseInfo {
                        name: tag_name.clone(),
                        tag_name,
                        published_at: String::new(),
                        body: String::new(),
                        prerelease: false,
                        assets: Vec::new(),
                        is_tag_fallback: true,
                    },
                    etag,
                }))
            }
            Ok(FetchOutcome::NotModified) => Ok(Some(FetchOutcome::NotModified)),
            Err(CoreError::GitHub {
                status: Some(404), ..
            }) => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Fetches the latest commit metadata for `branch`.
    pub async fn get_latest_commit(
        &self,
        id: &RepoId,
        branch: &str,
        etag: Option<&str>,
    ) -> Result<FetchOutcome<CommitInfo>, CoreError> {
        let path = format!("/repos/{}/{}/commits/{branch}", id.owner(), id.repo());
        match self.api_get_json(&path, etag).await? {
            FetchOutcome::NotModified => Ok(FetchOutcome::NotModified),
            FetchOutcome::Fresh { value, etag } => {
                let sha = json_str(&value, "sha").to_owned();
                let short_sha: String = sha.chars().take(9).collect();
                let commit_obj = value.get("commit");
                let date = commit_obj
                    .and_then(|c| c.get("committer").or_else(|| c.get("author")))
                    .map_or_default(|p| json_str(p, "date").to_owned());
                let message = commit_obj.map_or_default(|c| {
                    json_str(c, "message")
                        .lines()
                        .next()
                        .unwrap_or("")
                        .trim()
                        .chars()
                        .take(140)
                        .collect()
                });

                Ok(FetchOutcome::Fresh {
                    value: CommitInfo {
                        sha,
                        short_sha,
                        date,
                        message,
                        branch: branch.to_owned(),
                    },
                    etag,
                })
            }
        }
    }

    /// Lists filenames present at the root of the repository at `git_ref`.
    pub async fn get_root_contents(&self, id: &RepoId, git_ref: Option<&str>) -> Vec<String> {
        let path = match git_ref {
            Some(r) if !r.trim().is_empty() => {
                format!("/repos/{}/{}/contents?ref={r}", id.owner(), id.repo())
            }
            _ => format!("/repos/{}/{}/contents", id.owner(), id.repo()),
        };
        let Ok(FetchOutcome::Fresh { value, .. }) = self.api_get_json(&path, None).await else {
            return Vec::new();
        };
        value.as_array().map_or_default(|items| {
            items
                .iter()
                .filter_map(|item| item.get("name").and_then(serde_json::Value::as_str))
                .map(str::to_owned)
                .collect()
        })
    }

    /// Fetches a small raw text file from `raw.githubusercontent.com`.
    pub async fn fetch_raw_repo_file(
        &self,
        id: &RepoId,
        git_ref: &str,
        rel: &str,
    ) -> Option<String> {
        let clean = rel.trim_start_matches('/');
        if clean.contains("..") {
            return None;
        }
        let url = format!(
            "https://raw.githubusercontent.com/{}/{}/{git_ref}/{clean}",
            id.owner(),
            id.repo()
        );
        self.fetch_text_url(&url).await.ok()
    }

    /// Fetches text from an allowlisted HTTPS GitHub origin with a strict size cap.
    pub async fn fetch_text_url(&self, url: &str) -> Result<String, CoreError> {
        if !ALLOWED_TEXT_PREFIXES
            .iter()
            .any(|prefix| url.starts_with(prefix))
        {
            return Err(CoreError::UnsupportedHost {
                url: url.to_owned(),
            });
        }
        let resp = self
            .http
            .get(url)
            .header(USER_AGENT, "ghpkg/0.1")
            .send()
            .await
            .map_err(|err| CoreError::GitHub {
                message: err.to_string(),
                status: None,
            })?;
        if !resp.status().is_success() {
            return Err(CoreError::GitHub {
                message: format!("failed fetching {url}: HTTP {}", resp.status().as_u16()),
                status: Some(resp.status().as_u16()),
            });
        }
        let bytes = resp.bytes().await.map_err(|err| CoreError::GitHub {
            message: err.to_string(),
            status: None,
        })?;
        if bytes.len() > MAX_TEXT_BYTES {
            return Err(CoreError::GitHub {
                message: format!("text asset exceeded {MAX_TEXT_BYTES} byte limit"),
                status: None,
            });
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Optional non-blocking AUR RPC v5 lookup for collision awareness.
    pub async fn query_aur_info(&self, base_name: &str) -> Option<AurPackageInfo> {
        let url = format!("{AUR_RPC_BASE}?arg[]={base_name}");
        let resp = self
            .http
            .get(&url)
            .timeout(Duration::from_secs(4))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let value: serde_json::Value = resp.json().await.ok()?;
        let first = value.get("results")?.as_array()?.first()?;
        Some(AurPackageInfo {
            name: json_str(first, "Name").to_owned(),
            version: json_str(first, "Version").to_owned(),
            url: first
                .get("URL")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
        })
    }

    async fn api_get_json(
        &self,
        path: &str,
        etag: Option<&str>,
    ) -> Result<FetchOutcome<serde_json::Value>, CoreError> {
        let url = format!("{GITHUB_API_BASE}{path}");
        let mut req = self
            .http
            .get(&url)
            .header(ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(ref token) = self.token {
            req = req.header(AUTHORIZATION, format!("Bearer {token}"));
        }
        if let Some(tag) = etag {
            req = req.header(IF_NONE_MATCH, tag);
        }

        let resp = req.send().await.map_err(|err| CoreError::GitHub {
            message: err.to_string(),
            status: None,
        })?;
        self.record_rate_limit(resp.headers());

        let status = resp.status();
        if status == StatusCode::NOT_MODIFIED {
            return Ok(FetchOutcome::NotModified);
        }
        if status == StatusCode::FORBIDDEN || status == StatusCode::TOO_MANY_REQUESTS {
            let remaining = header_u32(resp.headers(), "x-ratelimit-remaining");
            if remaining == Some(0) {
                let reset_at =
                    header_i64(resp.headers(), "x-ratelimit-reset").map(format_unix_rfc3339);
                return Err(CoreError::RateLimited { reset_at });
            }
            return Err(CoreError::GitHub {
                message: format!("access denied ({})", status.as_u16()),
                status: Some(status.as_u16()),
            });
        }
        if !status.is_success() {
            return Err(CoreError::GitHub {
                message: format!("http {} for {path}", status.as_u16()),
                status: Some(status.as_u16()),
            });
        }

        let new_etag = resp
            .headers()
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let bytes = resp.bytes().await.map_err(|err| CoreError::GitHub {
            message: err.to_string(),
            status: Some(status.as_u16()),
        })?;
        if bytes.len() > MAX_API_BYTES {
            return Err(CoreError::GitHub {
                message: format!("response exceeded {MAX_API_BYTES} byte limit"),
                status: Some(status.as_u16()),
            });
        }
        let value = serde_json::from_slice(&bytes).map_err(|err| CoreError::GitHub {
            message: format!("invalid json response: {err}"),
            status: Some(status.as_u16()),
        })?;
        Ok(FetchOutcome::Fresh {
            value,
            etag: new_etag,
        })
    }

    fn record_rate_limit(&self, headers: &HeaderMap) {
        if let (Some(remaining), Some(limit)) = (
            header_u32(headers, "x-ratelimit-remaining"),
            header_u32(headers, "x-ratelimit-limit"),
        ) {
            let reset_at = header_i64(headers, "x-ratelimit-reset").map(format_unix_rfc3339);
            if let Ok(mut guard) = self.rate_limit.lock() {
                *guard = Some(RateLimitStatus {
                    remaining,
                    limit,
                    reset_at,
                });
            }
        }
    }
}

fn normalize_release(val: &serde_json::Value) -> ReleaseInfo {
    let assets = val
        .get("assets")
        .and_then(serde_json::Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|asset| {
                    let name = json_str(asset, "name");
                    let download_url = json_str(asset, "browser_download_url");
                    if name.is_empty() || download_url.is_empty() {
                        return None;
                    }
                    Some(ReleaseAsset {
                        name: name.to_owned(),
                        size: asset
                            .get("size")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0),
                        download_url: download_url.to_owned(),
                    })
                })
                .collect()
        });

    ReleaseInfo {
        tag_name: json_str(val, "tag_name").to_owned(),
        name: json_str(val, "name").to_owned(),
        published_at: json_str(val, "published_at").to_owned(),
        body: json_str(val, "body").to_owned(),
        prerelease: val
            .get("prerelease")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        assets,
        is_tag_fallback: false,
    }
}

async fn discover_token() -> Option<String> {
    for key in ["GITHUB_TOKEN", "GH_TOKEN"] {
        if let Ok(val) = env::var(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    let output = Command::new("gh")
        .args(["auth", "token"])
        .output()
        .await
        .ok()?;
    if output.status.success() {
        let token = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !token.is_empty() {
            return Some(token);
        }
    }
    None
}

fn json_str<'a>(val: &'a serde_json::Value, key: &str) -> &'a str {
    val.get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
}

fn header_u32(headers: &HeaderMap, key: &str) -> Option<u32> {
    headers.get(key)?.to_str().ok()?.parse().ok()
}

fn header_i64(headers: &HeaderMap, key: &str) -> Option<i64> {
    headers.get(key)?.to_str().ok()?.parse().ok()
}
