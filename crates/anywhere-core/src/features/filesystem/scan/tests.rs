#![cfg(test)]

use super::record::MAX_RECORD;
use super::*;
use anywhere_platform::{FileIndexResults, FileSearchHit, FileSearchHost};
use std::{
    fs::OpenOptions,
    io::{BufWriter, Write},
    time::Duration,
};

#[test]
fn pinyin_finds_unindexed_hidden_names_without_widening_the_type_filter() {
    let fixture = tempfile::tempdir().unwrap();
    let hidden = fixture.path().join(".隐藏目录");
    std::fs::create_dir(&hidden).unwrap();
    let file = hidden.join("开发文档.md");
    std::fs::write(&file, "example").unwrap();
    std::fs::create_dir(hidden.join("开发文档")).unwrap();
    for input in ["kaifawendang", "kfwd", "kai 文档"] {
        let store =
            ScanStore::new(input, FileSearchFilter::Files, options(fixture.path())).unwrap();
        let page = finish(&store);
        assert_eq!(page.hits.len(), 1, "{input}");
        assert_eq!(page.hits[0].path, file.canonicalize().unwrap());
    }
    let query = NameQuery::new("kfwd", FileSearchFilter::Pdf);
    assert!(query.rank(&file, false).is_none());
}

use std::collections::BTreeSet;

fn options(root: &Path) -> FileSearchOptions {
    FileSearchOptions {
        roots: vec![root.canonicalize().unwrap()],
        include_hidden: true,
        ..Default::default()
    }
}
fn finish(store: &ScanStore) -> ScanPage {
    let mut final_page = None;
    store
        .run(&|| false, |page| {
            final_page = Some(page);
            Ok(())
        })
        .unwrap();
    final_page.unwrap()
}
fn all_pages(store: &ScanStore, first: ScanPage) -> BTreeSet<PathBuf> {
    let mut page = first;
    let mut all = BTreeSet::new();
    loop {
        assert!(page.hits.len() <= PAGE_SIZE);
        for hit in page.hits {
            assert!(all.insert(hit.path), "duplicate page result");
        }
        match page.progress.next_cursor {
            Some(_) => {
                page = store
                    .more(&all.iter().cloned().collect(), &|| false)
                    .unwrap()
            }
            None => break,
        }
    }
    all
}

#[test]
fn provisional_index_keeps_only_verified_hits_and_traversal_finds_unindexed_matches() {
    struct FixtureIndex(Vec<FileSearchHit>);
    impl FileSearchHost for FixtureIndex {
        fn search_provisional(
            &self,
            query: &str,
            roots: &[PathBuf],
            _: &FileSearchOptions,
            _: &(dyn Fn() -> bool + Sync),
        ) -> Result<FileIndexResults> {
            assert_eq!(query, "report");
            assert_eq!(roots.len(), 1);
            Ok(FileIndexResults {
                hits: self.0.clone(),
                truncated: true,
            })
        }
    }

    let fixture = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let create_file = |directory: &Path, name: &str| {
        let path = directory.join(name);
        std::fs::write(&path, "").unwrap();
        FileSearchHit {
            path,
            is_directory: false,
        }
    };
    let expected: Vec<_> = (0..(PAGE_SIZE + 7))
        .map(|index| create_file(&root, &format!("report-{index:03}.pdf")))
        .collect();
    let mut hits = expected[..10].to_vec();
    hits.push(expected[0].clone());
    hits.push(FileSearchHit {
        path: root.join("report-deleted.pdf"),
        is_directory: false,
    });
    hits.push(create_file(
        &outside.path().canonicalize().unwrap(),
        "report-outside.pdf",
    ));
    hits.push(create_file(&root, "report-other-type.txt"));
    let ignored = root.join("ignored");
    std::fs::create_dir(&ignored).unwrap();
    hits.push(create_file(&ignored, "report-excluded.pdf"));
    let unindexed = create_file(&root, "report-unindexed.pdf");
    let store = ScanStore::new(
        "report",
        FileSearchFilter::Pdf,
        FileSearchOptions {
            restrict_to_roots: true,
            excluded_directory_names: vec!["ignored".into()],
            ..options(&root)
        },
    )
    .unwrap();
    let provisional = store
        .provisional_hits(&FixtureIndex(hits), "report", &store.scope.options, &|| {
            false
        })
        .unwrap();
    let indexed: std::collections::HashSet<_> =
        provisional.into_iter().map(|hit| hit.path).collect();
    assert_eq!(
        indexed,
        expected[..10].iter().map(|hit| hit.path.clone()).collect()
    );
    assert!(!store.progress().finished);

    let first = finish(&store);
    assert!(first.progress.finished);
    assert_eq!(first.progress.confirmed_matches, expected.len() as u64 + 1);
    let all = all_pages(&store, first);
    let expected: std::collections::BTreeSet<_> = expected
        .into_iter()
        .map(|hit| hit.path)
        .chain([unindexed.path])
        .collect();
    assert_eq!(all, expected);
}

#[test]
fn failed_continuous_read_can_retry_without_omitting_unread_records() {
    let fixture = tempfile::tempdir().unwrap();
    for i in 0..193 {
        std::fs::write(fixture.path().join(format!("report-{i:03}.txt")), "").unwrap();
    }
    let store = ScanStore::new("report", FileSearchFilter::All, options(fixture.path())).unwrap();
    finish(&store);
    let mut displayed: std::collections::HashSet<_> = store
        .more(&std::collections::HashSet::new(), &|| false)
        .unwrap()
        .hits
        .into_iter()
        .map(|h| h.path)
        .collect();
    for entry in std::fs::read_dir(store.workspace()).unwrap().flatten() {
        if entry.file_name().to_string_lossy().starts_with("sorted-") {
            std::fs::remove_file(entry.path()).unwrap();
        }
    }
    assert!(store.more(&displayed, &|| false).is_err());
    loop {
        let next = store.more(&displayed, &|| false).unwrap();
        if next.hits.is_empty() {
            break;
        }
        for hit in next.hits {
            assert!(displayed.insert(hit.path));
        }
    }
    assert_eq!(displayed.len(), 193);
}

