//! Minimal deterministic query parsing and field matching.
//!
//! Literal names and metadata retain their tiers; pinyin is a lower-ranked fallback.

use std::collections::HashSet;

const MAX_DEDUP_TOKENS: usize = 4096;

/// Trim, lowercase and lazily split on whitespace into non-empty tokens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub raw_input: String,
    pub normalized_query: String,
    compact: String,
    /// Byte spans in `normalized_query` for the first `MAX_DEDUP_TOKENS` unique tokens.
    unique_tokens: Vec<(u32, u32)>,
    /// Start byte offset in `normalized_query` when unique tokens exceed `MAX_DEDUP_TOKENS`.
    overflow_tail_start: Option<usize>,
}

impl Query {
    pub fn parse(raw_input: &str) -> Self {
        let normalized_query = raw_input.trim().to_lowercase();
        let compact = normalized_query
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect();
        let (unique_tokens, overflow_tail_start) = index_unique_tokens(&normalized_query);
        Self {
            raw_input: raw_input.to_owned(),
            normalized_query,
            compact,
            unique_tokens,
            overflow_tail_start,
        }
    }

    /// Iterate normalized whitespace-delimited tokens without allocating per word.
    pub fn tokens(&self) -> std::str::SplitWhitespace<'_> {
        self.normalized_query.split_whitespace()
    }

    /// Unique tokens captured in first-seen order (up to the bounded cap).
    pub fn dedup_tokens(&self) -> impl Iterator<Item = &str> {
        self.unique_tokens
            .iter()
            .map(|&(start, end)| &self.normalized_query[start as usize..end as usize])
    }

    /// Byte offset in `normalized_query` where unindexed overflow tokens begin, if capped.
    pub fn overflow_tail_start(&self) -> Option<usize> {
        self.overflow_tail_start
    }

    /// Unique normalized tokens up to the deduplication cap, followed by any overflow tail.
    pub fn unique_or_tail_tokens(&self) -> impl Iterator<Item = &str> {
        let tail = self
            .overflow_tail_start
            .map(|start| self.normalized_query[start..].split_whitespace())
            .into_iter()
            .flatten();
        self.dedup_tokens().chain(tail)
    }

    /// Returns `true` iff every token in the normalized query satisfies `predicate`.
    pub fn all_tokens_match(&self, mut predicate: impl FnMut(&str) -> bool) -> bool {
        if !self.dedup_tokens().all(&mut predicate) {
            return false;
        }
        match self.overflow_tail_start {
            Some(start) => self.normalized_query[start..]
                .split_whitespace()
                .all(predicate),
            None => true,
        }
    }

    /// The normalized query with separators removed.
    ///
    /// Lets a user type a name without its separators: `abdown` → ABDownloadManager.
    ///
    /// Only separators are dropped. **All** letters and digits survive, including
    /// non-ASCII ones: filtering to ASCII deleted a Chinese token outright, so
    /// `google 不存在` compacted to `google` and matched Google Chrome even though the
    /// second token matched nothing. That is discarding query information, which is
    /// not the same as "no Chinese segmentation".
    pub fn compact(&self) -> &str {
        &self.compact
    }

    /// A query with no tokens is Context Home, not a search.
    pub fn is_empty(&self) -> bool {
        self.normalized_query.is_empty()
    }
}

/// How well a candidate's searchable fields matched the query.
///
/// Ordered best-first; a higher score always outranks a lower one regardless of
/// usage history, so the query tier dominates every other ranking term.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MatchLevel {
    /// Chinese full pinyin or initials; literal matches always rank higher.
    Transliteration,
    /// Every token matched inside some field.
    Substring,
    /// Every token matched the start of a word in some field.
    WordPrefix,
    /// Every token matched the start of one field.
    Prefix,
    /// The whole normalized query equals one field.
    Exact,
}

impl MatchLevel {
    /// Query-match score; `None` means the query did not match at all.
    pub fn score(self, applied: bool) -> i32 {
        if !applied {
            return 0;
        }
        match self {
            Self::Transliteration => 1000,
            Self::Exact => 5000,
            Self::Prefix => 4000,
            Self::WordPrefix => 3000,
            Self::Substring => 2000,
        }
    }
}

