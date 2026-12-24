//! WAL-safe, bounded, cancellable read-only SQLite query against Chrome/Edge `History`.
//! Never persists a mirror or writes Chromium history URLs into app Usage or logs.
use crate::{
    core::search::query::{Query, SearchFields},
    features::browser::model::{
        BrowserHistoryHit, BrowserHistoryQueryResult, BrowserHistoryReader,
    },
};
use anyhow::{bail, ensure, Context, Result};
use anywhere_platform::{browser::validate_browser_url, BrowserProfile};
use rusqlite::{
    hooks::{AuthAction, AuthContext, Authorization},
    Connection, OpenFlags,
};
use std::{
    collections::HashSet,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

/// Offset between Chromium's WebKit epoch (`1601-01-01T00:00:00Z`) and Unix epoch (`1970-01-01`).
const WEBKIT_EPOCH_OFFSET_MS: i64 = 11_644_473_600_000;
const RECENT_MATCH_SCAN_LIMIT: usize = 2_000;
const RECENT_ROW_READ_BUDGET: usize = 4_000;
const OLDER_MATCH_SCAN_LIMIT: usize = 20_000;
const MAX_QUERY_LIMIT: usize = 256;
const MAX_URL_BYTES: usize = 16 * 1024;

#[derive(Debug, Default, Clone, Copy)]
pub struct SqliteBrowserHistoryReader;

impl BrowserHistoryReader for SqliteBrowserHistoryReader {
    fn query_history(
        &self,
        profiles: &[BrowserProfile],
        query: &str,
        limit: usize,
        cancelled: Arc<AtomicBool>,
    ) -> Result<BrowserHistoryQueryResult> {
        query_browser_history(profiles, query, limit, cancelled)
    }
}

pub fn webkit_us_to_unix_ms(webkit_us: i64) -> i64 {
    if webkit_us <= 0 {
        return 0;
    }
    (webkit_us / 1_000)
        .saturating_sub(WEBKIT_EPOCH_OFFSET_MS)
        .max(0)
}

#[cfg(test)]
pub fn unix_ms_to_webkit_us(unix_ms: i64) -> i64 {
    unix_ms
        .max(0)
        .saturating_add(WEBKIT_EPOCH_OFFSET_MS)
        .saturating_mul(1_000)
}

pub fn query_browser_history(
    profiles: &[BrowserProfile],
    query: &str,
    limit: usize,
    cancelled: Arc<AtomicBool>,
) -> Result<BrowserHistoryQueryResult> {
    let limit = limit.clamp(1, MAX_QUERY_LIMIT);
    let parsed_query = Query::parse(query);
    let mut hits = Vec::new();
    let mut truncated = false;
    let mut warnings = Vec::new();
    let mut read_any_profile = false;

    for profile in profiles {
        if cancelled.load(Ordering::Relaxed) {
            bail!("browser history query cancelled");
        }
        let Some(history_path) = &profile.history_path else {
            continue;
        };
        match query_single_profile(profile, history_path, &parsed_query, limit, &cancelled) {
            Ok((mut profile_hits, profile_truncated, coverage_warning)) => {
                read_any_profile = true;
                hits.append(&mut profile_hits);
                truncated |= profile_truncated;
                if let Some(warning) = coverage_warning {
                    warnings.push(format!(
                        "{} history ({}): {warning}",
                        profile.browser.display_name(),
                        profile.display_name
                    ));
                }
            }
            Err(error) => {
                if cancelled.load(Ordering::Relaxed) {
                    return Err(error);
                }
                warnings.push(format!(
                    "{} history ({}): {error}",
                    profile.browser.display_name(),
                    profile.display_name
                ));
            }
        }
    }

    if !read_any_profile && !warnings.is_empty() {
        bail!("{}", warnings.join("\n"));
    }

    hits.sort_by(|left, right| {
        right
            .last_visit_unix_ms
            .cmp(&left.last_visit_unix_ms)
            .then_with(|| right.visit_count.cmp(&left.visit_count))
            .then_with(|| left.url.cmp(&right.url))
            .then_with(|| left.profile_id.cmp(&right.profile_id))
    });
    if hits.len() > limit {
        hits.truncate(limit);
        truncated = true;
    }

    Ok(BrowserHistoryQueryResult {
        hits,
        truncated,
        warnings,
    })
}

fn configure_readonly_connection(
    connection: &mut Connection,
    cancelled: &Arc<AtomicBool>,
) -> Result<()> {
    connection.busy_timeout(std::time::Duration::from_millis(80))?;
    connection.set_limit(
        rusqlite::limits::Limit::SQLITE_LIMIT_LENGTH,
        (MAX_URL_BYTES * 2) as i32,
    )?;
    connection.set_limit(rusqlite::limits::Limit::SQLITE_LIMIT_SQL_LENGTH, 16 * 1024)?;
    connection.pragma_update(None, "query_only", true)?;
    connection.pragma_update(None, "cache_size", -2048)?;
    connection.pragma_update(None, "mmap_size", 0)?;
    // Hold one SQLite read view across the recent and long-tail queries.
    connection.execute_batch("BEGIN DEFERRED")?;
    connection.authorizer(Some(|context: AuthContext<'_>| match context.action {
        AuthAction::Select => Authorization::Allow,
        AuthAction::Read {
            table_name: "urls" | "visits",
            ..
        } => Authorization::Allow,
        AuthAction::Function { function_name }
            if matches!(
                function_name.to_ascii_lowercase().as_str(),
                "coalesce" | "lower" | "like"
            ) =>
        {
            Authorization::Allow
        }
        _ => Authorization::Deny,
    }))?;
    let flag = cancelled.clone();
    connection.progress_handler(1000, Some(move || flag.load(Ordering::Relaxed)))?;
    Ok(())
}

