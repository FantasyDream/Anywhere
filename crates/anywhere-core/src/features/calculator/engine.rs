//! Pure-Rust inline calculator and instant converter (math, bitwise, radix, units, timestamps, colors, UUID).
//!
//! Strictly bounded in input length and recursion depth, with false-positive guards so
//! ordinary app/file queries (e.g. `42`, `7-Zip`, `1Password`) never produce noisy results.
use super::units::evaluate_unit;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_INPUT_LEN: usize = 256;
const MAX_DEPTH: usize = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CalcKind {
    Math,
    Radix,
    Unit,
    Timestamp,
    Color,
    Uuid,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CalcResult {
    pub display: String,
    pub copy_value: String,
    pub summary: String,
    pub kind: CalcKind,
}

/// Evaluate user-typed Universal Search input (includes keyword triggers like `uuid`, `ts now`).
pub fn evaluate(raw: &str) -> Option<CalcResult> {
    let input = raw.trim();
    if input.is_empty() || input.len() > MAX_INPUT_LEN {
        return None;
    }
    if let Some(uuid) = evaluate_uuid(input) {
        return Some(uuid);
    }
    evaluate_value_input(input, true)
}

/// Evaluate selected text from Current App (excludes bare keyword triggers like `uuid` or `ts`).
pub fn evaluate_selection(raw: &str) -> Option<CalcResult> {
    let input = raw.trim();
    if input.is_empty() || input.len() > MAX_INPUT_LEN || input.contains(['\n', '\r']) {
        return None;
    }
    evaluate_value_input(input, false)
}

fn evaluate_value_input(input: &str, allow_now_keywords: bool) -> Option<CalcResult> {
    if let Some(color) = evaluate_color(input) {
        return Some(color);
    }
    if let Some(ts) = evaluate_timestamp(input, allow_now_keywords) {
        return Some(ts);
    }
    if let Some(radix) = evaluate_radix(input) {
        return Some(radix);
    }
    if let Some(unit) = evaluate_unit(input) {
        return Some(unit);
    }
    evaluate_math(input)
}

fn evaluate_uuid(input: &str) -> Option<CalcResult> {
    if !matches!(
        input.to_ascii_lowercase().as_str(),
        "uuid" | "uuid4" | "uuidv4"
    ) {
        return None;
    }
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let uuid = format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3],
        bytes[4], bytes[5],
        bytes[6], bytes[7],
        bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    );
    Some(CalcResult {
        display: uuid.clone(),
        copy_value: uuid,
        summary: "UUID v4 · Random".into(),
        kind: CalcKind::Uuid,
    })
}

fn evaluate_math(input: &str) -> Option<CalcResult> {
    let mut parser = Parser::new(input);
    let value = parser.parse_bitwise(0)?;
    parser.skip_ws();
    if !parser.is_eof() || !parser.saw_operation || !value.is_finite() {
        return None;
    }
    let formatted = format_number(value);
    Some(CalcResult {
        display: formatted.clone(),
        copy_value: formatted,
        summary: format!("= {input}"),
        kind: CalcKind::Math,
    })
}

