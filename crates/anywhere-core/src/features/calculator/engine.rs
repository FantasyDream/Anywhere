//! Pure-Rust inline calculator and instant converter (math, radix, units, timestamps, colors).
//!
//! Strictly bounded in input length and recursion depth, with false-positive guards so
//! ordinary app/file queries (e.g. `42`, `7-Zip`, `1Password`) never produce noisy results.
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
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CalcResult {
    pub display: String,
    pub copy_value: String,
    pub summary: String,
    pub kind: CalcKind,
}

pub fn evaluate(raw: &str) -> Option<CalcResult> {
    let input = raw.trim();
    if input.is_empty() || input.len() > MAX_INPUT_LEN {
        return None;
    }
    if let Some(color) = evaluate_color(input) {
        return Some(color);
    }
    if let Some(ts) = evaluate_timestamp(input) {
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

fn evaluate_math(input: &str) -> Option<CalcResult> {
    let mut parser = Parser::new(input);
    let value = parser.parse_expr(0)?;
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

fn evaluate_expression_value(input: &str) -> Option<f64> {
    let mut parser = Parser::new(input.trim());
    let value = parser.parse_expr(0)?;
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

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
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
            let op = match self.peek() {
                Some(b'*') => b'*',
                Some(b'/') => b'/',
                Some(b'%') => {
                    // Distinguish modulo operator from postfix percent when followed by a term.
                    let saved = self.pos;
                    self.pos += 1;
                    self.skip_ws();
                    let starts_rhs = self
                        .peek()
                        .is_some_and(|b| b.is_ascii_digit() || b == b'(' || b == b'.' || b == b'-');
                    self.pos = saved;
                    if !starts_rhs {
                        break;
                    }
                    b'%'
                }
                _ => break,
            };
            self.pos += 1;
            self.saw_operation = true;
            let rhs = self.parse_power(depth + 1)?;
            lhs = match op {
                b'*' => lhs * rhs,
                b'/' => {
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs / rhs
                }
                b'%' => {
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs % rhs
                }
                _ => unreachable!(),
            };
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
            if self.peek() == Some(b'%') {
                // Only treat `%` as postfix percent if not followed by an operand.
                let next_after = self.bytes.get(self.pos + 1).copied();
                let followed_by_operand = next_after.is_some_and(|b| b.is_ascii_digit());
                if followed_by_operand {
                    break;
                }
                self.pos += 1;
                self.saw_operation = true;
                value /= 100.0;
            } else {
                break;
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
                let value = self.parse_expr(depth + 1)?;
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
                b'_' => {
                    self.pos += 1;
                }
                b',' if saw_digit => {
                    // Treat comma as thousands separator only when followed by 3 digits.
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
                    args.push(self.parse_expr(depth + 1)?);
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
        let target_base = match target.to_ascii_lowercase().as_str() {
            "hex" | "hexadecimal" | "16" => Some(16),
            "bin" | "binary" | "2" => Some(2),
            "oct" | "octal" | "8" => Some(8),
            "dec" | "decimal" | "10" => Some(10),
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
    if let Some(rest) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        let clean = rest.replace('_', "");
        if !clean.is_empty() && clean.chars().all(|c| c.is_ascii_hexdigit()) {
            let n = u64::from_str_radix(&clean, 16).ok()?;
            return Some(CalcResult {
                display: n.to_string(),
                copy_value: n.to_string(),
                summary: format!("0x{n:X} · BIN 0b{n:b} · OCT 0o{n:o}"),
                kind: CalcKind::Radix,
            });
        }
    }
    if let Some(rest) = trimmed
        .strip_prefix("0b")
        .or_else(|| trimmed.strip_prefix("0B"))
    {
        let clean = rest.replace('_', "");
        if !clean.is_empty() && clean.chars().all(|c| matches!(c, '0' | '1')) {
            let n = u64::from_str_radix(&clean, 2).ok()?;
            return Some(CalcResult {
                display: n.to_string(),
                copy_value: n.to_string(),
                summary: format!("0b{n:b} · HEX 0x{n:X} · OCT 0o{n:o}"),
                kind: CalcKind::Radix,
            });
        }
    }
    if let Some(rest) = trimmed
        .strip_prefix("0o")
        .or_else(|| trimmed.strip_prefix("0O"))
    {
        let clean = rest.replace('_', "");
        if !clean.is_empty() && clean.chars().all(|c| matches!(c, '0'..='7')) {
            let n = u64::from_str_radix(&clean, 8).ok()?;
            return Some(CalcResult {
                display: n.to_string(),
                copy_value: n.to_string(),
                summary: format!("0o{n:o} · HEX 0x{n:X} · BIN 0b{n:b}"),
                kind: CalcKind::Radix,
            });
        }
    }
    None
}

fn parse_integer_or_expr(text: &str) -> Option<u64> {
    let trimmed = text.trim();
    if let Some(rest) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        return u64::from_str_radix(&rest.replace('_', ""), 16).ok();
    }
    if let Some(rest) = trimmed
        .strip_prefix("0b")
        .or_else(|| trimmed.strip_prefix("0B"))
    {
        return u64::from_str_radix(&rest.replace('_', ""), 2).ok();
    }
    if let Some(rest) = trimmed
        .strip_prefix("0o")
        .or_else(|| trimmed.strip_prefix("0O"))
    {
        return u64::from_str_radix(&rest.replace('_', ""), 8).ok();
    }
    if let Ok(direct) = trimmed.replace('_', "").parse::<u64>() {
        return Some(direct);
    }
    let value = evaluate_expression_value(trimmed)?;
    if value >= 0.0 && value <= (u64::MAX as f64) && value.fract() == 0.0 {
        Some(value as u64)
    } else {
        None
    }
}

fn format_radix(value: u64, base: u32) -> String {
    match base {
        16 => format!("0x{value:X}"),
        2 => format!("0b{value:b}"),
        8 => format!("0o{value:o}"),
        _ => value.to_string(),
    }
}

fn split_conversion(input: &str) -> Option<(&str, &str)> {
    for sep in [" to ", " in ", " -> ", " => "] {
        if let Some((lhs, rhs)) = split_ascii_case_insensitive(input, sep) {
            let lhs = lhs.trim();
            let rhs = rhs.trim();
            if !lhs.is_empty() && !rhs.is_empty() {
                return Some((lhs, rhs));
            }
        }
    }
    None
}

fn split_ascii_case_insensitive<'a>(input: &'a str, needle: &str) -> Option<(&'a str, &'a str)> {
    let lower = input.to_ascii_lowercase();
    let idx = lower.rfind(needle)?;
    Some((&input[..idx], &input[idx + needle.len()..]))
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum UnitFamily {
    Length,
    Weight,
    Data,
    Time,
    Css,
    Temperature,
}

#[derive(Clone, Copy)]
struct UnitDef {
    family: UnitFamily,
    factor: f64,
    label: &'static str,
}

fn lookup_unit(raw: &str) -> Option<UnitDef> {
    let key = raw.trim().to_ascii_lowercase();
    let def = match key.as_str() {
        "mm" | "millimeter" | "millimeters" => UnitDef {
            family: UnitFamily::Length,
            factor: 0.001,
            label: "mm",
        },
        "cm" | "centimeter" | "centimeters" => UnitDef {
            family: UnitFamily::Length,
            factor: 0.01,
            label: "cm",
        },
        "m" | "meter" | "meters" => UnitDef {
            family: UnitFamily::Length,
            factor: 1.0,
            label: "m",
        },
        "km" | "kilometer" | "kilometers" => UnitDef {
            family: UnitFamily::Length,
            factor: 1000.0,
            label: "km",
        },
        "in" | "inch" | "inches" => UnitDef {
            family: UnitFamily::Length,
            factor: 0.0254,
            label: "in",
        },
        "ft" | "foot" | "feet" => UnitDef {
            family: UnitFamily::Length,
            factor: 0.3048,
            label: "ft",
        },
        "yd" | "yard" | "yards" => UnitDef {
            family: UnitFamily::Length,
            factor: 0.9144,
            label: "yd",
        },
        "mi" | "mile" | "miles" => UnitDef {
            family: UnitFamily::Length,
            factor: 1609.344,
            label: "mi",
        },
        "mg" => UnitDef {
            family: UnitFamily::Weight,
            factor: 0.001,
            label: "mg",
        },
        "g" | "gram" | "grams" => UnitDef {
            family: UnitFamily::Weight,
            factor: 1.0,
            label: "g",
        },
        "kg" | "kilogram" | "kilograms" => UnitDef {
            family: UnitFamily::Weight,
            factor: 1000.0,
            label: "kg",
        },
        "t" | "ton" | "tons" => UnitDef {
            family: UnitFamily::Weight,
            factor: 1_000_000.0,
            label: "t",
        },
        "oz" | "ounce" | "ounces" => UnitDef {
            family: UnitFamily::Weight,
            factor: 28.349_523_125,
            label: "oz",
        },
        "lb" | "lbs" | "pound" | "pounds" => UnitDef {
            family: UnitFamily::Weight,
            factor: 453.592_37,
            label: "lb",
        },
        "b" | "byte" | "bytes" => UnitDef {
            family: UnitFamily::Data,
            factor: 1.0,
            label: "B",
        },
        "kb" => UnitDef {
            family: UnitFamily::Data,
            factor: 1_000.0,
            label: "KB",
        },
        "mb" => UnitDef {
            family: UnitFamily::Data,
            factor: 1_000_000.0,
            label: "MB",
        },
        "gb" => UnitDef {
            family: UnitFamily::Data,
            factor: 1_000_000_000.0,
            label: "GB",
        },
        "tb" => UnitDef {
            family: UnitFamily::Data,
            factor: 1_000_000_000_000.0,
            label: "TB",
        },
        "kib" => UnitDef {
            family: UnitFamily::Data,
            factor: 1024.0,
            label: "KiB",
        },
        "mib" => UnitDef {
            family: UnitFamily::Data,
            factor: 1024.0 * 1024.0,
            label: "MiB",
        },
        "gib" => UnitDef {
            family: UnitFamily::Data,
            factor: 1024.0 * 1024.0 * 1024.0,
            label: "GiB",
        },
        "tib" => UnitDef {
            family: UnitFamily::Data,
            factor: 1024.0 * 1024.0 * 1024.0 * 1024.0,
            label: "TiB",
        },
        "ms" | "millisecond" | "milliseconds" => UnitDef {
            family: UnitFamily::Time,
            factor: 0.001,
            label: "ms",
        },
        "s" | "sec" | "second" | "seconds" => UnitDef {
            family: UnitFamily::Time,
            factor: 1.0,
            label: "s",
        },
        "min" | "minute" | "minutes" => UnitDef {
            family: UnitFamily::Time,
            factor: 60.0,
            label: "min",
        },
        "h" | "hr" | "hour" | "hours" => UnitDef {
            family: UnitFamily::Time,
            factor: 3600.0,
            label: "h",
        },
        "d" | "day" | "days" => UnitDef {
            family: UnitFamily::Time,
            factor: 86_400.0,
            label: "d",
        },
        "w" | "week" | "weeks" => UnitDef {
            family: UnitFamily::Time,
            factor: 604_800.0,
            label: "w",
        },
        "px" => UnitDef {
            family: UnitFamily::Css,
            factor: 1.0,
            label: "px",
        },
        "rem" | "em" => UnitDef {
            family: UnitFamily::Css,
            factor: 16.0,
            label: "rem",
        },
        "pt" => UnitDef {
            family: UnitFamily::Css,
            factor: 4.0 / 3.0,
            label: "pt",
        },
        "c" | "°c" | "celsius" => UnitDef {
            family: UnitFamily::Temperature,
            factor: 0.0,
            label: "°C",
        },
        "f" | "°f" | "fahrenheit" => UnitDef {
            family: UnitFamily::Temperature,
            factor: 1.0,
            label: "°F",
        },
        "k" | "kelvin" => UnitDef {
            family: UnitFamily::Temperature,
            factor: 2.0,
            label: "K",
        },
        _ => return None,
    };
    Some(def)
}

fn evaluate_unit(input: &str) -> Option<CalcResult> {
    let (lhs, rhs) = split_conversion(input)?;
    let to_unit = lookup_unit(rhs)?;
    let (value_part, from_raw) = split_value_and_unit(lhs)?;
    let from_unit = lookup_unit(from_raw)?;
    if from_unit.family != to_unit.family {
        return None;
    }
    let value = evaluate_expression_value(value_part)?;
    let converted = if from_unit.family == UnitFamily::Temperature {
        let celsius = match from_unit.label {
            "°C" => value,
            "°F" => (value - 32.0) * 5.0 / 9.0,
            "K" => value - 273.15,
            _ => return None,
        };
        match to_unit.label {
            "°C" => celsius,
            "°F" => celsius * 9.0 / 5.0 + 32.0,
            "K" => celsius + 273.15,
            _ => return None,
        }
    } else {
        value * from_unit.factor / to_unit.factor
    };
    if !converted.is_finite() {
        return None;
    }
    let number = format_number(converted);
    let display = format!("{number} {}", to_unit.label);
    Some(CalcResult {
        display: display.clone(),
        copy_value: display,
        summary: format!(
            "{} {} → {}",
            format_number(value),
            from_unit.label,
            to_unit.label
        ),
        kind: CalcKind::Unit,
    })
}

fn split_value_and_unit(lhs: &str) -> Option<(&str, &str)> {
    let trimmed = lhs.trim();
    let unit_start = trimmed
        .char_indices()
        .rev()
        .take_while(|&(_, c)| c.is_ascii_alphabetic() || c == '°')
        .last()?
        .0;
    let value_part = trimmed[..unit_start].trim();
    let unit_part = trimmed[unit_start..].trim();
    if value_part.is_empty() || unit_part.is_empty() {
        return None;
    }
    Some((value_part, unit_part))
}

fn evaluate_timestamp(input: &str) -> Option<CalcResult> {
    let lower = input.to_ascii_lowercase();
    let arg = lower
        .strip_prefix("ts ")
        .or_else(|| lower.strip_prefix("timestamp "))
        .or_else(|| lower.strip_prefix("unix "))
        .or_else(|| matches!(lower.as_str(), "ts" | "timestamp" | "unix").then_some("now"))?;
    let arg = arg.trim();
    if arg == "now" {
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
        let iso = format_unix_utc(secs);
        return Some(CalcResult {
            display: secs.to_string(),
            copy_value: secs.to_string(),
            summary: format!("Unix now · {iso}"),
            kind: CalcKind::Timestamp,
        });
    }
    let parsed = arg.replace('_', "").parse::<i64>().ok()?;
    let (secs, millis_note) = if parsed.abs() >= 100_000_000_000 {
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
        summary: format!("Unix {parsed} ({millis_note})"),
        kind: CalcKind::Timestamp,
    })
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
        let (r, g, b) = match hex.len() {
            3 if hex.chars().all(|c| c.is_ascii_hexdigit()) => {
                let mut chars = hex.chars();
                let expand = |c: char| -> Option<u8> {
                    let v = u8::from_str_radix(&c.to_string(), 16).ok()?;
                    Some(v * 17)
                };
                (
                    expand(chars.next()?)?,
                    expand(chars.next()?)?,
                    expand(chars.next()?)?,
                )
            }
            6 if hex.chars().all(|c| c.is_ascii_hexdigit()) => (
                u8::from_str_radix(&hex[0..2], 16).ok()?,
                u8::from_str_radix(&hex[2..4], 16).ok()?,
                u8::from_str_radix(&hex[4..6], 16).ok()?,
            ),
            _ => return None,
        };
        let rgb = format!("rgb({r}, {g}, {b})");
        let (h, s, l) = rgb_to_hsl(r, g, b);
        return Some(CalcResult {
            display: rgb.clone(),
            copy_value: rgb,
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

fn format_number(value: f64) -> String {
    let cleaned = if value.abs() < 1e-12 { 0.0 } else { value };
    if cleaned.fract().abs() < 1e-10 && cleaned.abs() < 1e15 {
        return format!("{}", cleaned.round() as i64);
    }
    let raw = format!("{cleaned:.10}");
    let trimmed = raw.trim_end_matches('0').trim_end_matches('.');
    trimmed.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_math_and_percentages_cleanly() {
        assert_eq!(evaluate("1280 * 0.85").unwrap().display, "1088");
        assert_eq!(evaluate("0.1 + 0.2").unwrap().display, "0.3");
        assert_eq!(evaluate("200 + 15%").unwrap().display, "230");
        assert_eq!(evaluate("(2 + 3) * 4^2").unwrap().display, "80");
        assert_eq!(evaluate("sqrt(144) + max(2, 8)").unwrap().display, "20");
    }

    #[test]
    fn guards_against_plain_numbers_and_app_names() {
        assert!(evaluate("42").is_none());
        assert!(evaluate("2026").is_none());
        assert!(evaluate("7-Zip").is_none());
        assert!(evaluate("1Password").is_none());
        assert!(evaluate("1 / 0").is_none());
    }

    #[test]
    fn converts_radices_units_timestamps_and_colors() {
        assert_eq!(evaluate("0xff").unwrap().display, "255");
        assert_eq!(evaluate("255 to hex").unwrap().display, "0xFF");
        assert_eq!(evaluate("32px to rem").unwrap().display, "2 rem");
        assert_eq!(evaluate("100 c to f").unwrap().display, "212 °F");
        assert_eq!(evaluate("2 gib to mib").unwrap().display, "2048 MiB");
        assert_eq!(
            evaluate("ts 1700000000").unwrap().display,
            "2023-11-14 22:13:20 UTC"
        );
        assert_eq!(evaluate("#2869bf").unwrap().display, "rgb(40, 105, 191)");
        assert_eq!(evaluate("rgb(40, 105, 191)").unwrap().display, "#2869BF");
    }
}