fn validate_regular_db_file(path: &Path) -> Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    ensure!(
        !meta.file_type().is_symlink() && meta.is_file(),
        "browser history database must be a regular non-symlink file"
    );
    Ok(())
}

fn open_history_connection(path: &Path, cancelled: &Arc<AtomicBool>) -> Result<Connection> {
    validate_regular_db_file(path)?;
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut sidecar = path.as_os_str().to_os_string();
        sidecar.push(suffix);
        match std::fs::symlink_metadata(Path::new(&sidecar)) {
            Ok(_) => validate_regular_db_file(Path::new(&sidecar))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }

    let mut connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .context("open read-only browser history")?;
    configure_readonly_connection(&mut connection, cancelled)?;
    Ok(connection)
}

fn query_single_profile(
    profile: &BrowserProfile,
    history_path: &Path,
    query: &Query,
    limit: usize,
    cancelled: &Arc<AtomicBool>,
) -> Result<(Vec<BrowserHistoryHit>, bool, Option<String>)> {
    ensure!(
        !cancelled.load(Ordering::Relaxed),
        "browser history cancelled"
    );
    let db = open_history_connection(history_path, cancelled)?;

    if query.is_empty() {
        return read_recent_rows(&db, profile, limit, cancelled);
    }

    let mut matched = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut scan_stmt = db.prepare(
        "SELECT id, url, COALESCE(title, ''), visit_count, last_visit_time
         FROM urls
         ORDER BY last_visit_time DESC, id DESC
         LIMIT ?1",
    )?;
    let fetch_limit = (RECENT_MATCH_SCAN_LIMIT + 1) as i64;
    let mut rows = scan_stmt.query([fetch_limit])?;
    let mut scanned = 0usize;
    let mut has_more_older = false;
    let mut truncated = false;

    while let Some(row) = rows.next()? {
        ensure!(
            !cancelled.load(Ordering::Relaxed),
            "browser history cancelled"
        );
        if scanned >= RECENT_MATCH_SCAN_LIMIT {
            has_more_older = true;
            break;
        }
        scanned += 1;
        let id: i64 = row.get(0)?;
        let raw_url: String = row.get(1)?;
        let Some(url) = validate_browser_url(&raw_url) else {
            continue;
        };
        let raw_title: String = row.get(2)?;
        let title = if raw_title.trim().is_empty() {
            url.clone()
        } else {
            raw_title
        };
        let fields = SearchFields::new(&title, &[url.clone(), profile.display_name.clone()], &[]);
        if fields.matched(query).is_none() {
            continue;
        }
        if matched.len() >= limit {
            truncated = true;
            break;
        }
        seen_ids.insert(id);
        matched.push(BrowserHistoryHit {
            browser: profile.browser,
            profile_id: profile.id.clone(),
            profile_name: profile.display_name.clone(),
            title,
            url,
            visit_count: row.get(3)?,
            last_visit_unix_ms: webkit_us_to_unix_ms(row.get(4)?),
        });
    }

    drop(rows);
    drop(scan_stmt);

    let mut coverage_warning = None;
    // Search older history via SQL LIKE when recent scan did not prove truncation.
    if has_more_older && !truncated && !query.is_empty() {
        let terms: Vec<&str> = query.tokens().collect();
        let remaining = limit.saturating_sub(matched.len());
        let (older_hits, older_budget_exhausted) =
            query_sql_older_rows(&db, profile, &terms, remaining + 1, &seen_ids, cancelled)?;
        if older_hits.len() > remaining {
            truncated = true;
            matched.extend(older_hits.into_iter().take(remaining));
        } else {
            matched.extend(older_hits);
            if older_budget_exhausted {
                coverage_warning = Some(format!(
                    "older history scan budget ({OLDER_MATCH_SCAN_LIMIT} entries) reached; coverage may be incomplete"
                ));
            }
        }
    }

    Ok((matched, truncated, coverage_warning))
}