#[test]
fn continuous_external_sort_reaches_every_match_across_merge_levels() {
    let fixture = tempfile::tempdir().unwrap();
    let store = ScanStore::new("report", FileSearchFilter::All, options(fixture.path())).unwrap();
    let mut writer = BufWriter::new(File::create(store.matches_path()).unwrap());
    let mut boundary = 0;
    for i in (0..17001).rev() {
        let hit = store
            .query
            .rank(&fixture.path().join(format!("report-{i:05}.txt")), false)
            .unwrap();
        boundary += write_match_record(&mut writer, &hit).unwrap();
    }
    writer.flush().unwrap();
    {
        let mut progress = store.progress.lock().unwrap();
        progress.boundary = boundary;
        progress.matches = 17001;
        progress.finished = true;
    }
    let mut displayed = std::collections::HashSet::new();
    let mut names = Vec::new();
    loop {
        let batch = store.more(&displayed, &|| false).unwrap();
        if batch.hits.is_empty() {
            break;
        }
        for hit in batch.hits {
            names.push(hit.path.file_name().unwrap().to_string_lossy().into_owned());
            assert!(displayed.insert(hit.path));
        }
    }
    assert_eq!(displayed.len(), 17001);
    assert!(names.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(
        std::fs::read_dir(store.workspace())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with("sorted-"))
            .count(),
        0
    );
}

#[test]
fn continuous_batches_include_late_higher_ranked_matches_without_duplicates() {
    let fixture = tempfile::tempdir().unwrap();
    for i in 0..150 {
        std::fs::write(fixture.path().join(format!("report-{i:03}.pdf")), "").unwrap();
    }
    let store = ScanStore::new("report", FileSearchFilter::All, options(fixture.path())).unwrap();
    let first = finish(&store);
    let mut displayed: std::collections::HashSet<_> =
        first.hits.into_iter().map(|h| h.path).collect();
    // Simulate a later committed scan batch whose exact match sorts before
    // every displayed row. A forward-only old cursor would miss this hit.
    let late = fixture.path().canonicalize().unwrap().join("report");
    std::fs::write(&late, "").unwrap();
    let mut file = OpenOptions::new()
        .append(true)
        .open(store.matches_path())
        .unwrap();
    let bytes = write_match_record(&mut file, &store.query.rank(&late, false).unwrap()).unwrap();
    file.flush().unwrap();
    {
        let mut progress = store.progress.lock().unwrap();
        progress.boundary += bytes;
        progress.matches += 1;
    }
    let second = store.more(&displayed, &|| false).unwrap();
    assert_eq!(second.hits[0].path, late);
    for hit in second.hits {
        assert!(displayed.insert(hit.path));
    }
    loop {
        let batch = store.more(&displayed, &|| false).unwrap();
        assert!(batch.hits.len() <= PAGE_SIZE);
        for hit in batch.hits {
            assert!(displayed.insert(hit.path));
        }
        if batch.progress.next_cursor.is_none() {
            break;
        }
    }
    assert_eq!(displayed.len(), 151);
    assert!(store.more(&displayed, &|| false).unwrap().hits.is_empty());
    assert!(store.more(&displayed, &|| true).is_err());
}

#[test]
fn all_matches_are_reachable_past_two_pages_with_overlapping_roots_and_folders() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let child = root.join("report-folder");
    std::fs::create_dir(&child).unwrap();
    let mut expected = BTreeSet::from([child.clone()]);
    for i in 0..193 {
        let path = root.join(format!("report-{i:04}.txt"));
        std::fs::write(&path, "").unwrap();
        expected.insert(path);
    }
    let nested = child.join("report-nested.pdf");
    std::fs::write(&nested, "").unwrap();
    expected.insert(nested);
    let mut options = options(&root);
    options.roots.extend([child, root]);
    let store = ScanStore::new("report", FileSearchFilter::All, options).unwrap();
    let page = finish(&store);
    assert!(page.progress.finished);
    assert_eq!(page.progress.issue_count, 0);
    assert_eq!(page.progress.confirmed_matches, expected.len() as u64);
    assert_eq!(all_pages(&store, page), expected);
    let workspace = store.workspace().to_owned();
    drop(store);
    assert!(!workspace.exists());
}

#[test]
fn filters_run_before_page_limits_and_hidden_ignored_noise_directories_are_searched() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap();
    for i in 0..130 {
        std::fs::write(root.join(format!("report-{i:04}.txt")), "").unwrap();
    }
    for name in [
        ".hidden",
        "node_modules",
        "Library",
        "target",
        "build",
        "Package.app",
    ] {
        std::fs::create_dir(root.join(name)).unwrap();
    }
    std::fs::write(root.join(".gitignore"), "*.pdf\n").unwrap();
    let mut expected = BTreeSet::new();
    for name in [
        ".hidden",
        "node_modules",
        "Library",
        "target",
        "build",
        "Package.app",
    ] {
        let path = root.join(name).join("report-hidden.PDF");
        std::fs::write(&path, "").unwrap();
        expected.insert(path);
    }
    let store = ScanStore::new("report", FileSearchFilter::Pdf, options(&root)).unwrap();
    assert_eq!(all_pages(&store, finish(&store)), expected);
    let mut visible = options(&root);
    visible.include_hidden = false;
    visible.excluded_directory_names = vec!["node_modules".into()];
    let store = ScanStore::new("report", FileSearchFilter::Pdf, visible).unwrap();
    let all = all_pages(&store, finish(&store));
    assert_eq!(all.len(), 4);
    assert!(!all.iter().any(|p| p
        .components()
        .any(|c| c.as_os_str() == ".hidden" || c.as_os_str() == "node_modules")));
}