pub(super) fn evaluate_expression_value(input: &str) -> Option<f64> {
    let mut parser = Parser::new(input.trim());
    let value = parser.parse_bitwise(0)?;
    parser.skip_ws();
    (parser.is_eof() && value.is_finite()).then_some(value)
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    saw_operation: bool,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
            saw_operation: false,
        }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn peek2(&self) -> Option<(u8, u8)> {
        Some((*self.bytes.get(self.pos)?, *self.bytes.get(self.pos + 1)?))
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn parse_bitwise(&mut self, depth: usize) -> Option<f64> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut lhs = self.parse_shift(depth + 1)?;
        loop {
            self.skip_ws();
            let op = match self.peek() {
                Some(b'&') => b'&',
                Some(b'|') => b'|',
                _ => break,
            };
            self.pos += 1;
            self.saw_operation = true;
            let rhs = self.parse_shift(depth + 1)?;
            let a = to_exact_i64(lhs)?;
            let b = to_exact_i64(rhs)?;
            lhs = match op {
                b'&' => (a & b) as f64,
                b'|' => (a | b) as f64,
                _ => unreachable!(),
            };
        }
        Some(lhs)
    }

    fn parse_shift(&mut self, depth: usize) -> Option<f64> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut lhs = self.parse_expr(depth + 1)?;
        loop {
            self.skip_ws();
            let dir = match self.peek2() {
                Some((b'<', b'<')) => 0,
                Some((b'>', b'>')) => 1,
                _ => break,
            };
            self.pos += 2;
            self.saw_operation = true;
            let rhs = self.parse_expr(depth + 1)?;
            let a = to_exact_i64(lhs)?;
            let shift = u32::try_from(to_exact_i64(rhs)?).ok()?;
            if shift >= 63 {
                return None;
            }
            lhs = if dir == 0 {
                a.checked_shl(shift)? as f64
            } else {
                a.checked_shr(shift)? as f64
            };
        }
        Some(lhs)
    }

    fn parse_expr(&mut self, depth: usize) -> Option<f64> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut lhs = self.parse_term(depth + 1)?;
        loop {
            self.skip_ws();
            let op = match self.peek() {
                Some(b'+') => b'+',
                Some(b'-') => b'-',
                _ => break,
            };
            self.pos += 1;
            self.saw_operation = true;
            let (rhs, is_percent) = self.parse_term_with_percent(depth + 1)?;
            lhs = match (op, is_percent) {
                (b'+', true) => lhs + lhs * rhs,
                (b'-', true) => lhs - lhs * rhs,
                (b'+', false) => lhs + rhs,
                (b'-', false) => lhs - rhs,
                _ => unreachable!(),
            };
        }
        Some(lhs)
    }

    fn parse_term_with_percent(&mut self, depth: usize) -> Option<(f64, bool)> {
        let start = self.pos;
        let value = self.parse_term(depth)?;
        let consumed = &self.bytes[start..self.pos];
        let is_percent = consumed.last() == Some(&b'%')
            && !consumed.contains(&b'*')
            && !consumed.contains(&b'/');
        Some((value, is_percent))
    }

    fn parse_term(&mut self, depth: usize) -> Option<f64> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut lhs = self.parse_power(depth + 1)?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    self.saw_operation = true;
                    lhs *= self.parse_power(depth + 1)?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    self.saw_operation = true;
                    let rhs = self.parse_power(depth + 1)?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs /= rhs;
                }
                Some(b'%') => {
                    let saved = self.pos;
                    self.pos += 1;
                    self.skip_ws();
                    let starts_rhs = self
                        .peek()
                        .is_some_and(|b| b.is_ascii_digit() || b == b'(' || b == b'.' || b == b'-');
                    if !starts_rhs {
                        self.pos = saved;
                        break;
                    }
                    self.saw_operation = true;
                    let rhs = self.parse_power(depth + 1)?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs %= rhs;
                }
                // Implicit multiplication: `2(3+4)`, `(2+3)(4+5)`, `2pi`, `2sqrt(9)`.
                Some(b'(') | Some(b'a'..=b'z') | Some(b'A'..=b'Z') => {
                    let saved = self.pos;
                    let saved_op = self.saw_operation;
                    if let Some(rhs) = self.parse_power(depth + 1) {
                        self.saw_operation = true;
                        lhs *= rhs;
                    } else {
                        self.pos = saved;
                        self.saw_operation = saved_op;
                        break;
                    }
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_power(&mut self, depth: usize) -> Option<f64> {
        if depth > MAX_DEPTH {
            return None;
        }
        let base = self.parse_unary(depth + 1)?;
        self.skip_ws();
        if self.peek() == Some(b'^') {
            self.pos += 1;
            self.saw_operation = true;
            let exp = self.parse_power(depth + 1)?;
            return Some(base.powf(exp));
        }
        Some(base)
    }

    fn parse_unary(&mut self, depth: usize) -> Option<f64> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.skip_ws();
        match self.peek() {
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary(depth + 1)
            }
            Some(b'-') => {
                self.pos += 1;
                Some(-self.parse_unary(depth + 1)?)
            }
            _ => self.parse_postfix(depth + 1),
        }
    }

    fn parse_postfix(&mut self, depth: usize) -> Option<f64> {
        let mut value = self.parse_primary(depth + 1)?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'%') => {
                    let followed_by_operand =
                        self.bytes.get(self.pos + 1).is_some_and(u8::is_ascii_digit);
                    if followed_by_operand {
                        break;
                    }
                    self.pos += 1;
                    self.saw_operation = true;
                    value /= 100.0;
                }
                Some(b'!') => {
                    self.pos += 1;
                    self.saw_operation = true;
                    let n = u64::try_from(to_exact_i64(value)?).ok()?;
                    if n > 20 {
                        return None;
                    }
                    let fact = (1..=n).try_fold(1u64, u64::checked_mul)?;
                    value = fact as f64;
                }
                _ => break,
            }
        }
        Some(value)
    }

    fn parse_primary(&mut self, depth: usize) -> Option<f64> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'(' => {
                self.pos += 1;
                let value = self.parse_bitwise(depth + 1)?;
                self.skip_ws();
                if self.peek() != Some(b')') {
                    return None;
                }
                self.pos += 1;
                Some(value)
            }
            b'0'..=b'9' | b'.' => self.parse_number(),
            b'a'..=b'z' | b'A'..=b'Z' => self.parse_ident(depth + 1),
            _ => None,
        }
    }

    fn parse_number(&mut self) -> Option<f64> {
        let start = self.pos;
        if self
            .bytes
            .get(start..start + 2)
            .is_some_and(|pair| matches!(pair, b"0x" | b"0X" | b"0b" | b"0B" | b"0o" | b"0O"))
        {
            let radix = match self.bytes[start + 1] {
                b'x' | b'X' => 16,
                b'b' | b'B' => 2,
                _ => 8,
            };
            self.pos += 2;
            let mut digits = String::new();
            while let Some(b) = self.peek() {
                if b == b'_' {
                    self.pos += 1;
                } else if (b as char).is_digit(radix) {
                    digits.push(b as char);
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if digits.is_empty() {
                return None;
            }
            self.saw_operation = true;
            return u64::from_str_radix(&digits, radix).ok().map(|n| n as f64);
        }

        let mut cleaned = String::new();
        let mut saw_dot = false;
        let mut saw_digit = false;
        while let Some(b) = self.peek() {
            match b {
                b'0'..=b'9' => {
                    saw_digit = true;
                    cleaned.push(b as char);
                    self.pos += 1;
                }
                b'_' => self.pos += 1,
                b',' if saw_digit => {
                    let rest = self.bytes.get(self.pos + 1..self.pos + 4);
                    if rest.is_some_and(|chunk| chunk.iter().all(u8::is_ascii_digit)) {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                b'.' if !saw_dot => {
                    saw_dot = true;
                    cleaned.push('.');
                    self.pos += 1;
                }
                _ => break,
            }
        }
        if !saw_digit {
            return None;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            let saved = self.pos;
            cleaned.push('e');
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                cleaned.push(self.peek()? as char);
                self.pos += 1;
            }
            let exp_start = cleaned.len();
            while let Some(b @ b'0'..=b'9') = self.peek() {
                cleaned.push(b as char);
                self.pos += 1;
            }
            if cleaned.len() == exp_start {
                self.pos = saved;
                cleaned.pop();
            } else {
                self.saw_operation = true;
            }
        }
        cleaned.parse::<f64>().ok()
    }

    fn parse_ident(&mut self, depth: usize) -> Option<f64> {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || b == b'_' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let name = std::str::from_utf8(&self.bytes[start..self.pos])
            .ok()?
            .to_ascii_lowercase();
        self.skip_ws();
        if self.peek() == Some(b'(') {
            self.pos += 1;
            let mut args = Vec::new();
            self.skip_ws();
            if self.peek() != Some(b')') {
                loop {
                    args.push(self.parse_bitwise(depth + 1)?);
                    self.skip_ws();
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b')') => break,
                        _ => return None,
                    }
                }
            }
            if self.peek() != Some(b')') {
                return None;
            }
            self.pos += 1;
            self.saw_operation = true;
            return eval_function(&name, &args);
        }
        match name.as_str() {
            "pi" => Some(std::f64::consts::PI),
            "e" => Some(std::f64::consts::E),
            "tau" => Some(std::f64::consts::TAU),
            _ => None,
        }
    }
}

