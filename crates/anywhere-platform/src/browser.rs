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
pub const MAX_BOOKMARKS_PER_PROFILE: usize = 50_000;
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

pub fn read_profile_bookmarks(
    profile: &BrowserProfile,
    path: &Path,
) -> Result<Vec<BrowserBookmark>> {
    let bytes = read_bounded_bytes(path, MAX_BROWSER_JSON_BYTES)?;
    parse_bookmarks_json(&bytes, profile)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BookmarkVisitReport {
    pub truncated: bool,
}

pub fn visit_profile_bookmarks(
    profile: &BrowserProfile,
    path: &Path,
    visitor: &mut dyn FnMut(BrowserBookmark) -> bool,
) -> Result<BookmarkVisitReport> {
    let bytes = read_bounded_bytes(path, MAX_BROWSER_JSON_BYTES)?;
    visit_bookmarks_json(&bytes, profile, visitor)
}

pub fn parse_bookmarks_json(
    bytes: &[u8],
    profile: &BrowserProfile,
) -> Result<Vec<BrowserBookmark>> {
    let mut items = Vec::new();
    visit_bookmarks_json(bytes, profile, &mut |bookmark| {
        items.push(bookmark);
        true
    })?;
    Ok(items)
}

pub fn visit_bookmarks_json(
    bytes: &[u8],
    profile: &BrowserProfile,
    visitor: &mut dyn FnMut(BrowserBookmark) -> bool,
) -> Result<BookmarkVisitReport> {
    let mut state = bookmarks_stream::ParseState::default();
    let mut de = serde_json::Deserializer::from_slice(bytes);
    serde::de::DeserializeSeed::deserialize(
        bookmarks_stream::BookmarksFileSeed(&mut state),
        &mut de,
    )
    .context("parse browser Bookmarks JSON")?;
    de.end().context("parse browser Bookmarks JSON")?;
    ensure!(state.saw_roots, "missing Bookmarks roots object");

    let resolved_paths = bookmarks_stream::resolve_folder_paths(&state.folders);
    let mut emitted = 0usize;
    for raw in state.bookmarks {
        let Some(folder_path) = resolved_paths[raw.folder_idx].as_ref() else {
            continue;
        };
        emitted += 1;
        let bookmark_id = raw
            .guid
            .as_deref()
            .or(raw.id.as_deref())
            .filter(|id| !id.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("bm-{emitted}"));
        let keep_going = visitor(BrowserBookmark {
            browser: profile.browser,
            profile_id: profile.id.clone(),
            profile_name: profile.display_name.clone(),
            bookmark_id,
            title: raw.title,
            url: raw.url,
            folder_path: folder_path.clone(),
        });
        if !keep_going {
            break;
        }
    }
    Ok(BookmarkVisitReport {
        truncated: state.limit_reached,
    })
}

mod bookmarks_stream {
    use super::{validate_browser_url, MAX_BOOKMARKS_PER_PROFILE, MAX_BOOKMARK_DEPTH};
    use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};

    pub(super) struct FolderMeta {
        pub parent: Option<usize>,
        pub name: Option<String>,
        pub fallback: String,
        pub valid: bool,
    }

    pub(super) struct RawBookmark {
        pub folder_idx: usize,
        pub title: String,
        pub url: String,
        pub guid: Option<String>,
        pub id: Option<String>,
    }

    #[derive(Default)]
    pub(super) struct ParseState {
        pub folders: Vec<FolderMeta>,
        pub bookmarks: Vec<RawBookmark>,
        pub saw_roots: bool,
        pub limit_reached: bool,
    }

    pub(super) fn resolve_folder_paths(folders: &[FolderMeta]) -> Vec<Option<String>> {
        let mut resolved: Vec<Option<String>> = vec![None; folders.len()];
        for (idx, folder) in folders.iter().enumerate() {
            if !folder.valid {
                continue;
            }
            resolved[idx] = match folder.parent {
                None => Some(
                    folder
                        .name
                        .clone()
                        .unwrap_or_else(|| folder.fallback.clone()),
                ),
                Some(parent_idx) => resolved[parent_idx]
                    .as_ref()
                    .map(|parent_path| match &folder.name {
                        Some(name) if parent_path.is_empty() => name.clone(),
                        Some(name) => format!("{parent_path} / {name}"),
                        None => parent_path.clone(),
                    }),
            };
        }
        resolved
    }

    pub(super) struct BookmarksFileSeed<'a>(pub &'a mut ParseState);

    impl<'de> DeserializeSeed<'de> for BookmarksFileSeed<'_> {
        type Value = ();
        fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
            struct FileVisitor<'a>(&'a mut ParseState);
            impl<'de> Visitor<'de> for FileVisitor<'_> {
                type Value = ();
                fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.write_str("browser bookmarks JSON object")
                }
                fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
                    while let Some(key) = map.next_key::<String>()? {
                        if key == "roots" {
                            self.0.saw_roots = true;
                            map.next_value_seed(RootsSeed(self.0))?;
                        } else {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                    Ok(())
                }
            }
            deserializer.deserialize_map(FileVisitor(self.0))
        }
    }

    struct RootsSeed<'a>(&'a mut ParseState);

    impl<'de> DeserializeSeed<'de> for RootsSeed<'_> {
        type Value = ();
        fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
            struct RootsVisitor<'a>(&'a mut ParseState);
            impl<'de> Visitor<'de> for RootsVisitor<'_> {
                type Value = ();
                fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.write_str("Bookmarks roots object")
                }
                fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
                    while let Some(key) = map.next_key::<String>()? {
                        let fallback = match key.as_str() {
                            "bookmark_bar" => "Bookmarks Bar".to_owned(),
                            "other" => "Other Bookmarks".to_owned(),
                            "synced" => "Synced Bookmarks".to_owned(),
                            other => other.to_owned(),
                        };
                        let root_override =
                            matches!(key.as_str(), "bookmark_bar" | "other" | "synced");
                        map.next_value_seed(NodeOrIgnoredSeed {
                            state: self.0,
                            parent: None,
                            fallback,
                            root_override,
                            depth: 0,
                        })?;
                    }
                    Ok(())
                }
            }
            deserializer.deserialize_map(RootsVisitor(self.0))
        }
    }

    struct NodeOrIgnoredSeed<'a> {
        state: &'a mut ParseState,
        parent: Option<usize>,
        fallback: String,
        root_override: bool,
        depth: usize,
    }

    impl<'de> DeserializeSeed<'de> for NodeOrIgnoredSeed<'_> {
        type Value = ();
        fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
            if self.depth > MAX_BOOKMARK_DEPTH {
                return Err(serde::de::Error::custom(format!(
                    "bookmark folder depth exceeded {MAX_BOOKMARK_DEPTH}"
                )));
            }
            deserializer.deserialize_any(NodeVisitor {
                state: self.state,
                parent: self.parent,
                fallback: self.fallback,
                root_override: self.root_override,
                depth: self.depth,
            })
        }
    }

    macro_rules! ignore_scalar_visitors {
        () => {
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<(), E> {
                Ok(())
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<(), E> {
                Ok(())
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<(), E> {
                Ok(())
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<(), E> {
                Ok(())
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<(), E> {
                Ok(())
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<(), E> {
                Ok(())
            }
        };
    }

    struct NodeVisitor<'a> {
        state: &'a mut ParseState,
        parent: Option<usize>,
        fallback: String,
        root_override: bool,
        depth: usize,
    }

    impl<'de> Visitor<'de> for NodeVisitor<'_> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("bookmark node")
        }
        ignore_scalar_visitors!();
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
            while seq.next_element::<IgnoredAny>()?.is_some() {}
            Ok(())
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
            let folder_idx = self.state.folders.len();
            self.state.folders.push(FolderMeta {
                parent: self.parent,
                name: None,
                fallback: self.fallback,
                valid: false,
            });
            let mut node_type: Option<String> = None;
            let mut name: Option<String> = None;
            let mut url: Option<String> = None;
            let mut guid: Option<String> = None;
            let mut id: Option<String> = None;
            while let Some(key) = map.next_key::<String>()? {
                match key.as_str() {
                    "type" => node_type = map.next_value::<Option<String>>()?,
                    "name" => name = map.next_value::<Option<String>>()?,
                    "url" => url = map.next_value::<Option<String>>()?,
                    "guid" => guid = map.next_value::<Option<String>>()?,
                    "id" => id = map.next_value::<Option<String>>()?,
                    "children" => map.next_value_seed(ChildrenSeed {
                        state: self.state,
                        parent: folder_idx,
                        depth: self.depth + 1,
                    })?,
                    _ => {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
            }
            record_node(
                self.state,
                self.parent,
                folder_idx,
                self.root_override,
                node_type.as_deref(),
                name.as_deref(),
                url.as_deref(),
                guid,
                id,
            );
            Ok(())
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn record_node(
        state: &mut ParseState,
        parent: Option<usize>,
        folder_idx: usize,
        root_override: bool,
        node_type: Option<&str>,
        name: Option<&str>,
        url: Option<&str>,
        guid: Option<String>,
        id: Option<String>,
    ) {
        match node_type.unwrap_or("folder") {
            "url" => {
                if let (Some(parent), Some(raw_url)) = (parent, url) {
                    if let Some(valid_url) = validate_browser_url(raw_url) {
                        if state.bookmarks.len() < MAX_BOOKMARKS_PER_PROFILE {
                            let trimmed = name.map(str::trim).unwrap_or_default();
                            let title = if trimmed.is_empty() {
                                valid_url.clone()
                            } else {
                                trimmed.to_owned()
                            };
                            state.bookmarks.push(RawBookmark {
                                folder_idx: parent,
                                title,
                                url: valid_url,
                                guid,
                                id,
                            });
                        } else {
                            state.limit_reached = true;
                        }
                    }
                }
            }
            "folder" => {
                state.folders[folder_idx].valid = true;
                if !root_override {
                    state.folders[folder_idx].name = name
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                }
            }
            _ => {}
        }
    }

    struct ChildrenSeed<'a> {
        state: &'a mut ParseState,
        parent: usize,
        depth: usize,
    }

    impl<'de> DeserializeSeed<'de> for ChildrenSeed<'_> {
        type Value = ();
        fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
            deserializer.deserialize_any(ChildrenVisitor {
                state: self.state,
                parent: self.parent,
                depth: self.depth,
            })
        }
    }

    struct ChildrenVisitor<'a> {
        state: &'a mut ParseState,
        parent: usize,
        depth: usize,
    }

    impl<'de> Visitor<'de> for ChildrenVisitor<'_> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("bookmark children array")
        }
        ignore_scalar_visitors!();
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
            while map.next_key::<IgnoredAny>()?.is_some() {
                map.next_value::<IgnoredAny>()?;
            }
            Ok(())
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
            while seq
                .next_element_seed(NodeOrIgnoredSeed {
                    state: self.state,
                    parent: Some(self.parent),
                    fallback: String::new(),
                    root_override: false,
                    depth: self.depth,
                })?
                .is_some()
            {}
            Ok(())
        }
    }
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
