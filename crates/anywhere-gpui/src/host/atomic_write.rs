//! Atomic replacement of local host preferences and directory bookmarks.
use anyhow::{Context, Result};
use std::path::Path;

pub(super) fn atomic_write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("settings path has no parent")?;
    std::fs::create_dir_all(parent)?;
    anywhere_platform::private_storage::replace_file(path, bytes)
}