fn to_exact_i64(value: f64) -> Option<i64> {
    if value.is_finite()
        && value.fract() == 0.0
        && value >= (i64::MIN as f64)
        && value <= (i64::MAX as f64)
    {
        Some(value as i64)
    } else {
        None
    }
}

fn eval_function(name: &str, args: &[f64]) -> Option<f64> {
    match (name, args) {
        ("sqrt", [x]) if *x >= 0.0 => Some(x.sqrt()),
        ("abs", [x]) => Some(x.abs()),
        ("sin", [x]) => Some(x.sin()),
        ("cos", [x]) => Some(x.cos()),
        ("tan", [x]) => Some(x.tan()),
        ("ln", [x]) if *x > 0.0 => Some(x.ln()),
        ("log" | "log10", [x]) if *x > 0.0 => Some(x.log10()),
        ("log2", [x]) if *x > 0.0 => Some(x.log2()),
        ("round", [x]) => Some(x.round()),
        ("floor", [x]) => Some(x.floor()),
        ("ceil", [x]) => Some(x.ceil()),
        ("pow", [x, y]) => Some(x.powf(*y)),
        ("min", [first, rest @ ..]) => Some(rest.iter().copied().fold(*first, f64::min)),
        ("max", [first, rest @ ..]) => Some(rest.iter().copied().fold(*first, f64::max)),
        _ => None,
    }
}

