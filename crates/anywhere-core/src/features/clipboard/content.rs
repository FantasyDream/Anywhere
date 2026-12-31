//! Pure derivation of search metadata and bounded, non-executing previews.
use super::history::*;
use anywhere_platform::clipboard::ClipboardPayload;

pub fn image_format(name: &str) -> bool {
    matches!(
        name,
        "public.png"
            | "public.tiff"
            | "public.jpeg"
            | "public.jpeg-2000"
            | "com.compuserve.gif"
            | "org.webmproject.webp"
            | "PNG"
            | "JFIF"
    ) || name.starts_with("image/")
}
pub fn rich_format(name: &str) -> bool {
    matches!(
        name,
        "public.html"
            | "public.rtf"
            | "text/html"
            | "text/rtf"
            | "HTML Format"
            | "Rich Text Format"
    )
}
pub fn is_single_http_url(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    url::Url::parse(trimmed).is_ok_and(|parsed| {
        matches!(parsed.scheme(), "http" | "https")
            && parsed.host_str().is_some_and(|host| !host.is_empty())
    })
}

pub fn metadata(payload: &ClipboardPayload) -> (String, String, String) {
    let files = payload.files().unwrap_or_default();
    let has_rich = payload.formats.iter().any(|f| rich_format(&f.name));
    let has_non_empty_text = payload
        .plain_text()
        .is_some_and(|text| !text.trim().is_empty());
    let has_non_tiff_image = payload
        .formats
        .iter()
        .any(|f| image_format(&f.name) && f.name != "public.tiff");
    let is_single_link = payload.plain_text().is_some_and(is_single_http_url);
    let kind = if !files.is_empty() {
        "files"
    } else if is_single_link && !has_non_tiff_image {
        "link"
    } else if has_rich && has_non_empty_text && !has_non_tiff_image {
        "rich_text"
    } else if payload.formats.iter().any(|f| image_format(&f.name)) {
        "image"
    } else if has_rich {
        "rich_text"
    } else if payload.plain_text().is_some() {
        "text"
    } else {
        "binary"
    };
    // Keep full bodies borrowed, even when several representations are present.
    let parts: Vec<&str> = if !files.is_empty() {
        files.iter().map(String::as_str).collect()
    } else if let Some(text) = payload.plain_text() {
        vec![text]
    } else {
        payload
            .formats
            .iter()
            .filter(|f| rich_format(&f.name))
            .filter_map(|f| std::str::from_utf8(&f.data).ok())
            .collect()
    };
    const MAX_SEARCH_BYTES: usize = 128 * 1024;
    let bytes = parts.iter().map(|s| s.len()).sum::<usize>() + parts.len().saturating_sub(1);
    let suffix = payload
        .formats
        .iter()
        .map(|f| f.name.len() + 1)
        .sum::<usize>()
        + 1
        + kind.len();
    let mut search = String::with_capacity(bytes.min(MAX_SEARCH_BYTES) + suffix);
    for (i, part) in parts.iter().enumerate() {
        if search.len() == MAX_SEARCH_BYTES {
            break;
        }
        if i > 0 {
            search.push('\n');
        }
        let remaining = MAX_SEARCH_BYTES - search.len();
        search.push_str(&part[..part.floor_char_boundary(remaining.min(part.len()))]);
        if part.len() > remaining {
            break;
        }
    }
    let title = if !files.is_empty() {
        let name = std::path::Path::new(&files[0])
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&files[0]);
        if files.len() == 1 {
            name.to_owned()
        } else {
            format!("{name} + {} files", files.len() - 1)
        }
    } else if parts.iter().any(|part| !part.trim().is_empty()) {
        search.chars().take(SUMMARY_CHARACTERS).collect()
    } else if kind == "image" {
        "Image".into()
    } else {
        format!("{} data", payload.formats[0].name)
    };
    let summary = title
        .chars()
        .take(SUMMARY_CHARACTERS)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    for (i, format) in payload.formats.iter().enumerate() {
        search.push(if i == 0 { '\n' } else { ' ' });
        search.push_str(&format.name);
    }
    search.push('\n');
    search.push_str(kind);
    // Most paths / JSON / source text are ASCII. Normalize the owned index in
    // place; Unicode keeps str's context-sensitive rules (for example final Σ).
    if search.is_ascii() {
        search.make_ascii_lowercase();
    } else {
        search = search.to_lowercase();
    }
    (kind.into(), summary, search)
}
#[cfg(test)]
mod tests {
    use super::*;
    use anywhere_platform::clipboard::ClipboardFormat;
    #[test]
    fn rich_index_stops_at_first_partial_character_and_keeps_format_names() {
        let mut payload = ClipboardPayload {
            formats: vec![
                ClipboardFormat {
                    name: "public.html".into(),
                    data: b"One".to_vec(),
                },
                ClipboardFormat {
                    name: "text/rtf".into(),
                    data: b"Two".to_vec(),
                },
            ],
        };
        assert_eq!(
            metadata(&payload),
            (
                "rich_text".into(),
                "One Two".into(),
                "one\ntwo\npublic.html text/rtf\nrich_text".into()
            )
        );
        let prefix = "x".repeat(128 * 1024 - 1);
        payload.formats[0].data = format!("{prefix}中").into_bytes();
        assert_eq!(
            metadata(&payload).2,
            format!("{prefix}\npublic.html text/rtf\nrich_text")
        );
    }
    #[test]
    fn borrowed_plain_text_preserves_unicode_search_and_content_past_summary() {
        let mut payload = ClipboardPayload::text("ΟΣ İHELLO\n中文 TailNeedle");
        payload.formats.push(ClipboardFormat {
            name: "Application/X-Example".into(),
            data: vec![],
        });
        let (kind, summary, search) = metadata(&payload);
        assert_eq!(kind, "text");
        assert_eq!(summary, "ΟΣ İHELLO 中文 TailNeedle");
        assert_eq!(search, "ος i\u{307}hello\n中文 tailneedle\ntext/plain;charset=utf-8 application/x-example\ntext");
        let payload = ClipboardPayload::text(&format!("{}TailNeedle", "A".repeat(8192)));
        let (_, summary, search) = metadata(&payload);
        assert_eq!(summary.chars().count(), SUMMARY_CHARACTERS);
        assert!(search.contains("tailneedle\ntext/plain;charset=utf-8\ntext"));
    }
    #[test]
    fn link_classification_handles_http_https_and_rejects_prose_or_other_schemes() {
        let (kind, summary, _) = metadata(&ClipboardPayload::text("  https://example.com/a?x=1  "));
        assert_eq!(kind, "link");
        assert!(summary.contains("https://example.com/a?x=1"));
        assert_eq!(
            metadata(&ClipboardPayload::text("http://localhost:3000/test")).0,
            "link"
        );
        assert_eq!(
            metadata(&ClipboardPayload::text("https://example.com extra prose")).0,
            "text"
        );
        assert_eq!(
            metadata(&ClipboardPayload::text(
                "https://example.com\nhttps://other.com"
            ))
            .0,
            "text"
        );
        assert_eq!(
            metadata(&ClipboardPayload::text("ftp://example.com/file")).0,
            "text"
        );
        assert_eq!(
            metadata(&ClipboardPayload::text("javascript:alert(1)")).0,
            "text"
        );
    }
}
