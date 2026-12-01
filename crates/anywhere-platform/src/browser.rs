//! Cross-platform Chrome/Edge profile, bookmark JSON, and live-tab DTO contracts.
use crate::paths::open_regular_read;
use crate::ApplicationInfo;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::{Path, PathBuf},
};

const MAX_BROWSER_JSON_BYTES: usize = 8 * 1024 * 1024;
const MAX_BOOKMARK_DEPTH: usize = 64;
const MAX_BOOKMARKS_PER_PROFILE: usize = 50_000;
const MAX_BROWSER_URL_BYTES: usize = 16 * 1024;
const MAX_TARGET_ID_BYTES: usize = 64;
const MAX_PROFILE_NAME_BYTES: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserKind {
    Chrome,
    Edge,
}

impl BrowserKind {
    pub const ALL: [Self; 2] = [Self::Chrome, Self::Edge];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Chrome => "chrome",
            Self::Edge => "edge",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Chrome => "Google Chrome",
            Self::Edge => "Microsoft Edge",
        }
    }

    pub const fn bundle_ids(self) -> &'static [&'static str] {
        match self {
            Self::Chrome => &["com.google.Chrome"],
            Self::Edge => &["com.microsoft.edgemac"],
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "chrome" | "com.google.chrome" => Some(Self::Chrome),
            "edge" | "com.microsoft.edgemac" => Some(Self::Edge),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserProfile {
    pub browser: BrowserKind,
    pub id: String,
    pub display_name: String,
    pub directory: PathBuf,
    pub bookmarks_path: Option<PathBuf>,
    pub history_path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningBrowserInstance {
    pub browser: BrowserKind,
    pub application: ApplicationInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserTabTarget {
    pub browser: BrowserKind,
    pub pid: i32,
    pub instance_id: String,
    pub window_id: String,
    pub tab_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserTab {
    pub target: BrowserTabTarget,
    pub window_title: String,
    pub title: String,
    pub url: String,
    pub active: bool,
    pub incognito: bool,
    pub window_index: u32,
    pub tab_index: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum BrowserTabsAvailability {
    Ready,
    NotRunning,
    PermissionDenied,
    UnsupportedPlatform,
    Unavailable { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserTabsSnapshot {
    pub browser: BrowserKind,
    pub availability: BrowserTabsAvailability,
    pub tabs: Vec<BrowserTab>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserBookmark {
    pub browser: BrowserKind,
    pub profile_id: String,
    pub profile_name: String,
    pub bookmark_id: String,
    pub title: String,
    pub url: String,
    pub folder_path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserUserDataSnapshot {
    pub profiles: Vec<BrowserProfile>,
    pub bookmarks: Vec<BrowserBookmark>,
    pub warnings: Vec<String>,
}

pub fn valid_target_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_TARGET_ID_BYTES
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

pub fn valid_profile_dir_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_PROFILE_NAME_BYTES
        && !name.starts_with('-')
        && !matches!(name, "." | "..")
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && !name.chars().any(char::is_control)
}

pub fn validate_browser_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_BROWSER_URL_BYTES
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return None;
    }
    Some(parsed.into())
}

pub fn sanitize_tab_display_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_BROWSER_URL_BYTES
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    if matches!(scheme.as_str(), "javascript" | "data" | "vbscript") {
        return None;
    }
    Some(parsed.into())
}

pub fn default_user_data_roots(browser: BrowserKind) -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let rel = match browser {
            BrowserKind::Chrome => "Google/Chrome",
            BrowserKind::Edge => "Microsoft Edge",
        };
        crate::paths::configuration_directory()
            .into_iter()
            .map(|root| root.join(rel))
            .collect()
    }
    #[cfg(windows)]
    {
        let rel = match browser {
            BrowserKind::Chrome => r"Google\Chrome\User Data",
            BrowserKind::Edge => r"Microsoft\Edge\User Data",
        };
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| {
                crate::paths::home_directory().map(|home| home.join("AppData").join("Local"))
            });
        base.into_iter().map(|root| root.join(rel)).collect()
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let rel = match browser {
            BrowserKind::Chrome => "google-chrome",
            BrowserKind::Edge => "microsoft-edge",
        };
        crate::paths::configuration_directory()
            .into_iter()
            .map(|root| root.join(rel))
            .collect()
    }
}

pub fn discover_profiles_at(root: &Path, browser: BrowserKind) -> Vec<BrowserProfile> {
    let mut warnings = Vec::new();
    discover_profiles_inner(root, browser, &mut warnings)
}

pub fn read_browser_user_data(root: &Path, browser: BrowserKind) -> BrowserUserDataSnapshot {
    let mut snapshot = BrowserUserDataSnapshot::default();
    let profiles = discover_profiles_inner(root, browser, &mut snapshot.warnings);
    for profile in &profiles {
        let Some(bookmarks_path) = &profile.bookmarks_path else {
            continue;
        };
        match read_profile_bookmarks(profile, bookmarks_path) {
            Ok(mut items) => snapshot.bookmarks.append(&mut items),
            Err(error) => snapshot.warnings.push(format!(
                "{} bookmarks ({}): {error}",
                browser.display_name(),
                profile.id
            )),
        }
    }
    snapshot.profiles = profiles;
    snapshot
}

fn discover_profiles_inner(
    root: &Path,
    browser: BrowserKind,
    warnings: &mut Vec<String>,
) -> Vec<BrowserProfile> {
    let Ok(root_meta) = std::fs::symlink_metadata(root) else {
        return Vec::new();
    };
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Vec::new();
    }
    let Ok(canonical_root) = root.canonicalize() else {
        return Vec::new();
    };

    let info_cache = match read_local_state_profiles(&canonical_root.join("Local State")) {
        Ok(cache) => cache,
        Err(error) => {
            warnings.push(format!("{} Local State: {error}", browser.display_name()));
            BTreeMap::new()
        }
    };

    let mut candidate_dirs = BTreeSet::new();
    for dir_name in info_cache.keys() {
        if valid_profile_dir_name(dir_name) {
            candidate_dirs.insert(dir_name.clone());
        }
    }
    if let Ok(entries) = std::fs::read_dir(&canonical_root) {
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if valid_profile_dir_name(&name) && (name == "Default" || name.starts_with("Profile "))
            {
                candidate_dirs.insert(name);
            }
        }
    }

    let mut profiles = Vec::new();
    for dir_name in candidate_dirs {
        let dir_path = canonical_root.join(&dir_name);
        let Ok(meta) = std::fs::symlink_metadata(&dir_path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        let Ok(canonical_dir) = dir_path.canonicalize() else {
            continue;
        };
        if !canonical_dir.starts_with(&canonical_root) {
            continue;
        }
        let bookmarks_path = existing_regular_file(&canonical_dir.join("Bookmarks"));
        let history_path = existing_regular_file(&canonical_dir.join("History"));
        if bookmarks_path.is_none() && history_path.is_none() {
            continue;
        }
        let display_name = info_cache
            .get(&dir_name)
            .filter(|name| !name.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| dir_name.clone());
        profiles.push(BrowserProfile {
            browser,
            id: dir_name,
            display_name,
            directory: canonical_dir,
            bookmarks_path,
            history_path,
        });
    }
    profiles.sort_by(|left, right| {
        (left.id != "Default")
            .cmp(&(right.id != "Default"))
            .then_with(|| left.display_name.cmp(&right.display_name))
            .then_with(|| left.id.cmp(&right.id))
    });
    profiles
}

fn existing_regular_file(path: &Path) -> Option<PathBuf> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    let parent = path.parent()?.canonicalize().ok()?;
    let canonical = path.canonicalize().ok()?;
    canonical.starts_with(&parent).then_some(canonical)
}

fn read_bounded_bytes(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let meta = std::fs::symlink_metadata(path)?;
    ensure!(
        !meta.file_type().is_symlink() && meta.is_file(),
        "expected non-symlink regular file"
    );
    let file = open_regular_read(path)?;
    let mut bytes = Vec::new();
    file.take((limit + 1) as u64).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "file exceeded {limit} byte budget");
    Ok(bytes)
}

