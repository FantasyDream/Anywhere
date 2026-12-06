//! Deterministic text matching and scoring shared by candidate sources.
//! Callers supply searchable fields, usage statistics and the current time.
pub mod pinyin;
pub mod query;
pub mod score;
