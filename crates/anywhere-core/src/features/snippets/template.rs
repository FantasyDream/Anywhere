//! Template variable expansion and inline quick-command parsing for snippets.
use std::time::{SystemTime, UNIX_EPOCH};

/// Parsed inline quick-add command (`snip+ name = body` / `片段+ 名称 = 内容`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuickAddSnippet {
    pub title: String,
    pub keyword: String,
    pub body: String,
}

/// Expand supported placeholders (`{date}`, `{time}`, `{datetime}`, `{unix}`, `{uuid}`, `{clipboard}`).
pub fn expand_template<F>(template: &str, mut read_clipboard: F) -> String
where
    F: FnMut() -> Option<String>,
{
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    expand_template_at(template, secs, &mut read_clipboard)
}

pub(crate) fn expand_template_at<F>(
    template: &str,
    unix_secs: i64,
    read_clipboard: &mut F,
) -> String
where
    F: FnMut() -> Option<String>,
{
    let mut out = template.to_owned();
    if out.contains("{date}") || out.contains("{time}") || out.contains("{datetime}") {
        let (date, time) = format_utc_parts(unix_secs);
        out = out.replace("{date}", &date);
        out = out.replace("{time}", &time);
        out = out.replace("{datetime}", &format!("{date} {time}"));
    }
    if out.contains("{unix}") {
        out = out.replace("{unix}", &unix_secs.to_string());
    }
    if out.contains("{uuid}") {
        while let Some(pos) = out.find("{uuid}") {
            let uuid = random_uuid_v4().unwrap_or_default();
            out.replace_range(pos..pos + "{uuid}".len(), &uuid);
        }
    }
    if out.contains("{clipboard}") {
        let clip = read_clipboard().unwrap_or_default();
        out = out.replace("{clipboard}", &clip);
    }
    out
}

/// Parse `snip+ <name> = <body>`, `snippet+ <name> = <body>`, or `片段+ <名称> = <内容>`.
pub fn parse_quick_add(raw: &str) -> Option<QuickAddSnippet> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = if lower.starts_with("snip+") {
        trimmed[5..].trim()
    } else if lower.starts_with("snippet+") {
        trimmed[8..].trim()
    } else {
        trimmed.strip_prefix("片段+")?.trim()
    };
    let (lhs, rhs) = rest.split_once('=').or_else(|| rest.split_once('＝'))?;
    let title = lhs.trim();
    let body = rhs.trim();
    if title.is_empty() || body.is_empty() {
        return None;
    }
    let keyword = title
        .split_whitespace()
        .next()
        .unwrap_or(title)
        .to_ascii_lowercase();
    Some(QuickAddSnippet {
        title: title.to_owned(),
        keyword,
        body: body.replace("\\n", "\n"),
    })
}

/// Parse `snip- <filter>`, `snippet- <filter>`, or `片段- <关键词>`.
pub fn parse_quick_delete(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("snip-") {
        Some(trimmed[5..].trim())
    } else if lower.starts_with("snippet-") {
        Some(trimmed[8..].trim())
    } else {
        trimmed.strip_prefix("片段-").map(str::trim)
    }
}

fn random_uuid_v4() -> Option<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Some(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3],
        bytes[4], bytes[5],
        bytes[6], bytes[7],
        bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    ))
}

fn format_utc_parts(secs: i64) -> (String, String) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);
    (
        format!("{year:04}-{month:02}-{day:02}"),
        format!("{hour:02}:{minute:02}:{second:02}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_date_time_unix_uuid_and_clipboard_placeholders() {
        let mut reads = 0;
        let result = expand_template_at(
            "Date={date} Time={time} DT={datetime} Unix={unix} Clip={clipboard} ID={uuid}",
            1_700_000_000,
            &mut || {
                reads += 1;
                Some("hello".into())
            },
        );
        assert_eq!(reads, 1);
        assert!(result.starts_with(
            "Date=2023-11-14 Time=22:13:20 DT=2023-11-14 22:13:20 Unix=1700000000 Clip=hello ID="
        ));
        assert_eq!(result.rsplit("ID=").next().unwrap().len(), 36);
    }

    #[test]
    fn skips_clipboard_read_when_placeholder_is_absent() {
        let mut reads = 0;
        let result = expand_template_at("Plain {date}", 1_700_000_000, &mut || {
            reads += 1;
            Some("secret".into())
        });
        assert_eq!(reads, 0);
        assert_eq!(result, "Plain 2023-11-14");
    }

    #[test]
    fn parses_bilingual_quick_add_and_delete_commands() {
        let added = parse_quick_add("snip+ sig = Best regards,\\nAlex").unwrap();
        assert_eq!(added.title, "sig");
        assert_eq!(added.keyword, "sig");
        assert_eq!(added.body, "Best regards,\nAlex");

        let zh = parse_quick_add("片段+ 周报 = 本周进展：{date}").unwrap();
        assert_eq!(zh.title, "周报");
        assert_eq!(zh.body, "本周进展：{date}");

        assert_eq!(parse_quick_delete("snip- sig"), Some("sig"));
        assert_eq!(parse_quick_delete("片段- 周报"), Some("周报"));
        assert!(parse_quick_add("snip+ missing_body").is_none());
    }
}