fn read_local_state_profiles(path: &Path) -> Result<BTreeMap<String, String>> {
    if std::fs::symlink_metadata(path).is_err() {
        return Ok(BTreeMap::new());
    }
    let bytes = read_bounded_bytes(path, MAX_BROWSER_JSON_BYTES)?;
    let root: Value = serde_json::from_slice(&bytes).context("parse browser Local State JSON")?;
    let mut profiles = BTreeMap::new();
    let Some(cache) = root
        .get("profile")
        .and_then(|profile| profile.get("info_cache"))
        .and_then(|cache| cache.as_object())
    else {
        return Ok(profiles);
    };
    for (dir_name, entry) in cache {
        if !valid_profile_dir_name(dir_name) {
            continue;
        }
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| dir_name.clone());
        profiles.insert(dir_name.clone(), name);
    }
    Ok(profiles)
}

fn read_profile_bookmarks(profile: &BrowserProfile, path: &Path) -> Result<Vec<BrowserBookmark>> {
    let bytes = read_bounded_bytes(path, MAX_BROWSER_JSON_BYTES)?;
    parse_bookmarks_json(&bytes, profile)
}

pub fn parse_bookmarks_json(
    bytes: &[u8],
    profile: &BrowserProfile,
) -> Result<Vec<BrowserBookmark>> {
    let root: Value = serde_json::from_slice(bytes).context("parse browser Bookmarks JSON")?;
    let roots = root
        .get("roots")
        .and_then(Value::as_object)
        .context("missing Bookmarks roots object")?;
    let mut items = Vec::new();
    for (key, node) in roots {
        if !node.is_object() {
            continue;
        }
        let root_title = match key.as_str() {
            "bookmark_bar" => "Bookmarks Bar",
            "other" => "Other Bookmarks",
            "synced" => "Synced Bookmarks",
            other => node
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .unwrap_or(other),
        };
        collect_bookmark_nodes(node, profile, &[root_title.to_owned()], 0, &mut items)?;
    }
    Ok(items)
}

