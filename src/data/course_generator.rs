//! Contains the logic to generate special types of courses on the fly.
//!
//! This module adds support for declaring special types of courses whose manifests are
//! auto-generated on the fly when Trane first opens the library in which they belong. Doing so
//! allows users to declare complex courses with minimal configuration and ensures the generated
//! manifests always match the current version of Trane.

pub mod aural_training;
pub mod knowledge_base;
pub mod literacy;
pub mod transcription;

/// Calls `make_variant` with the short ID when `file_name` ends with `suffix`.
pub(crate) fn with_suffix<T>(
    file_name: &str,
    suffix: &str,
    make_variant: impl FnOnce(String) -> T,
) -> Option<T> {
    file_name
        .strip_suffix(suffix)
        .map(|short_id| make_variant(short_id.to_string()))
}