fn evaluate_radix(input: &str) -> Option<CalcResult> {
    if let Some((lhs, target)) = split_conversion(input) {
        let target_base = match target.trim().to_ascii_lowercase().as_str() {
            "hex" | "hexadecimal" | "16" | "十六进制" => Some(16),
            "bin" | "binary" | "2" | "二进制" => Some(2),
            "oct" | "octal" | "8" | "八进制" => Some(8),
            "dec" | "decimal" | "10" | "十进制" => Some(10),
            _ => None,
        };
        if let Some(base) = target_base {
            let integer = parse_integer_or_expr(lhs)?;
            let formatted = format_radix(integer, base);
            return Some(CalcResult {
                display: formatted.clone(),
                copy_value: formatted,
                summary: format!("DEC {integer} · HEX 0x{integer:X} · BIN 0b{integer:b}"),
                kind: CalcKind::Radix,
            });
        }
    }

    let trimmed = input.trim();
    for (prefixes, radix, prefix_display) in [
        (["0x", "0X"], 16_u32, "0x"),
        (["0b", "0B"], 2_u32, "0b"),
        (["0o", "0O"], 8_u32, "0o"),
    ] {
        let Some(rest) = prefixes.iter().find_map(|p| trimmed.strip_prefix(p)) else {
            continue;
        };
        let clean = rest.replace('_', "");
        if clean.is_empty() || !clean.chars().all(|c| c.is_digit(radix)) {
            continue;
        }
        let n = u64::from_str_radix(&clean, radix).ok()?;
        let summary = match prefix_display {
            "0x" => format!("0x{n:X} · BIN 0b{n:b} · OCT 0o{n:o}"),
            "0b" => format!("0b{n:b} · HEX 0x{n:X} · OCT 0o{n:o}"),
            _ => format!("0o{n:o} · HEX 0x{n:X} · BIN 0b{n:b}"),
        };
        return Some(CalcResult {
            display: n.to_string(),
            copy_value: n.to_string(),
            summary,
            kind: CalcKind::Radix,
        });
    }
    None
}

fn parse_integer_or_expr(text: &str) -> Option<u64> {
    let trimmed = text.trim();
    for (prefixes, radix) in [
        (["0x", "0X"], 16_u32),
        (["0b", "0B"], 2_u32),
        (["0o", "0O"], 8_u32),
    ] {
        if let Some(rest) = prefixes.iter().find_map(|p| trimmed.strip_prefix(p)) {
            return u64::from_str_radix(&rest.replace('_', ""), radix).ok();
        }
    }
    if let Ok(direct) = trimmed.replace('_', "").parse::<u64>() {
        return Some(direct);
    }
    let value = evaluate_expression_value(trimmed)?;
    (value >= 0.0 && value <= (u64::MAX as f64) && value.fract() == 0.0).then_some(value as u64)
}

fn format_radix(value: u64, base: u32) -> String {
    match base {
        16 => format!("0x{value:X}"),
        2 => format!("0b{value:b}"),
        8 => format!("0o{value:o}"),
        _ => value.to_string(),
    }
}

pub(super) fn split_conversion(input: &str) -> Option<(&str, &str)> {
    for sep in [
        " to ", " in ", " -> ", " => ", " 转 ", " 换算 ", " 等于 ", "转",
    ] {
        if let Some((lhs, rhs)) = split_last_case_insensitive(input, sep) {
            let lhs = lhs.trim();
            let rhs = rhs.trim();
            if !lhs.is_empty() && !rhs.is_empty() {
                return Some((lhs, rhs));
            }
        }
    }
    None
}