fn read_recent_rows(
    connection: &Connection,
    profile: &BrowserProfile,
    limit: usize,
    cancelled: &Arc<AtomicBool>,
) -> Result<(Vec<BrowserHistoryHit>, bool, Option<String>)> {
    read_recent_rows_with_budget(
        connection,
        profile,
        limit,
        RECENT_ROW_READ_BUDGET,
        cancelled,
    )
}

fn read_recent_rows_with_budget(
    connection: &Connection,
    profile: &BrowserProfile,
    limit: usize,
    read_budget: usize,
    cancelled: &Arc<AtomicBool>,
) -> Result<(Vec<BrowserHistoryHit>, bool, Option<String>)> {
    let mut statement = connection.prepare(
        "SELECT url, COALESCE(title, ''), visit_count, last_visit_time
         FROM urls
         ORDER BY last_visit_time DESC, id DESC
         LIMIT ?1",
    )?;
    let mut rows = statement.query([(read_budget + 1) as i64])?;
    let mut hits = Vec::new();
    let mut scanned = 0usize;
    let mut truncated = false;
    let mut budget_exhausted = false;
    while let Some(row) = rows.next()? {
        ensure!(
            !cancelled.load(Ordering::Relaxed),
            "browser history cancelled"
        );
        if scanned >= read_budget {
            budget_exhausted = true;
            break;
        }
        scanned += 1;
        let raw_url: String = row.get(0)?;
        let Some(url) = validate_browser_url(&raw_url) else {
            continue;
        };
        if hits.len() >= limit {
            truncated = true;
            break;
        }
        let raw_title: String = row.get(1)?;
        let title = if raw_title.trim().is_empty() {
            url.clone()
        } else {
            raw_title
        };
        hits.push(BrowserHistoryHit {
            browser: profile.browser,
            profile_id: profile.id.clone(),
            profile_name: profile.display_name.clone(),
            title,
            url,
            visit_count: row.get(2)?,
            last_visit_unix_ms: webkit_us_to_unix_ms(row.get(3)?),
        });
    }
    let warning = (budget_exhausted && !truncated).then(|| {
        format!("recent history read budget ({read_budget} entries) reached; coverage may be incomplete")
    });
    Ok((hits, truncated, warning))
}