#[test]
fn permission_denial_is_skipped_without_hiding_accessible_matches() {
    let fixture = tempfile::tempdir().unwrap();
    std::fs::write(fixture.path().join("report.txt"), "").unwrap();
    let store = ScanStore::new("report", FileSearchFilter::All, options(fixture.path())).unwrap();
    store.io_issue(
        fixture.path(),
        &std::io::Error::from(std::io::ErrorKind::PermissionDenied),
    );
    let page = finish(&store);
    assert!(page.progress.finished);
    assert_eq!(page.progress.inaccessible_count, 1);
    assert_eq!(page.progress.issue_count, 0);
    assert!(page.progress.issue_examples.is_empty());
    assert_eq!(page.hits.len(), 1);
}

#[test]
fn ordinary_cloud_directory_timeout_still_reports_partial_results() {
    let fixture = tempfile::tempdir().unwrap();
    std::fs::write(fixture.path().join("report.txt"), "").unwrap();
    let store = ScanStore::new("report", FileSearchFilter::All, options(fixture.path())).unwrap();
    store.io_issue(
        &fixture
            .path()
            .join("Library/CloudStorage/OneDrive/Documents"),
        &std::io::Error::from(std::io::ErrorKind::TimedOut),
    );
    let page = finish(&store);
    assert!(page.progress.finished);
    assert_eq!(page.progress.issue_count, 1);
    assert_eq!(page.progress.inaccessible_count, 0);
    assert!(page.progress.issue_examples[0].contains("OneDrive/Documents"));
    assert_eq!(page.hits.len(), 1);
}

#[test]
fn vanished_child_is_skipped_without_hiding_accessible_matches() {
    let fixture = tempfile::tempdir().unwrap();
    std::fs::write(fixture.path().join("report.txt"), "").unwrap();
    let removed = fixture.path().join("updater-temporary-directory");
    std::fs::create_dir(&removed).unwrap();
    let store = ScanStore::new("report", FileSearchFilter::All, options(fixture.path())).unwrap();
    std::fs::remove_dir(&removed).unwrap();
    let error = std::fs::read_dir(&removed).unwrap_err();
    store.io_issue(&removed, &error);
    let page = finish(&store);
    assert!(page.progress.finished);
    assert_eq!(page.progress.issue_count, 0);
    assert_eq!(page.progress.inaccessible_count, 0);
    assert!(page.progress.issue_examples.is_empty());
    assert_eq!(page.hits.len(), 1);
}

#[test]
fn removed_root_reports_its_cause_without_hiding_accessible_matches() {
    let fixture = tempfile::tempdir().unwrap();
    std::fs::write(fixture.path().join("report.txt"), "").unwrap();
    let removed = fixture.path().join("removed");
    std::fs::create_dir(&removed).unwrap();
    let mut policy = options(fixture.path());
    policy.roots.push(removed.clone());
    let store = ScanStore::new("report", FileSearchFilter::All, policy).unwrap();
    std::fs::remove_dir(&removed).unwrap();
    let page = finish(&store);
    assert!(page.progress.finished);
    assert_eq!(page.progress.issue_count, 1);
    assert_eq!(page.progress.inaccessible_count, 0);
    assert!(page.progress.issue_examples[0].starts_with(&removed.display().to_string()));
    assert_eq!(page.hits.len(), 1);
    assert_eq!(
        page.hits[0].path,
        fixture.path().join("report.txt").canonicalize().unwrap()
    );
}

#[cfg(unix)]
#[test]
fn unreadable_directory_is_skipped_and_other_files_remain_searchable() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = tempfile::tempdir().unwrap();
    let blocked = fixture.path().join("report-protected");
    std::fs::create_dir(&blocked).unwrap();
    std::fs::write(blocked.join("report-secret.txt"), "").unwrap();
    std::fs::write(fixture.path().join("report-readable.txt"), "").unwrap();
    std::fs::set_permissions(&blocked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let denied = std::fs::read_dir(&blocked).is_err();
    let mut scoped = options(fixture.path());
    scoped.restrict_to_roots = true;
    let store = ScanStore::new("report", FileSearchFilter::All, scoped).unwrap();
    if denied {
        assert!(store
            .verify_index_hits(
                vec![FileSearchHit {
                    path: blocked.clone(),
                    is_directory: true
                }],
                &|| false
            )
            .is_empty());
    }
    let page = finish(&store);
    std::fs::set_permissions(&blocked, std::fs::Permissions::from_mode(0o700)).unwrap();
    if denied {
        assert_eq!(page.progress.inaccessible_count, 1);
        assert_eq!(page.hits.len(), 1);
    }
    assert!(page.progress.finished);
    assert_eq!(page.progress.issue_count, 0);
}

#[test]
fn authorized_scope_rejects_explicit_paths_and_links_that_escape_it() {
    let fixture = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let fixture_root = fixture.path().canonicalize().unwrap();
    let mut scoped = options(&fixture_root);
    scoped.restrict_to_roots = true;
    std::fs::write(outside.path().join("report.txt"), "").unwrap();
    assert!(ScanStore::new(
        outside.path().to_str().unwrap(),
        FileSearchFilter::All,
        scoped.clone()
    )
    .is_err());
    let escape = fixture
        .path()
        .join("..")
        .join(outside.path().file_name().unwrap());
    assert!(ScanStore::new(
        escape.to_str().unwrap(),
        FileSearchFilter::All,
        scoped.clone()
    )
    .is_err());
    #[cfg(unix)]
    {
        let link = fixture.path().join("link");
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        assert!(ScanStore::new(
            link.to_str().unwrap(),
            FileSearchFilter::All,
            scoped.clone()
        )
        .is_err());
    }
    std::fs::write(fixture_root.join("report.txt"), "").unwrap();
    let store = ScanStore::new(
        fixture_root.to_str().unwrap(),
        FileSearchFilter::All,
        scoped,
    )
    .unwrap();
    assert_eq!(finish(&store).hits.len(), 1);
}

#[test]
fn missing_roots_report_partial_but_do_not_hide_other_roots() {
    let fixture = tempfile::tempdir().unwrap();
    let mut options = options(fixture.path());
    std::fs::write(fixture.path().join("report.txt"), "").unwrap();
    options.roots.insert(0, fixture.path().join("missing"));
    let store = ScanStore::new("report", FileSearchFilter::All, options).unwrap();
    let page = finish(&store);
    assert!(page.progress.finished);
    assert_eq!(page.progress.issue_count, 1);
    assert_eq!(page.hits.len(), 1);
}