fn split_last_case_insensitive<'a>(input: &'a str, needle: &str) -> Option<(&'a str, &'a str)> {
    if needle.is_ascii() {
        let lower = input.to_ascii_lowercase();
        let idx = lower.rfind(needle)?;
        Some((&input[..idx], &input[idx + needle.len()..]))
    } else {
        let idx = input.rfind(needle)?;
        Some((&input[..idx], &input[idx + needle.len()..]))
    }
}

fn evaluate_timestamp(input: &str, allow_now_keywords: bool) -> Option<CalcResult> {
    if let Some(relative) = evaluate_relative_date(input) {
        return Some(relative);
    }
    let lower = input.to_ascii_lowercase();
    let arg = lower
        .strip_prefix("ts ")
        .or_else(|| lower.strip_prefix("timestamp "))
        .or_else(|| lower.strip_prefix("unix "))
        .or_else(|| input.strip_prefix("时间戳 "))
        .or_else(|| {
            (allow_now_keywords && matches!(lower.as_str(), "ts" | "timestamp" | "unix" | "时间戳"))
                .then_some("now")
        })?;
    let arg = arg.trim();
    if arg == "now" {
        let secs = current_unix_seconds()?;
        let iso = format_unix_utc(secs);
        return Some(CalcResult {
            display: secs.to_string(),
            copy_value: secs.to_string(),
            summary: format!("Unix now · {iso}"),
            kind: CalcKind::Timestamp,
        });
    }
    if let Some(secs) = parse_iso_utc(arg) {
        let iso = format_unix_utc(secs);
        return Some(CalcResult {
            display: secs.to_string(),
            copy_value: secs.to_string(),
            summary: format!("Unix (s) · {iso}"),
            kind: CalcKind::Timestamp,
        });
    }
    let parsed = arg.replace('_', "").parse::<i64>().ok()?;
    let (secs, unit_note) = if parsed.abs() >= 100_000_000_000 {
        (parsed / 1000, "ms")
    } else {
        (parsed, "s")
    };
    if !(-62_135_596_800..=253_402_300_799).contains(&secs) {
        return None;
    }
    let iso = format_unix_utc(secs);
    Some(CalcResult {
        display: iso.clone(),
        copy_value: iso,
        summary: format!("Unix {parsed} ({unit_note})"),
        kind: CalcKind::Timestamp,
    })
}

fn evaluate_relative_date(input: &str) -> Option<CalcResult> {
    let lower = input.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("now")
        .or_else(|| lower.strip_prefix("today"))?
        .trim();
    let (sign, rest) = if let Some(r) = rest.strip_prefix('+') {
        (1_i64, r.trim())
    } else {
        let r = rest.strip_prefix('-')?;
        (-1_i64, r.trim())
    };
    let pos = rest.find(|c: char| !c.is_ascii_digit())?;
    let (num_str, unit_str) = (rest[..pos].trim(), rest[pos..].trim());
    let amount = num_str.parse::<i64>().ok()?;
    let seconds_per_unit = match unit_str {
        "s" | "sec" | "秒" => 1_i64,
        "m" | "min" | "分钟" => 60,
        "h" | "hr" | "hour" | "hours" | "小时" => 3600,
        "d" | "day" | "days" | "天" => 86_400,
        "w" | "week" | "weeks" | "周" => 604_800,
        _ => return None,
    };
    let delta = sign.checked_mul(amount)?.checked_mul(seconds_per_unit)?;
    let target = current_unix_seconds()?.checked_add(delta)?;
    let iso = format_unix_utc(target);
    Some(CalcResult {
        display: iso.clone(),
        copy_value: iso,
        summary: format!("{input} · Unix {target}"),
        kind: CalcKind::Timestamp,
    })
}

fn current_unix_seconds() -> Option<i64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs() as i64)
}