fn query_sql_older_rows(
    connection: &Connection,
    profile: &BrowserProfile,
    terms: &[&str],
    limit: usize,
    seen_ids: &HashSet<i64>,
    cancelled: &Arc<AtomicBool>,
) -> Result<(Vec<BrowserHistoryHit>, bool)> {
    let Some(first_term) = terms.first() else {
        return Ok((Vec::new(), false));
    };
    let mut statement = connection.prepare(
        "SELECT id, url, COALESCE(title, ''), visit_count, last_visit_time
         FROM urls
         WHERE (lower(url) LIKE ?1 ESCAPE '\\' OR lower(COALESCE(title, '')) LIKE ?1 ESCAPE '\\')
         ORDER BY last_visit_time DESC, id DESC
         LIMIT ?2",
    )?;
    let first_pattern = format!("%{}%", escape_like(first_term));
    let mut rows = statement.query(rusqlite::params![
        first_pattern,
        (OLDER_MATCH_SCAN_LIMIT + 1) as i64
    ])?;
    let mut output = Vec::new();
    let mut scanned = 0usize;
    let mut budget_exhausted = false;
    while let Some(row) = rows.next()? {
        ensure!(
            !cancelled.load(Ordering::Relaxed),
            "browser history cancelled"
        );
        if scanned >= OLDER_MATCH_SCAN_LIMIT {
            budget_exhausted = true;
            break;
        }
        scanned += 1;
        let id: i64 = row.get(0)?;
        if seen_ids.contains(&id) {
            continue;
        }
        let raw_url: String = row.get(1)?;
        let Some(url) = validate_browser_url(&raw_url) else {
            continue;
        };
        let raw_title: String = row.get(2)?;
        let title = if raw_title.trim().is_empty() {
            url.clone()
        } else {
            raw_title
        };
        let haystack_url = url.to_lowercase();
        let haystack_title = title.to_lowercase();
        if !terms
            .iter()
            .all(|needle| haystack_url.contains(needle) || haystack_title.contains(needle))
        {
            continue;
        }
        output.push(BrowserHistoryHit {
            browser: profile.browser,
            profile_id: profile.id.clone(),
            profile_name: profile.display_name.clone(),
            title,
            url,
            visit_count: row.get(3)?,
            last_visit_unix_ms: webkit_us_to_unix_ms(row.get(4)?),
        });
        if output.len() >= limit {
            break;
        }
    }
    Ok((output, budget_exhausted))
}