#[test]
fn literal_short_unicode_names_share_one_matching_contract() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let line_name = if cfg!(windows) {
        "report line.txt"
    } else {
        "report\nline.txt"
    };
    for name in [
        "报告[季度].md",
        "Café.txt",
        "Straße.md",
        line_name,
        "abbax.txt",
    ] {
        std::fs::write(root.join(name), "").unwrap();
    }
    for (query, expected) in [
        ("报", "报告[季度].md"),
        ("[季度]", "报告[季度].md"),
        ("cafe\u{301}", "Café.txt"),
        ("STRASSE", "Straße.md"),
        ("line", line_name),
    ] {
        let store = ScanStore::new(query, FileSearchFilter::All, options(&root)).unwrap();
        let page = finish(&store);
        assert_eq!(
            page.hits
                .iter()
                .map(|h| h.path.file_name().unwrap().to_str().unwrap())
                .collect::<Vec<_>>(),
            [expected]
        );
    }
    let store = ScanStore::new("aba", FileSearchFilter::All, options(&root)).unwrap();
    assert!(finish(&store).hits.is_empty());
}

#[test]
fn cancelled_scan_and_first_batch_do_not_return_complete_results() {
    let fixture = tempfile::tempdir().unwrap();
    for i in 0..65 {
        std::fs::write(fixture.path().join(format!("report-{i}")), "").unwrap();
    }
    let store = ScanStore::new("report", FileSearchFilter::All, options(fixture.path())).unwrap();
    assert!(store
        .run(&|| true, |_| panic!("cancelled query published"))
        .is_err());
    assert!(!store.progress().finished);
    finish(&store);
    assert!(store.first_page(&|| true).is_err());
    assert!(store.more(&Default::default(), &|| true).is_err());
}

#[test]
fn home_prefixed_file_search_keeps_the_authorized_scope() {
    let home = anywhere_platform::paths::home_directory().expect("test user's home");
    let fixture = tempfile::tempdir_in(&home).unwrap();
    let file = fixture.path().join("项目 file.txt");
    std::fs::write(&file, "contents").unwrap();
    let mut policy = options(fixture.path());
    policy.restrict_to_roots = true;
    for prefix in ["~", "～"] {
        let input = format!(
            "{prefix}/{}",
            file.strip_prefix(&home).unwrap().to_str().unwrap()
        );
        let store = ScanStore::new(&input, FileSearchFilter::All, policy.clone()).unwrap();
        let page = finish(&store);
        assert_eq!(page.hits.len(), 1);
        assert_eq!(page.hits[0].path, file.canonicalize().unwrap());
        assert!(page.progress.finished && page.progress.issue_count == 0);
        // A home alias does not authorize Home when only the fixture is allowed.
        assert!(ScanStore::new(prefix, FileSearchFilter::All, policy.clone()).is_err());
        assert!(ScanStore::new(
            &format!("{prefix}/../"),
            FileSearchFilter::All,
            policy.clone()
        )
        .is_err());
    }
}

#[test]
fn explicit_paths_browse_direct_children_and_exact_files_without_sibling_leaks() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    std::fs::create_dir(root.join("nested")).unwrap();
    std::fs::write(root.join("report.txt"), "").unwrap();
    std::fs::write(root.join("report.txt.bak"), "").unwrap();
    std::fs::write(root.join("nested/report-deep.txt"), "").unwrap();
    let store =
        ScanStore::new(root.to_str().unwrap(), FileSearchFilter::All, options(root)).unwrap();
    let page = finish(&store);
    assert_eq!(page.hits.len(), 3);
    assert!(page
        .hits
        .iter()
        .all(|h| h.path.parent() == Some(root.canonicalize().unwrap().as_path())));
    for (path, count) in [(root.join("report.txt"), 1), (root.join("report"), 2)] {
        let store =
            ScanStore::new(path.to_str().unwrap(), FileSearchFilter::All, options(root)).unwrap();
        let page = finish(&store);
        assert_eq!(page.hits.len(), count);
        assert!(page.progress.finished && page.progress.issue_count == 0);
    }
}

#[test]
fn system_exclusions_are_pruned_from_traversal_and_index_hits() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let temporary = root.join("system-temp");
    let caches = root.join("Library/Caches");
    let paths = [
        root.join("report.txt"),
        root.join("project/tmp/report.txt"),
        root.join(".m2/report.txt"),
        root.join(".cache/report.txt"),
        caches.join("ordinary/report.txt"),
        root.join("Library/CloudStorage/OneDrive-个人/Documents/report.txt"),
        root.join("Library/CloudStorage/OneDrive-个人/project/.Trash/report.txt"),
        root.join("project/.Trash/report.txt"),
        root.join(".Trash/report.txt"),
        root.join("Library/CloudStorage/OneDrive-个人/.Trash/report.txt"),
        temporary.join("report.txt"),
        caches.join("example.ShipIt/update.123/report.txt"),
    ];
    for path in &paths {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }
    let mut store = ScanStore::new("report", FileSearchFilter::All, options(&root)).unwrap();
    store.scope.system_exclusions =
        anywhere_platform::search_exclusions::SearchExclusions::with_locations(
            std::slice::from_ref(&root),
            vec![temporary],
            Some(root.clone()),
        );
    let hits = paths
        .iter()
        .cloned()
        .map(|path| FileSearchHit {
            path,
            is_directory: false,
        })
        .collect();
    let mut indexed: Vec<_> = store
        .verify_index_hits(hits, &|| false)
        .into_iter()
        .map(|hit| hit.path)
        .collect();
    let page = finish(&store);
    let mut scanned: Vec<_> = page.hits.iter().map(|hit| hit.path.clone()).collect();
    let mut expected = paths[..8].to_vec();
    indexed.sort();
    scanned.sort();
    expected.sort();
    assert_eq!(indexed, expected);
    assert_eq!(scanned, expected);
    assert_eq!(page.progress.issue_count, 0);
    for selected in [
        root.join("system-temp"),
        root.join(".Trash"),
        root.join("Library/CloudStorage/OneDrive-个人/.Trash"),
    ] {
        let mut explicit = ScanStore::new(
            selected.to_str().unwrap(),
            FileSearchFilter::All,
            options(&root),
        )
        .unwrap();
        explicit.scope.system_exclusions =
            anywhere_platform::search_exclusions::SearchExclusions::with_locations(
                &explicit.scope.options.roots,
                vec![root.join("system-temp")],
                Some(root.clone()),
            );
        let page = finish(&explicit);
        assert_eq!(page.hits.len(), 1);
        assert_eq!(page.hits[0].path, selected.join("report.txt"));
        assert_eq!(page.progress.issue_count, 0);
    }
}

