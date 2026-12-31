//! Validation is separate from approval, installation, action registration and execution.
mod archive;
pub(crate) mod icon;
mod manifest;
pub(crate) mod path;
pub(crate) mod preflight;
mod urls;
pub mod wire;

pub use crate::archive::{
    VerifiedAsset, MAX_ARCHIVE_BYTES, MAX_ASSET_BYTES, MAX_COMPRESSION_RATIO, MAX_ENTRIES,
    MAX_EXPANDED_BYTES, MAX_MANIFEST_BYTES,
};
pub use archive::VerifiedWebPackage;
pub use manifest::{parse_manifest, validate_manifest};
pub use urls::{granted_url, MAX_URL_BYTES};

#[cfg(test)]
mod tests;