fn escape_like(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            other => escaped.push(other),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;
    use anywhere_platform::BrowserKind;

    fn create_history_db(path: &Path, entries: &[(&str, &str, i64, i64)], wal_mode: bool) {
        let conn = Connection::open(path).unwrap();
        if wal_mode {
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        }
        conn.execute_batch(
            "CREATE TABLE urls(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                url LONGVARCHAR,
                title LONGVARCHAR,
                visit_count INTEGER DEFAULT 0 NOT NULL,
                typed_count INTEGER DEFAULT 0 NOT NULL,
                last_visit_time INTEGER DEFAULT 0 NOT NULL,
                hidden INTEGER DEFAULT 0 NOT NULL
            );
            CREATE TABLE visits(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                url INTEGER NOT NULL,
                visit_time INTEGER NOT NULL
            );",
        )
        .unwrap();
        for (url, title, visits, visit_time) in entries {
            conn.execute(
                "INSERT INTO urls(url, title, visit_count, last_visit_time) VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![url, title, visits, visit_time],
            )
            .unwrap();
            let row_id = conn.last_insert_rowid();
            conn.execute(
                "INSERT INTO visits(url, visit_time) VALUES (?1, ?2)",
                rusqlite::params![row_id, visit_time],
            )
            .unwrap();
        }
    }

    #[test]
    fn converts_webkit_microseconds_and_queries_wal_history_with_pinyin_and_cancellation() {
        let unix_ms = 1_750_000_000_000_i64;
        assert_eq!(webkit_us_to_unix_ms(unix_ms_to_webkit_us(unix_ms)), unix_ms);
        assert_eq!(webkit_us_to_unix_ms(0), 0);

        let dir = tempfile::tempdir().unwrap();
        let p1_dir = dir.path().join("Default");
        let p2_dir = dir.path().join("Profile 1");
        std::fs::create_dir_all(&p1_dir).unwrap();
        std::fs::create_dir_all(&p2_dir).unwrap();
        let h1 = p1_dir.join("History");
        let h2 = p2_dir.join("History");

        // Keep WAL connection open during query to simulate live browser activity.
        let writer = Connection::open(&h1).unwrap();
        writer.pragma_update(None, "journal_mode", "WAL").unwrap();
        writer
            .execute_batch(
                "CREATE TABLE urls(id INTEGER PRIMARY KEY AUTOINCREMENT, url LONGVARCHAR, title LONGVARCHAR, visit_count INTEGER NOT NULL, last_visit_time INTEGER NOT NULL);
                 CREATE TABLE visits(id INTEGER PRIMARY KEY AUTOINCREMENT, url INTEGER NOT NULL, visit_time INTEGER NOT NULL);",
            )
            .unwrap();
        writer
            .execute(
                "INSERT INTO urls(url, title, visit_count, last_visit_time) VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![
                    "https://www.zhihu.com/question/1",
                    "知乎技术讨论",
                    12_i64,
                    unix_ms_to_webkit_us(unix_ms + 5000)
                ],
            )
            .unwrap();
        writer
            .execute(
                "INSERT INTO urls(url, title, visit_count, last_visit_time) VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![
                    "javascript:alert(1)",
                    "XSS",
                    1_i64,
                    unix_ms_to_webkit_us(unix_ms + 6000)
                ],
            )
            .unwrap();

        create_history_db(
            &h2,
            &[(
                "https://www.zhihu.com/question/1",
                "工作账号知乎",
                2,
                unix_ms_to_webkit_us(unix_ms + 1000),
            )],
            false,
        );

        let profiles = vec![
            BrowserProfile {
                browser: BrowserKind::Chrome,
                id: "Default".into(),
                display_name: "Personal".into(),
                directory: p1_dir,
                bookmarks_path: None,
                history_path: Some(h1.clone()),
            },
            BrowserProfile {
                browser: BrowserKind::Chrome,
                id: "Profile 1".into(),
                display_name: "Work".into(),
                directory: p2_dir,
                bookmarks_path: None,
                history_path: Some(h2.clone()),
            },
        ];

        // Pinyin query matches CJK titles and preserves cross-profile separation while excluding XSS.
        let result =
            query_browser_history(&profiles, "zhihu", 50, Arc::new(AtomicBool::new(false)))
                .unwrap();
        assert_eq!(result.hits.len(), 2);
        assert_eq!(result.hits[0].profile_name, "Personal");
        assert_eq!(result.hits[1].profile_name, "Work");
        assert!(result.warnings.is_empty());

        // Pre-cancelled token aborts cleanly.
        assert!(
            query_browser_history(&profiles, "zhihu", 50, Arc::new(AtomicBool::new(true))).is_err()
        );
        drop(writer);
    }

    #[test]
    fn locked_history_reports_unavailable_and_can_be_retried() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("History");
        create_history_db(&path, &[("https://example.org/", "Example", 1, 0)], false);
        let writer = Connection::open(&path).unwrap();
        writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let profile = BrowserProfile {
            browser: BrowserKind::Chrome,
            id: "Default".into(),
            display_name: "Default".into(),
            directory: dir.path().to_owned(),
            bookmarks_path: None,
            history_path: Some(path),
        };
        let query = || {
            query_browser_history(
                std::slice::from_ref(&profile),
                "",
                1,
                Arc::new(AtomicBool::new(false)),
            )
        };
        assert!(query().is_err());
        writer.execute_batch("ROLLBACK").unwrap();
        assert_eq!(query().unwrap().hits.len(), 1);
    }

    #[test]
    fn finds_older_rows_past_recent_pinyin_window() {
        let dir = tempfile::tempdir().unwrap();
        let profile_dir = dir.path().join("Default");
        std::fs::create_dir_all(&profile_dir).unwrap();
        let db_path = profile_dir.join("History");
        let mut entries = Vec::new();
        entries.push((
            "https://ancient.example.org/rust-nomicon".to_owned(),
            "Rustonomicon Archive".to_owned(),
            3_i64,
            unix_ms_to_webkit_us(1_700_000_000_000),
        ));
        for index in 0..(RECENT_MATCH_SCAN_LIMIT + 50) {
            entries.push((
                format!("https://noise.example.com/{index}"),
                format!("Noise Page {index}"),
                1,
                unix_ms_to_webkit_us(1_710_000_000_000 + index as i64 * 1000),
            ));
        }
        let borrowed: Vec<_> = entries
            .iter()
            .map(|(u, t, v, ts)| (u.as_str(), t.as_str(), *v, *ts))
            .collect();
        create_history_db(&db_path, &borrowed, false);

        let profiles = vec![BrowserProfile {
            browser: BrowserKind::Edge,
            id: "Default".into(),
            display_name: "Default".into(),
            directory: profile_dir,
            bookmarks_path: None,
            history_path: Some(db_path),
        }];

        let result = query_browser_history(
            &profiles,
            "example nomicon",
            20,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        assert_eq!(result.hits.len(), 1);
        assert_eq!(
            result.hits[0].url,
            "https://ancient.example.org/rust-nomicon"
        );
    }

    #[test]
    fn empty_and_keyword_queries_count_valid_matches_and_report_budget_exhaustion() {
        let dir = tempfile::tempdir().unwrap();
        let profile_dir = dir.path().join("Default");
        std::fs::create_dir_all(&profile_dir).unwrap();
        let db_path = profile_dir.join("History");

        // 1. Empty query with limit=150: 2 internal URLs before 150 valid URLs returns all 150 without truncation.
        let mut entries = Vec::new();
        entries.push((
            "chrome://settings".to_owned(),
            "Settings".to_owned(),
            1_i64,
            unix_ms_to_webkit_us(1_720_000_200_000),
        ));
        entries.push((
            "about:blank".to_owned(),
            "Blank".to_owned(),
            1_i64,
            unix_ms_to_webkit_us(1_720_000_199_000),
        ));
        for i in 0..150 {
            entries.push((
                format!("https://valid.example.org/{i}"),
                format!("Valid {i}"),
                1,
                unix_ms_to_webkit_us(1_720_000_000_000 + (150 - i) as i64 * 1000),
            ));
        }
        let borrowed: Vec<_> = entries
            .iter()
            .map(|(u, t, v, ts)| (u.as_str(), t.as_str(), *v, *ts))
            .collect();
        create_history_db(&db_path, &borrowed, false);

        let profile = BrowserProfile {
            browser: BrowserKind::Chrome,
            id: "Default".into(),
            display_name: "Default".into(),
            directory: profile_dir.clone(),
            bookmarks_path: None,
            history_path: Some(db_path.clone()),
        };

        let empty_res = query_browser_history(
            std::slice::from_ref(&profile),
            "",
            150,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        assert_eq!(empty_res.hits.len(), 150);
        assert!(!empty_res.truncated);
        assert!(empty_res.warnings.is_empty());

        // 2. Keyword query matching exactly 150 rows followed by 1 non-matching row does not falsely report truncated.
        let db_kw = profile_dir.join("HistoryKeyword");
        let mut kw_entries = Vec::new();
        for i in 0..150 {
            kw_entries.push((
                format!("https://target.example.org/{i}"),
                format!("Target {i}"),
                1_i64,
                unix_ms_to_webkit_us(1_720_000_000_000 + (150 - i) as i64 * 1000),
            ));
        }
        kw_entries.push((
            "https://unrelated.example.net/other".to_owned(),
            "Unrelated".to_owned(),
            1,
            unix_ms_to_webkit_us(1_710_000_000_000),
        ));
        let borrowed_kw: Vec<_> = kw_entries
            .iter()
            .map(|(u, t, v, ts)| (u.as_str(), t.as_str(), *v, *ts))
            .collect();
        create_history_db(&db_kw, &borrowed_kw, false);
        let profile_kw = BrowserProfile {
            history_path: Some(db_kw),
            ..profile
        };
        let kw_res = query_browser_history(
            std::slice::from_ref(&profile_kw),
            "target",
            150,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        assert_eq!(kw_res.hits.len(), 150);
        assert!(!kw_res.truncated);

        // 3. Exhausting read budget emits an incomplete-coverage warning.
        let conn = open_history_connection(&db_path, &Arc::new(AtomicBool::new(false))).unwrap();
        let (hits, truncated, warning) = read_recent_rows_with_budget(
            &conn,
            &profile_kw,
            150,
            10,
            &Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        assert_eq!(hits.len(), 8);
        assert!(!truncated);
        assert!(warning.is_some());
    }
}