/// Per-candidate searchable text, precomputed once when the candidate is registered.
///
/// The two sets are matched differently on purpose. A **visible name** also matches as
/// a substring, so `vscode` finds Visual Studio Code. An **identifier** — a bundle id
/// or a file stem, which the user never sees — only matches exactly or at a word
/// start; otherwise `co` would surface every app whose bundle id contains those
/// letters, which is exactly what was reported.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchFields {
    name: Vec<String>,
    metadata: Vec<String>,
}

impl SearchFields {
    /// Searchable text: the visible title and aliases, then identifier keywords.
    pub fn new(title: &str, aliases: &[String], keywords: &[String]) -> Self {
        let mut name = Vec::with_capacity(1 + aliases.len());
        name.push(title.to_lowercase());
        name.extend(aliases.iter().map(|alias| alias.to_lowercase()));
        name.retain(|field| !field.is_empty());
        let mut fields = Self {
            name,
            metadata: Vec::new(),
        };
        fields
            .metadata
            .extend(keywords.iter().map(|entry| entry.to_lowercase()));
        fields.metadata.retain(|field| !field.is_empty());
        fields
    }

    /// Add identifiers that must never be matched as substrings.
    pub fn with_metadata(mut self, metadata: &[&str]) -> Self {
        self.metadata
            .extend(metadata.iter().map(|entry| entry.to_lowercase()));
        self.metadata.retain(|field| !field.is_empty());
        self
    }

    pub fn names(&self) -> &[String] {
        &self.name
    }

    pub fn metadata(&self) -> &[String] {
        &self.metadata
    }

    /// A normalized title alone, without aliases, metadata or pinyin fallback.
    pub fn name_matches_word_prefix(name: &str, query: &Query) -> bool {
        !query.is_empty()
            && field_match(name, query, false).is_some_and(|level| level >= MatchLevel::WordPrefix)
    }

    /// The best match level across all fields, or `None` when some token is missing.
    pub fn matched(&self, query: &Query) -> Option<MatchLevel> {
        if query.is_empty() {
            return None;
        }
        let names = self
            .name
            .iter()
            .map(|field| field_match(field, query, false));
        let metadata = self
            .metadata
            .iter()
            .map(|field| field_match(field, query, true));
        names.chain(metadata).flatten().max().or_else(|| {
            self.name
                .iter()
                .any(|field| super::pinyin::matches_iter(field, query.unique_or_tail_tokens()))
                .then_some(MatchLevel::Transliteration)
        })
    }
}

fn index_unique_tokens(normalized_query: &str) -> (Vec<(u32, u32)>, Option<usize>) {
    let base = normalized_query.as_ptr() as usize;
    let span = |token: &str| {
        let start = token.as_ptr() as usize - base;
        (start, start + token.len())
    };
    let mut split = normalized_query.split_whitespace();
    let Some(first) = split.next() else {
        return (Vec::new(), None);
    };
    let Some(second) = split.next() else {
        let (start, end) = span(first);
        return match (u32::try_from(start), u32::try_from(end)) {
            (Ok(start), Ok(end)) => (vec![(start, end)], None),
            _ => (Vec::new(), Some(start)),
        };
    };
    let mut unique_tokens = Vec::new();
    let mut seen = HashSet::new();
    let mut overflow_tail_start = None;
    for token in [first, second].into_iter().chain(split) {
        let (start, end) = span(token);
        if unique_tokens.len() >= MAX_DEDUP_TOKENS {
            if !seen.contains(token) {
                overflow_tail_start = Some(start);
                break;
            }
            continue;
        }
        if seen.insert(token) {
            if let (Ok(start), Ok(end)) = (u32::try_from(start), u32::try_from(end)) {
                unique_tokens.push((start, end));
            } else {
                overflow_tail_start = Some(start);
                break;
            }
        }
    }
    (unique_tokens, overflow_tail_start)
}