#[test]
fn provisional_hits_obey_roots_type_hidden_exclusions_existence_and_name() {
    let fixture = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap();
    for dir in [".hidden", "excluded"] {
        std::fs::create_dir(root.join(dir)).unwrap();
    }
    let paths = [
        root.join("report.pdf"),
        root.join(".hidden/report.pdf"),
        root.join("excluded/report.pdf"),
        root.join("report.txt"),
        outside.path().join("report.pdf"),
    ];
    for path in &paths {
        std::fs::write(path, "").unwrap();
    }
    let mut policy = options(&root);
    policy.include_hidden = false;
    policy.excluded_directory_names = vec!["excluded".into()];
    let store = ScanStore::new("report", FileSearchFilter::Pdf, policy).unwrap();
    let mut hits: Vec<_> = paths
        .into_iter()
        .map(|path| FileSearchHit {
            path,
            is_directory: false,
        })
        .collect();
    hits.extend([
        FileSearchHit {
            path: root.join("missing-report.pdf"),
            is_directory: false,
        },
        FileSearchHit {
            path: root.join("report.pdf"),
            is_directory: false,
        },
    ]);
    let verified = store.verify_index_hits(hits, &|| false);
    assert_eq!(verified.len(), 1);
    assert_eq!(verified[0].path, root.join("report.pdf"));
    assert_eq!(finish(&store).hits.len(), 1);
}

#[test]
fn batches_commit_complete_records_before_continuous_delivery() {
    let fixture = tempfile::tempdir().unwrap();
    for i in 0..170 {
        std::fs::write(fixture.path().join(format!("report-{i:03}")), "").unwrap();
    }
    let store = ScanStore::new("report", FileSearchFilter::All, options(fixture.path())).unwrap();
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let mut partial_cursor = None;
    store
        .run(
            &|| {
                if calls.fetch_add(1, AtomicOrdering::Relaxed) == 100 {
                    std::thread::sleep(Duration::from_millis(105));
                }
                false
            },
            |page| {
                let committed = store.first_page(&|| false)?;
                assert_eq!(
                    committed.progress.confirmed_matches,
                    page.progress.confirmed_matches
                );
                if !page.progress.finished {
                    assert!(
                        page.progress.confirmed_matches > 0
                            && page.progress.confirmed_matches < 170
                    );
                    partial_cursor = page.progress.next_cursor;
                }
                Ok(())
            },
        )
        .unwrap();
    assert!(
        partial_cursor.is_some(),
        "intermediate batch with more than one page"
    );
    let complete = store.first_page(&|| false).unwrap();
    assert!(!complete.progress.needs_refresh);
    assert!(store.progress().finished);
    assert_eq!(
        all_pages(&store, store.first_page(&|| false).unwrap()).len(),
        170
    );
}

#[test]
fn broken_storage_is_an_error_and_cannot_be_reported_complete() {
    let fixture = tempfile::tempdir().unwrap();
    let store = ScanStore::new("report", FileSearchFilter::All, options(fixture.path())).unwrap();
    std::fs::remove_file(store.matches_path()).unwrap();
    let error = store
        .run(&|| false, |_| panic!("failed storage published success"))
        .unwrap_err();
    store.fail(&error);
    assert!(store.progress().finished && store.progress().issue_count > 0);
    assert!(store.first_page(&|| false).is_err());
}

#[test]
#[ignore = "large filesystem fixture; run explicitly for coverage regression"]
fn complete_scan_has_no_fifty_thousand_entry_cutoff() {
    let fixture = tempfile::tempdir().unwrap();
    for i in 0..50_100 {
        std::fs::write(fixture.path().join(format!("entry-{i:05}")), "").unwrap();
    }
    std::fs::write(fixture.path().join("needle.pdf"), "").unwrap();
    let store = ScanStore::new("needle", FileSearchFilter::Pdf, options(fixture.path())).unwrap();
    let page = finish(&store);
    assert!(page.progress.finished);
    assert_eq!(page.progress.issue_count, 0);
    assert_eq!(page.progress.scanned_entries, 50_101);
    assert_eq!(page.hits.len(), 1);
}

#[cfg(unix)]
#[test]
fn retargeted_links_are_rechecked_by_index_and_traversal() {
    let fixture = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let target = root.join("report-original.txt");
    let foreign = outside.path().join("report-outside.txt");
    std::fs::write(&target, "synthetic").unwrap();
    std::fs::write(&foreign, "synthetic").unwrap();
    let link = root.join("report-link.txt");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let mut policy = options(&root);
    policy.restrict_to_roots = true;
    let store = ScanStore::new("report", FileSearchFilter::All, policy).unwrap();
    let indexed = || {
        vec![FileSearchHit {
            path: link.clone(),
            is_directory: false,
        }]
    };
    assert_eq!(store.verify_index_hits(indexed(), &|| false).len(), 1);
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&foreign, &link).unwrap();
    assert!(store.verify_index_hits(indexed(), &|| false).is_empty());
    let page = finish(&store);
    assert_eq!(
        page.hits
            .iter()
            .map(|hit| hit.path.clone())
            .collect::<Vec<_>>(),
        vec![target]
    );
    assert!(page.progress.finished);
    assert_eq!(page.progress.issue_count, 0);
}

