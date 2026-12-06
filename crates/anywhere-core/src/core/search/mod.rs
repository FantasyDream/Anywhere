//! Turning a query plus contexts into the list the user sees.
pub mod candidate;
pub mod candidate_source;
pub mod engine;
pub mod fallback;
pub use anywhere_search::{pinyin, query};

pub mod scope;