fn field_match(field: &str, query: &Query, identifier_only: bool) -> Option<MatchLevel> {
    if field == query.normalized_query {
        return Some(MatchLevel::Exact);
    }
    // An identifier is matched as a whole, never segment by segment: `co` must not
    // reach the `com` segment of a bundle id. Pasting the full id still finds it.
    if identifier_only {
        return (field.starts_with(query.normalized_query.as_str())
            && !query.normalized_query.is_empty())
        .then_some(MatchLevel::Prefix);
    }
    if query.all_tokens_match(|token| {
        field
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| !word.is_empty() && word.starts_with(token))
    }) {
        return Some(MatchLevel::WordPrefix);
    }
    if !field.contains(' ')
        && field.starts_with(query.normalized_query.as_str())
        && !query.normalized_query.is_empty()
    {
        return Some(MatchLevel::Prefix);
    }
    // Separator-insensitive prefix of a visible name: `abdown` → ABDownloadManager.
    if compact_prefix(field, query.compact()) {
        return Some(MatchLevel::Substring);
    }
    if query.all_tokens_match(|token| field.contains(token)) {
        return Some(MatchLevel::Substring);
    }
    None
}

/// Keep ASCII shortcuts compatible, and retain Unicode letters for mixed queries.
fn compact_prefix(field: &str, wanted: &str) -> bool {
    if wanted.is_ascii() {
        let mut compact = field.bytes().filter(u8::is_ascii_alphanumeric);
        return !wanted.is_empty() && wanted.bytes().all(|byte| compact.next() == Some(byte));
    }
    let mut compact = field.chars().filter(|c| c.is_alphanumeric());
    wanted.chars().all(|c| compact.next() == Some(c))
}