fn collect_bookmark_nodes(
    node: &Value,
    profile: &BrowserProfile,
    folders: &[String],
    depth: usize,
    output: &mut Vec<BrowserBookmark>,
) -> Result<()> {
    ensure!(
        depth <= MAX_BOOKMARK_DEPTH,
        "bookmark folder depth exceeded {MAX_BOOKMARK_DEPTH}"
    );
    let node_type = node.get("type").and_then(Value::as_str).unwrap_or("folder");
    match node_type {
        "url" => {
            if output.len() >= MAX_BOOKMARKS_PER_PROFILE {
                return Ok(());
            }
            let Some(raw_url) = node.get("url").and_then(Value::as_str) else {
                return Ok(());
            };
            let Some(url) = validate_browser_url(raw_url) else {
                return Ok(());
            };
            let raw_title = node
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or_default();
            let title = if raw_title.is_empty() {
                url.clone()
            } else {
                raw_title.to_owned()
            };
            let bookmark_id = node
                .get("guid")
                .and_then(Value::as_str)
                .or_else(|| node.get("id").and_then(Value::as_str))
                .filter(|id| !id.trim().is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("bm-{}", output.len() + 1));
            output.push(BrowserBookmark {
                browser: profile.browser,
                profile_id: profile.id.clone(),
                profile_name: profile.display_name.clone(),
                bookmark_id,
                title,
                url,
                folder_path: folders.join(" / "),
            });
        }
        "folder" => {
            let Some(children) = node.get("children").and_then(Value::as_array) else {
                return Ok(());
            };
            let folder_name = node
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty());
            let mut next_folders = folders.to_vec();
            if depth > 0 {
                if let Some(name) = folder_name {
                    next_folders.push(name.to_owned());
                }
            }
            for child in children {
                collect_bookmark_nodes(child, profile, &next_folders, depth + 1, output)?;
                if output.len() >= MAX_BOOKMARKS_PER_PROFILE {
                    break;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bookmarks_preserve_nested_folders_multiple_profiles_and_filter_unsafe_urls() {
        let root = tempfile::tempdir().unwrap();
        let default_dir = root.path().join("Default");
        let work_dir = root.path().join("Profile 1");
        let corrupt_dir = root.path().join("Profile 2");
        #[cfg(unix)]
        let outside_dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(&default_dir).unwrap();
        std::fs::create_dir_all(&work_dir).unwrap();
        std::fs::create_dir_all(&corrupt_dir).unwrap();
        std::fs::write(
            root.path().join("Local State"),
            br#"{"profile":{"info_cache":{"Default":{"name":"Personal"},"Profile 1":{"name":"Work"},"Profile 2":{"name":"Broken"}}}}"#,
        )
        .unwrap();

        let shared_bookmarks = br#"{
          "roots": {
            "bookmark_bar": {
              "type": "folder",
              "name": "Bookmarks Bar",
              "children": [
                {
                  "type": "folder",
                  "name": "Engineering",
                  "children": [
                    {
                      "type": "folder",
                      "name": "Docs",
                      "children": [
                        {"type": "url", "id": "1", "guid": "g1", "name": "Rust Docs", "url": "https://doc.rust-lang.org/std/"},
                        {"type": "url", "id": "2", "name": "XSS", "url": "javascript:alert(1)"},
                        {"type": "url", "id": "3", "name": "Local", "url": "file:///etc/passwd"},
                        {"type": "url", "id": "4", "name": "Chrome Settings", "url": "chrome://settings"}
                      ]
                    }
                  ]
                }
              ]
            },
            "other": {
              "type": "folder",
              "name": "Other Bookmarks",
              "children": [
                {"type": "url", "id": "5", "guid": "g5", "name": "Same URL In Other Folder", "url": "https://doc.rust-lang.org/std/"}
              ]
            }
          }
        }"#;
        std::fs::write(default_dir.join("Bookmarks"), shared_bookmarks).unwrap();
        std::fs::write(work_dir.join("Bookmarks"), shared_bookmarks).unwrap();
        std::fs::write(corrupt_dir.join("Bookmarks"), b"{not valid json").unwrap();

        #[cfg(unix)]
        std::os::unix::fs::symlink(outside_dir.path(), root.path().join("Profile 9")).unwrap();

        let snapshot = read_browser_user_data(root.path(), BrowserKind::Chrome);
        assert_eq!(snapshot.profiles.len(), 3);
        assert_eq!(snapshot.warnings.len(), 1);
        assert!(snapshot.warnings[0].contains("Profile 2"));

        // Same URL kept separately across both Personal & Work profiles and both folders.
        assert_eq!(snapshot.bookmarks.len(), 4);
        assert!(snapshot
            .bookmarks
            .iter()
            .all(|b| b.url == "https://doc.rust-lang.org/std/"));
        assert!(snapshot.bookmarks.iter().any(|b| b.profile_id == "Default"
            && b.profile_name == "Personal"
            && b.folder_path == "Bookmarks Bar / Engineering / Docs"));
        assert!(snapshot
            .bookmarks
            .iter()
            .any(|b| b.profile_id == "Profile 1"
                && b.profile_name == "Work"
                && b.folder_path == "Other Bookmarks"));
    }

    #[test]
    fn validates_profile_names_and_target_ids() {
        assert!(valid_profile_dir_name("Default"));
        assert!(valid_profile_dir_name("Profile 12"));
        assert!(!valid_profile_dir_name("../Default"));
        assert!(!valid_profile_dir_name("-evil"));
        assert!(!valid_profile_dir_name("a/b"));

        assert!(valid_target_id("123456"));
        assert!(valid_target_id("win_1-tab_2"));
        assert!(!valid_target_id(""));
        assert!(!valid_target_id("12\" or true"));
    }
}