#[test]
fn path_records_preserve_boundaries_and_reject_truncated_tails() {
    let paths = [
        (PathBuf::from("合成 document.txt"), false),
        (PathBuf::from("nested/目录"), true),
    ];
    let mut complete = Vec::new();
    let mut boundaries = Vec::new();
    for (path, directory) in &paths {
        boundaries.push(write_record(&mut complete, path, *directory).unwrap());
    }
    let mut reader = complete.as_slice();
    for ((path, directory), bytes) in paths.iter().zip(&boundaries) {
        let (decoded, kind, consumed) = read_record(&mut reader).unwrap().unwrap();
        assert_eq!((&decoded, kind, consumed), (path, *directory, *bytes));
    }
    assert!(read_record(&mut reader).unwrap().is_none());
    let first = boundaries[0] as usize;
    for cut in first + 1..complete.len() {
        let mut reader = &complete[..cut];
        assert!(read_record(&mut reader).unwrap().is_some());
        assert!(read_record(&mut reader).is_err(), "truncated tail at {cut}");
    }
    let mut oversized = ((MAX_RECORD + 2) as u32).to_le_bytes().to_vec();
    oversized.push(0);
    assert!(read_record(&mut oversized.as_slice()).is_err());
}

#[test]
fn authorized_root_directory_is_executable_while_adjacent_and_revoked_roots_fail() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().join("Projects");
    let adjacent = fixture.path().join("Projects2");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&adjacent).unwrap();
    let canonical_root = root.canonicalize().unwrap();
    let opts = FileSearchOptions {
        roots: vec![canonical_root.clone()],
        restrict_to_roots: true,
        include_hidden: true,
        ..Default::default()
    };
    let store = ScanStore::new("Projects", FileSearchFilter::All, opts.clone()).unwrap();
    let page = finish(&store);
    assert_eq!(page.hits.len(), 1);
    assert_eq!(page.hits[0].path, canonical_root);

    let dir_context = |path: PathBuf| {
        crate::core::context::ResolvedContext::new(
            anywhere_protocol::DIRECTORY,
            crate::core::context::ContextValue::Directory(path),
            anywhere_protocol::ContextSource::UserInput,
            "file-search",
        )
    };
    assert!(validate_target_in_scope(
        &opts,
        &dir_context(canonical_root.clone())
    ));
    assert!(!regular_file_allowed_in_scope(
        opts.clone(),
        &canonical_root
    ));
    assert!(!validate_target_in_scope(
        &opts,
        &dir_context(adjacent.canonicalize().unwrap())
    ));

    let other = tempfile::tempdir().unwrap();
    let revoked_opts = FileSearchOptions {
        roots: vec![other.path().canonicalize().unwrap()],
        restrict_to_roots: true,
        ..Default::default()
    };
    assert!(!validate_target_in_scope(
        &revoked_opts,
        &dir_context(canonical_root.clone())
    ));

    #[cfg(unix)]
    {
        let link = other.path().join("link-to-root");
        std::os::unix::fs::symlink(&canonical_root, &link).unwrap();
        assert!(!validate_target_in_scope(&opts, &dir_context(link)));
    }

    std::fs::remove_dir(&canonical_root).unwrap();
    std::fs::write(&canonical_root, b"replaced").unwrap();
    assert!(!validate_target_in_scope(
        &opts,
        &dir_context(canonical_root)
    ));
}

#[test]
fn streaming_multi_run_sort_fits_tight_budget_and_cleans_up_on_overflow() {
    let fixture = tempfile::tempdir().unwrap();
    let mut store =
        ScanStore::new("report", FileSearchFilter::All, options(fixture.path())).unwrap();
    let mut writer = BufWriter::new(File::create(store.matches_path()).unwrap());
    let mut boundary = 0u64;
    let total = 2_400usize;
    for i in (0..total).rev() {
        let hit = store
            .query
            .rank(&fixture.path().join(format!("report-{i:05}.txt")), false)
            .unwrap();
        boundary += write_match_record(&mut writer, &hit).unwrap();
    }
    writer.flush().unwrap();
    {
        let mut progress = store.progress.lock().unwrap();
        progress.boundary = boundary;
        progress.matches = total as u64;
        progress.finished = true;
    }
    // Old monolithic merge required ~2x+ output copy (matches + runs + merged);
    // streaming multi-run cursors only need ~1x sorted runs alongside matches.
    store.set_storage_budget(boundary + boundary / 4);
    let mut displayed = std::collections::HashSet::new();
    let mut names = Vec::new();
    loop {
        let batch = store.more(&displayed, &|| false).unwrap();
        if batch.hits.is_empty() {
            break;
        }
        for hit in batch.hits {
            names.push(hit.path.file_name().unwrap().to_string_lossy().into_owned());
            assert!(displayed.insert(hit.path));
        }
    }
    assert_eq!(displayed.len(), total);
    assert!(names.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(store.storage_used(), 0);

    // Budget below the sorted delta size fails cleanly and releases all temp runs.
    let mut tight =
        ScanStore::new("report", FileSearchFilter::All, options(fixture.path())).unwrap();
    let mut writer = BufWriter::new(File::create(tight.matches_path()).unwrap());
    let mut boundary = 0u64;
    for i in (0..total).rev() {
        let hit = tight
            .query
            .rank(&fixture.path().join(format!("report-{i:05}.txt")), false)
            .unwrap();
        boundary += write_match_record(&mut writer, &hit).unwrap();
    }
    writer.flush().unwrap();
    {
        let mut progress = tight.progress.lock().unwrap();
        progress.boundary = boundary;
        progress.matches = total as u64;
        progress.finished = true;
    }
    tight.set_storage_budget(boundary / 2);
    assert!(tight
        .more(&std::collections::HashSet::new(), &|| false)
        .is_err());
    assert_eq!(tight.storage_used(), 0);
    assert_eq!(
        std::fs::read_dir(tight.workspace())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with("sorted-"))
            .count(),
        0
    );
}