fn parse_iso_utc(input: &str) -> Option<i64> {
    let trimmed = input.trim().trim_end_matches('z').trim_end_matches('Z');
    let (date_part, time_part) = if let Some((d, t)) = trimmed.split_once('T') {
        (d, Some(t))
    } else if let Some((d, t)) = trimmed.split_once(' ') {
        (d, Some(t))
    } else {
        (trimmed, None)
    };
    let mut date_it = date_part.split('-');
    let year: i64 = date_it.next()?.parse().ok()?;
    let month: u32 = date_it.next()?.parse().ok()?;
    let day: u32 = date_it.next()?.parse().ok()?;
    if date_it.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (hour, minute, second) = if let Some(time_str) = time_part {
        let mut t_it = time_str.split(':');
        let h: i64 = t_it.next()?.parse().ok()?;
        let m: i64 = t_it.next()?.parse().ok()?;
        let s: i64 = t_it.next().unwrap_or("0").parse().ok()?;
        if t_it.next().is_some()
            || !(0..24).contains(&h)
            || !(0..60).contains(&m)
            || !(0..60).contains(&s)
        {
            return None;
        }
        (h, m, s)
    } else {
        (0, 0, 0)
    };
    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + u64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

/// Howard Hinnant's civil-from-days algorithm: zero external date crates.
fn format_unix_utc(secs: i64) -> String {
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
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

fn evaluate_color(input: &str) -> Option<CalcResult> {
    if let Some(hex) = input.strip_prefix('#') {
        let hex_ok = hex.chars().all(|c| c.is_ascii_hexdigit());
        if !hex_ok {
            return None;
        }
        let (r, g, b, alpha) = match hex.len() {
            3 => {
                let bytes: Vec<u8> = hex
                    .chars()
                    .map(|c| u8::from_str_radix(&c.to_string(), 16).ok().map(|v| v * 17))
                    .collect::<Option<Vec<_>>>()?;
                (bytes[0], bytes[1], bytes[2], None)
            }
            6 => (
                u8::from_str_radix(&hex[0..2], 16).ok()?,
                u8::from_str_radix(&hex[2..4], 16).ok()?,
                u8::from_str_radix(&hex[4..6], 16).ok()?,
                None,
            ),
            8 => (
                u8::from_str_radix(&hex[0..2], 16).ok()?,
                u8::from_str_radix(&hex[2..4], 16).ok()?,
                u8::from_str_radix(&hex[4..6], 16).ok()?,
                Some(u8::from_str_radix(&hex[6..8], 16).ok()?),
            ),
            _ => return None,
        };
        let (h, s, l) = rgb_to_hsl(r, g, b);
        let display = match alpha {
            Some(a) => format!(
                "rgba({r}, {g}, {b}, {})",
                format_number(f64::from(a) / 255.0)
            ),
            None => format!("rgb({r}, {g}, {b})"),
        };
        return Some(CalcResult {
            display: display.clone(),
            copy_value: display,
            summary: format!("#{r:02X}{g:02X}{b:02X} · hsl({h}, {s}%, {l}%)"),
            kind: CalcKind::Color,
        });
    }
    let lower = input.to_ascii_lowercase();
    if let Some(inner) = lower
        .strip_prefix("rgb(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let parts: Vec<u8> = inner
            .split(',')
            .map(|part| part.trim().parse::<u8>().ok())
            .collect::<Option<Vec<_>>>()?;
        if let [r, g, b] = parts.as_slice() {
            let hex = format!("#{r:02X}{g:02X}{b:02X}");
            let (h, s, l) = rgb_to_hsl(*r, *g, *b);
            return Some(CalcResult {
                display: hex.clone(),
                copy_value: hex,
                summary: format!("rgb({r}, {g}, {b}) · hsl({h}, {s}%, {l}%)"),
                kind: CalcKind::Color,
            });
        }
    }
    if let Some(inner) = lower
        .strip_prefix("hsl(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if let [h_str, s_str, l_str] = parts.as_slice() {
            let h: f64 = h_str.trim_end_matches("deg").trim().parse().ok()?;
            let s: f64 = s_str.trim_end_matches('%').trim().parse().ok()?;
            let l: f64 = l_str.trim_end_matches('%').trim().parse().ok()?;
            if !(0.0..=100.0).contains(&s) || !(0.0..=100.0).contains(&l) {
                return None;
            }
            let (r, g, b) = hsl_to_rgb(h, s, l);
            let hex = format!("#{r:02X}{g:02X}{b:02X}");
            return Some(CalcResult {
                display: hex.clone(),
                copy_value: hex,
                summary: format!("rgb({r}, {g}, {b}) · hsl({h:.0}, {s:.0}%, {l:.0}%)"),
                kind: CalcKind::Color,
            });
        }
    }
    None
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (u16, u8, u8) {
    let rf = f64::from(r) / 255.0;
    let gf = f64::from(g) / 255.0;
    let bf = f64::from(b) / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) / 2.0;
    let delta = max - min;
    if delta == 0.0 {
        return (0, 0, (l * 100.0).round() as u8);
    }
    let s = delta / (1.0 - (2.0 * l - 1.0).abs());
    let mut h = if (max - rf).abs() < f64::EPSILON {
        60.0 * (((gf - bf) / delta) % 6.0)
    } else if (max - gf).abs() < f64::EPSILON {
        60.0 * (((bf - rf) / delta) + 2.0)
    } else {
        60.0 * (((rf - gf) / delta) + 4.0)
    };
    if h < 0.0 {
        h += 360.0;
    }
    (
        h.round() as u16 % 360,
        (s * 100.0).round() as u8,
        (l * 100.0).round() as u8,
    )
}

fn hsl_to_rgb(h: f64, s_pct: f64, l_pct: f64) -> (u8, u8, u8) {
    let h = h.rem_euclid(360.0);
    let s = s_pct / 100.0;
    let l = l_pct / 100.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r1, g1, b1) = match h as u16 {
        0..=59 => (c, x, 0.0),
        60..=119 => (x, c, 0.0),
        120..=179 => (0.0, c, x),
        180..=239 => (0.0, x, c),
        240..=299 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let to_u8 = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (to_u8(r1), to_u8(g1), to_u8(b1))
}

pub(super) fn format_number(value: f64) -> String {
    let cleaned = if value.abs() < 1e-12 { 0.0 } else { value };
    if cleaned.fract().abs() < 1e-10 && cleaned.abs() < 1e15 {
        return format!("{}", cleaned.round() as i64);
    }
    let raw = format!("{cleaned:.10}");
    raw.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_math_implicit_mul_factorial_and_bitwise() {
        assert_eq!(evaluate("1280 * 0.85").unwrap().display, "1088");
        assert_eq!(evaluate("0.1 + 0.2").unwrap().display, "0.3");
        assert_eq!(evaluate("200 + 15%").unwrap().display, "230");
        assert_eq!(evaluate("2(3 + 4)").unwrap().display, "14");
        assert_eq!(evaluate("(2 + 3)(4 + 5)").unwrap().display, "45");
        assert_eq!(evaluate("5!").unwrap().display, "120");
        assert_eq!(evaluate("1 << 16").unwrap().display, "65536");
        assert_eq!(evaluate("0xff & 0x0f").unwrap().display, "15");
        assert_eq!(evaluate("sqrt(144) + max(2, 8)").unwrap().display, "20");
    }

    #[test]
    fn guards_against_plain_numbers_and_app_names() {
        assert!(evaluate("42").is_none());
        assert!(evaluate("2026").is_none());
        assert!(evaluate("7-Zip").is_none());
        assert!(evaluate("1Password").is_none());
        assert!(evaluate("1 / 0").is_none());
        assert!(evaluate_selection("uuid").is_none());
        assert!(evaluate_selection("ts").is_none());
    }

    #[test]
    fn converts_bilingual_units_radices_timestamps_colors_and_uuid() {
        assert_eq!(evaluate("0xff").unwrap().display, "255");
        assert_eq!(evaluate("255 转 十六进制").unwrap().display, "0xFF");
        assert_eq!(evaluate("32px 转 rem").unwrap().display, "2 rem");
        assert_eq!(evaluate("2斤 转 kg").unwrap().display, "1 kg");
        assert_eq!(
            evaluate("100 华氏度 to 摄氏度").unwrap().summary,
            "100 °F → °C"
        );
        assert_eq!(evaluate("2 gib to mib").unwrap().display, "2048 MiB");
        assert_eq!(
            evaluate("180 deg to rad").unwrap().display,
            "3.1415926536 rad"
        );
        assert_eq!(
            evaluate("ts 1700000000").unwrap().display,
            "2023-11-14 22:13:20 UTC"
        );
        assert_eq!(
            evaluate("ts 2023-11-14 22:13:20").unwrap().display,
            "1700000000"
        );
        assert_eq!(evaluate("#2869bf").unwrap().display, "rgb(40, 105, 191)");
        assert_eq!(evaluate("rgb(40, 105, 191)").unwrap().display, "#2869BF");
        assert_eq!(evaluate("hsl(214, 65%, 45%)").unwrap().display, "#2869BD");
        let uuid = evaluate("uuid").unwrap();
        assert_eq!(uuid.kind, CalcKind::Uuid);
        assert_eq!(uuid.display.len(), 36);
        assert_eq!(&uuid.display[14..15], "4");
    }
}