/// Guards against pathological manifests without allocating per lookup.
pub fn valid_search_field(value: &str) -> bool {
    value.len() <= 200
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinyin_names_match_but_identifiers_stay_literal_and_bounded() {
        let name = fields("微信开发工具", &[], &["com.开发工具"]);
        assert_eq!(
            name.matched(&Query::parse("WEIXIN")),
            Some(MatchLevel::Transliteration)
        );
        assert_eq!(
            name.matched(&Query::parse("wxkfgj")),
            Some(MatchLevel::Transliteration)
        );
        assert!(name.matched(&Query::parse("weixin missing")).is_none());
        assert!(fields("Other", &[], &["微信"])
            .matched(&Query::parse("wx"))
            .is_none());
        assert!(
            fields("weixin", &[], &[]).matched(&Query::parse("weixin"))
                > name.matched(&Query::parse("weixin"))
        );
        assert!(MatchLevel::Transliteration.score(true) > crate::score::NON_QUERY_TERM_CEILING);
        assert!(
            MatchLevel::Substring.score(true) - MatchLevel::Transliteration.score(true)
                > crate::score::NON_QUERY_TERM_CEILING
        );
    }

    #[test]
    fn streaming_compact_prefix_preserves_materialized_unicode_and_separator_behavior() {
        for field in [
            "",
            "google chrome",
            "ab-download_manager",
            "café",
            "工具abc",
            "İstanbul",
            "😀x",
            "^a!b$1",
        ] {
            for wanted in [
                "", "g", "googlec", "abdown", "ab1", "caf", "café", "工具", "abc", "istan", "x",
                "a", "z",
            ] {
                let compact: String = field
                    .chars()
                    .filter(|c| {
                        if wanted.is_ascii() {
                            c.is_ascii_alphanumeric()
                        } else {
                            c.is_alphanumeric()
                        }
                    })
                    .collect();
                assert_eq!(
                    compact_prefix(field, wanted),
                    !wanted.is_empty() && compact.starts_with(wanted),
                    "{field:?}, {wanted:?}"
                );
            }
        }
    }

    fn fields(title: &str, aliases: &[&str], keywords: &[&str]) -> SearchFields {
        let aliases = aliases.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let keywords = keywords.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        SearchFields::new(title, &aliases, &keywords)
    }

    #[test]
    fn parsing_trims_lowercases_and_splits_on_whitespace() {
        let query = Query::parse("  Git   STA  ");
        assert_eq!(query.raw_input, "  Git   STA  ");
        assert_eq!(query.normalized_query, "git   sta");
        assert_eq!(query.tokens().collect::<Vec<_>>(), ["git", "sta"]);
        assert!(!query.is_empty());
        for blank in ["", "   ", "\t\n"] {
            assert!(Query::parse(blank).is_empty());
        }
    }

    #[test]
    fn match_levels_rank_exact_over_prefix_over_word_over_substring() {
        let chrome = fields("Google Chrome", &["chrome", "browser"], &["web"]);
        assert_eq!(
            chrome.matched(&Query::parse("google chrome")),
            Some(MatchLevel::Exact)
        );
        assert_eq!(
            chrome.matched(&Query::parse("chrome")),
            Some(MatchLevel::Exact)
        );
        assert_eq!(
            chrome.matched(&Query::parse("google c")),
            Some(MatchLevel::WordPrefix)
        );
        assert_eq!(
            chrome.matched(&Query::parse("web")),
            Some(MatchLevel::Exact)
        );
        assert_eq!(
            chrome.matched(&Query::parse("hrome")),
            Some(MatchLevel::Substring)
        );
        assert_eq!(chrome.matched(&Query::parse("firefox")), None);
        assert_eq!(chrome.matched(&Query::parse("   ")), None);
    }

    /// Reported defect: typing `co` listed apps whose *bundle id* contains "co"
    /// while their visible name does not. Identifiers must not match substrings.
    #[test]
    fn hidden_identifiers_do_not_match_on_substrings() {
        // Identifiers arrive already reduced to their name-shaped part, so neither a
        // leading `com.` nor a trailing `.com` can match a two-letter query.
        let hiddify = fields("Hiddify", &[], &[]).with_metadata(&["hiddify"]);
        let loop_app = fields("Loop", &[], &[]).with_metadata(&["mrkai77.loop"]);
        let abdown =
            fields("ABDownloadManager", &[], &[]).with_metadata(&["abdownloadmanager.desktop"]);

        for application in [&hiddify, &loop_app, &abdown] {
            assert_eq!(
                application.matched(&Query::parse("co")),
                None,
                "a bundle id must not produce a substring hit"
            );
        }
        // A visible name still matches, including through separators and word starts.
        let chrome = fields("Google Chrome", &["chrome"], &[]);
        assert_eq!(
            chrome.matched(&Query::parse("co")),
            None,
            "'co' is not a word start"
        );
        assert_eq!(
            chrome.matched(&Query::parse("chr")),
            Some(MatchLevel::WordPrefix)
        );
        let visual = fields("Visual Studio Code", &["vscode"], &[]);
        assert_eq!(
            visual.matched(&Query::parse("co")),
            Some(MatchLevel::WordPrefix)
        );
        assert_eq!(
            visual.matched(&Query::parse("vscode")),
            Some(MatchLevel::Exact)
        );
        // The whole query covers the front of the separator-free name, so it is a
        // prefix of that name rather than a mere substring.
        assert_eq!(
            abdown.matched(&Query::parse("abdown")),
            Some(MatchLevel::Prefix),
            "a name typed without separators still matches"
        );
    }

    #[test]
    fn partial_word_prefix_matches_only_whole_words() {
        let git_status = fields("Git Status", &[], &["repository"]);
        assert_eq!(
            git_status.matched(&Query::parse("git sta")),
            Some(MatchLevel::WordPrefix)
        );
        // A token starting mid-word only matches as a substring, not a word prefix.
        assert_eq!(
            git_status.matched(&Query::parse("git tatus")),
            Some(MatchLevel::Substring)
        );
    }

    /// A non-matching token must not be silently dropped by the compact form.
    #[test]
    fn dropping_separators_keeps_every_character_that_carries_meaning() {
        assert!(compact_prefix("瑞幸-咖啡", "瑞幸咖"));
        assert!(compact_prefix("a中b", "ab"));
        let chrome = fields("Google Chrome", &["google"], &[]);
        assert_eq!(
            chrome.matched(&Query::parse("google 不存在")),
            None,
            "the unmatched Chinese token must not be discarded"
        );
        // The same query without the extra token still matches.
        assert!(chrome.matched(&Query::parse("google")).is_some());
        // Separators are still ignored, so a name can be typed without them.
        assert_eq!(
            Query::parse("visual studio code").compact(),
            "visualstudiocode"
        );
        assert_eq!(Query::parse("google 不存在").compact(), "google不存在");
    }

    #[test]
    fn every_token_must_match_somewhere() {
        let search = fields("Web Search", &[], &[]);
        // "web" is the first word of the title, so it is a word prefix, not an exact field.
        assert_eq!(
            search.matched(&Query::parse("web")),
            Some(MatchLevel::WordPrefix)
        );
        assert_eq!(search.matched(&Query::parse("web missing")), None);
        // A configurable exact match only happens against a whole field.
        assert_eq!(
            search.matched(&Query::parse("web search")),
            Some(MatchLevel::Exact)
        );
    }

    #[test]
    fn query_match_score_tiers_exceed_every_other_ranking_term() {
        assert_eq!(MatchLevel::Exact.score(true), 5000);
        assert_eq!(MatchLevel::Substring.score(true), 2000);
        assert_eq!(MatchLevel::Exact.score(false), 0);
        assert!(MatchLevel::Substring.score(true) > crate::score::NON_QUERY_TERM_CEILING);
    }

    #[test]
    fn search_fields_skip_empty_entries_and_are_capped_by_length_check() {
        let fields = fields("Copy Path", &["", "Copy"], &[]);
        assert_eq!(fields.names(), ["copy path", "copy"]);
        assert!(valid_search_field("a".repeat(200).as_str()));
        assert!(!valid_search_field("a".repeat(201).as_str()));
    }

    #[test]
    fn deduplicated_tokens_preserve_exact_matching_for_repeated_logs_paths_chinese_and_overflow() {
        // Repeated tokens preserve exact tier and miss behavior.
        let copy = fields("Copy Path", &[], &[]);
        let repeated_match = Query::parse(&"copy ".repeat(500));
        assert_eq!(repeated_match.dedup_tokens().collect::<Vec<_>>(), ["copy"]);
        assert_eq!(copy.matched(&repeated_match), Some(MatchLevel::WordPrefix));
        assert_eq!(
            copy.matched(&Query::parse(&format!("{} missing", "copy ".repeat(500)))),
            None
        );

        // Realistic log paste with stack lines and timestamps.
        let log_input =
            "[2026-12-22T03:00:00Z] WARN retry connection timeout error=ETIMEDOUT\n".repeat(50);
        let log_query = Query::parse(&log_input);
        assert!(log_query.dedup_tokens().count() < 10);
        assert!(fields("Connection Timeout Error", &[], &[])
            .matched(&log_query)
            .is_none());
        assert_eq!(
            fields("Timeout", &[], &[]).matched(&Query::parse(&"timeout\n".repeat(40))),
            Some(MatchLevel::WordPrefix)
        );

        // Long file paths and compact forms remain intact.
        let path_query = Query::parse(
            "/Users/example/Documents/Projects/Anywhere/crates/anywhere-search/src/query.rs",
        );
        assert!(
            fields(
                "/users/example/documents/projects/anywhere/crates/anywhere-search/src/query.rs",
                &[],
                &[]
            )
            .matched(&path_query)
                == Some(MatchLevel::Exact)
        );

        // Pasted Chinese text matches pinyin / substring identically with duplicates collapsed.
        let zh = fields("微信开发工具", &[], &[]);
        assert_eq!(
            zh.matched(&Query::parse(&"weixin ".repeat(300))),
            Some(MatchLevel::Transliteration)
        );
        assert_eq!(
            zh.matched(&Query::parse(&"微信 开发 微信 ".repeat(50))),
            Some(MatchLevel::Substring)
        );

        // Overflow beyond MAX_DEDUP_TOKENS preserves exact evaluation on tail tokens.
        let unique_prefix: String = (0..MAX_DEDUP_TOKENS)
            .map(|i| format!("t{i:04}"))
            .collect::<Vec<_>>()
            .join(" ");
        let tail_hit = Query::parse(&format!("{unique_prefix} t0001 missingtail"));
        assert!(tail_hit.overflow_tail_start().is_some());
        let all_t_field = fields(&format!("{unique_prefix} missingtail"), &[], &[]);
        assert_eq!(all_t_field.matched(&tail_hit), Some(MatchLevel::WordPrefix));
        assert_eq!(
            fields(&unique_prefix, &[], &[]).matched(&tail_hit),
            None,
            "unmatched tail token after MAX_DEDUP_TOKENS cap must still reject candidate"
        );
    }
}