#[test]
fn segmented_external_sort_succeeds_across_16_17_32_62_segments_and_recovers_after_overflow() {
    use std::sync::atomic::AtomicBool;

    let fixture = tempfile::tempdir().unwrap();
    let seg_items = 512usize; // matches test SORT_ITEMS
    for segments in [16usize, 17, 32, 62] {
        let total = segments * seg_items;
        let mut store =
            ScanStore::new("item", FileSearchFilter::All, options(fixture.path())).unwrap();
        let mut boundary = 0u64;
        {
            let mut writer =
                BufWriter::new(store.writer(File::create(store.matches_path()).unwrap()));
            for i in (0..total).rev() {
                let hit = store
                    .query
                    .rank(&fixture.path().join(format!("item-{i:06}.txt")), false)
                    .unwrap();
                boundary += write_match_record(&mut writer, &hit).unwrap();
            }
            writer.flush().unwrap();
        }
        {
            let mut progress = store.progress.lock().unwrap();
            progress.boundary = boundary;
            progress.matches = total as u64;
            progress.finished = true;
        }
        assert_eq!(store.storage_used(), boundary);
        // 2.25x raw match bytes must succeed for 16, 17, 32, and 62 segments.
        store.set_storage_budget(boundary * 9 / 4);

        let mut seen_paths = std::collections::HashSet::new();
        let mut names = Vec::with_capacity(total);
        loop {
            let batch = store.more_incremental(None, &|| false).unwrap();
            for hit in batch.hits {
                let name = hit.path.file_name().unwrap().to_string_lossy().into_owned();
                names.push(name);
                assert!(seen_paths.insert(hit.path));
            }
            if batch.progress.next_cursor.is_none() {
                break;
            }
        }
        assert_eq!(store.continuous.lock().unwrap().seen_capacity(), 0);
        assert_eq!(seen_paths.len(), total, "segments={segments}");
        assert!(
            names.windows(2).all(|w| w[0] < w[1]),
            "segments={segments} out of order"
        );
        assert_eq!(
            store.storage_used(),
            boundary,
            "segments={segments} leaked temp runs"
        );
    }

    // Overflow failure cleans up temp runs, increments issue_count, and rebuilds on retry.
    let total = 17 * seg_items;
    let mut store = ScanStore::new("item", FileSearchFilter::All, options(fixture.path())).unwrap();
    let mut boundary = 0u64;
    {
        let mut writer = BufWriter::new(store.writer(File::create(store.matches_path()).unwrap()));
        for i in (0..total).rev() {
            let hit = store
                .query
                .rank(&fixture.path().join(format!("item-{i:06}.txt")), false)
                .unwrap();
            boundary += write_match_record(&mut writer, &hit).unwrap();
        }
        writer.flush().unwrap();
    }
    {
        let mut progress = store.progress.lock().unwrap();
        progress.boundary = boundary;
        progress.matches = total as u64;
        progress.finished = true;
    }
    store.set_storage_budget(boundary + boundary / 4);
    assert!(store.more_incremental(None, &|| false).is_err());
    assert_eq!(store.storage_used(), boundary);
    assert_eq!(store.progress().issue_count, 1);

    // Increasing budget after failure rebuilds from scratch and delivers all items in order.
    store.set_storage_budget(boundary * 3);
    let mut recovered = Vec::with_capacity(total);
    loop {
        let batch = store.more_incremental(None, &|| false).unwrap();
        recovered.extend(
            batch
                .hits
                .into_iter()
                .map(|hit| hit.path.file_name().unwrap().to_string_lossy().into_owned()),
        );
        if batch.progress.next_cursor.is_none() {
            break;
        }
    }
    assert_eq!(recovered.len(), total);
    assert!(recovered.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(store.storage_used(), boundary);

    // Cancellation cleans up temp runs without incrementing issue_count.
    let cancel_flag = AtomicBool::new(false);
    let cancel_store =
        ScanStore::new("item", FileSearchFilter::All, options(fixture.path())).unwrap();
    let mut cancel_boundary = 0u64;
    {
        let mut writer =
            BufWriter::new(cancel_store.writer(File::create(cancel_store.matches_path()).unwrap()));
        for i in (0..total).rev() {
            let hit = cancel_store
                .query
                .rank(&fixture.path().join(format!("item-{i:06}.txt")), false)
                .unwrap();
            cancel_boundary += write_match_record(&mut writer, &hit).unwrap();
        }
        writer.flush().unwrap();
    }
    {
        let mut progress = cancel_store.progress.lock().unwrap();
        progress.boundary = cancel_boundary;
        progress.matches = total as u64;
        progress.finished = true;
    }
    cancel_flag.store(true, std::sync::atomic::Ordering::Release);
    assert!(cancel_store
        .more_incremental(None, &|| cancel_flag
            .load(std::sync::atomic::Ordering::Acquire))
        .is_err());
    assert_eq!(cancel_store.progress().issue_count, 0);
    assert_eq!(cancel_store.storage_used(), cancel_boundary);

    // Mid-merge cancellation with buffered records in BufWriter must discard the
    // buffer before deleting the output chunk so drop() cannot leak budget.
    let mid_merge_store =
        ScanStore::new("item", FileSearchFilter::All, options(fixture.path())).unwrap();
    let mut mid_boundary = 0u64;
    {
        let mut writer = BufWriter::new(
            mid_merge_store.writer(File::create(mid_merge_store.matches_path()).unwrap()),
        );
        for i in (0..total).rev() {
            let hit = mid_merge_store
                .query
                .rank(&fixture.path().join(format!("item-{i:06}.txt")), false)
                .unwrap();
            mid_boundary += write_match_record(&mut writer, &hit).unwrap();
        }
        writer.flush().unwrap();
    }
    {
        let mut progress = mid_merge_store.progress.lock().unwrap();
        progress.boundary = mid_boundary;
        progress.matches = total as u64;
        progress.finished = true;
    }
    let checks = std::sync::atomic::AtomicUsize::new(0);
    let trigger = total + 10;
    assert!(mid_merge_store
        .more_incremental(None, &|| {
            checks.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= trigger
        })
        .is_err());
    assert_eq!(mid_merge_store.progress().issue_count, 0);
    assert_eq!(mid_merge_store.storage_used(), mid_boundary);
}

#[test]
fn pagination_peek_preserves_remaining_bytes_for_unconsumed_runs() {
    let fixture = tempfile::tempdir().unwrap();
    let seg_items = 512usize;
    let store = ScanStore::new("item", FileSearchFilter::All, options(fixture.path())).unwrap();
    let mut boundary = 0u64;
    {
        let mut writer = BufWriter::new(store.writer(File::create(store.matches_path()).unwrap()));
        // Segment 1 (high rank): 4 * PAGE_SIZE + 16 items with short names (highest score).
        for i in 0..(4 * PAGE_SIZE + 16) {
            let hit = store
                .query
                .rank(&fixture.path().join(format!("item-{i:03}")), false)
                .unwrap();
            boundary += write_match_record(&mut writer, &hit).unwrap();
        }
        // Pad segment 1 up to seg_items with mid-rank items.
        for i in (4 * PAGE_SIZE + 16)..seg_items {
            let hit = store
                .query
                .rank(&fixture.path().join(format!("item-mid-{i:04}")), false)
                .unwrap();
            boundary += write_match_record(&mut writer, &hit).unwrap();
        }
        // Segment 2 (low rank): seg_items items that will stay unconsumed across pages.
        for i in 0..seg_items {
            let hit = store
                .query
                .rank(
                    &fixture
                        .path()
                        .join(format!("zzz-very-long-low-rank-item-suffix-{i:04}.dat")),
                    false,
                )
                .unwrap();
            boundary += write_match_record(&mut writer, &hit).unwrap();
        }
        writer.flush().unwrap();
    }
    {
        let mut progress = store.progress.lock().unwrap();
        progress.boundary = boundary;
        progress.matches = (2 * seg_items) as u64;
        progress.finished = false;
    }

    let first_page = store.more_incremental(None, &|| false).unwrap();
    assert_eq!(first_page.hits.len(), PAGE_SIZE);
    let initial_remaining = store.run_remaining_bytes();
    assert_eq!(initial_remaining.len(), 2);
    let low_rank_initial = initial_remaining[1];
    assert!(low_rank_initial > 0);

    // Advance several pages that only consume from segment 1. Segment 2's
    // remaining_bytes estimate must not erode on repeated peeks.
    for _ in 0..3 {
        let page = store.more_incremental(None, &|| false).unwrap();
        assert_eq!(page.hits.len(), PAGE_SIZE);
        let remaining = store.run_remaining_bytes();
        assert_eq!(remaining.len(), 2);
        assert_eq!(remaining[1], low_rank_initial);
    }

    // Draining the remaining matches consumes segment 2 cleanly and reclaims temp files.
    while store
        .more_incremental(None, &|| false)
        .unwrap()
        .progress
        .next_cursor
        .is_some()
    {}
    // A temporary pause must keep deduplication active for later commits.
    assert!(store.continuous.lock().unwrap().seen_capacity() > 0);
    store.progress.lock().unwrap().finished = true;
    let final_page = store.more_incremental(None, &|| false).unwrap();
    assert!(final_page.hits.is_empty());
    assert_eq!(store.continuous.lock().unwrap().seen_capacity(), 0);
    assert_eq!(store.storage_used(), boundary);
}

#[cfg(unix)]
#[test]
fn symlinked_configured_root_is_rejected_and_does_not_escape_scope() {
    let fixture = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret.txt"), "secret").unwrap();
    let root_link = fixture.path().join("root-link");
    std::os::unix::fs::symlink(outside.path(), &root_link).unwrap();

    let opts = FileSearchOptions {
        roots: vec![root_link.clone()],
        restrict_to_roots: true,
        ..Default::default()
    };
    let secret = outside.path().canonicalize().unwrap().join("secret.txt");
    let ctx = crate::core::context::ResolvedContext::new(
        anywhere_protocol::FILE,
        crate::core::context::ContextValue::File(secret),
        anywhere_protocol::ContextSource::UserInput,
        "file-search",
    );
    assert!(!validate_target_in_scope(&opts, &ctx));

    let store = ScanStore::new("secret", FileSearchFilter::All, opts).unwrap();
    let mut hits = Vec::new();
    store
        .run(&|| false, |page| {
            hits.extend(page.hits);
            Ok(())
        })
        .unwrap();
    assert!(hits.is_empty());
    assert!(store.progress().issue_count >= 1);
}

#[test]
fn reduce_runs_fails_before_merging_when_smallest_two_runs_exceed_headroom() {
    let fixture = tempfile::tempdir().unwrap();
    let seg_items = 512usize;
    let total = 17 * seg_items;
    let mut store = ScanStore::new("item", FileSearchFilter::All, options(fixture.path())).unwrap();
    let mut boundary = 0u64;
    let mut first_two_seg_bytes = 0u64;
    {
        let mut writer = BufWriter::new(store.writer(File::create(store.matches_path()).unwrap()));
        for i in 0..total {
            let hit = store
                .query
                .rank(&fixture.path().join(format!("item-{i:06}.txt")), false)
                .unwrap();
            let written = write_match_record(&mut writer, &hit).unwrap();
            boundary += written;
            if i < 2 * seg_items {
                first_two_seg_bytes += written;
            }
        }
        writer.flush().unwrap();
    }
    {
        let mut progress = store.progress.lock().unwrap();
        progress.boundary = boundary;
        progress.matches = total as u64;
        progress.finished = true;
    }
    // Budget fits matches + all 17 runs, but leaves less than the smallest two runs'
    // merge headroom (< first_two_seg_bytes), so reduce_runs must fail cleanly before merging.
    store.set_storage_budget(boundary * 2 + first_two_seg_bytes / 2);
    assert!(store.more_incremental(None, &|| false).is_err());
    assert_eq!(store.storage_used(), boundary);
    assert_eq!(store.progress().issue_count, 1);
    assert_eq!(
        std::fs::read_dir(store.workspace())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with("sorted-"))
            .count(),
        0
    );
}
