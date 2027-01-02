//! Bilingual (English + Chinese) unit conversion table and helpers for the calculator.
use super::engine::{
    evaluate_expression_value, format_number, split_conversion, CalcKind, CalcResult,
};

#[derive(Clone, Copy, Eq, PartialEq)]
enum UnitFamily {
    Length,
    Weight,
    Data,
    Speed,
    Area,
    Volume,
    Angle,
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

pub(super) fn evaluate_unit(input: &str) -> Option<CalcResult> {
    let (lhs, rhs) = split_conversion(input)?;
    let to_unit = lookup_unit(rhs)?;
    let (value_part, from_raw) = split_value_and_unit(lhs)?;
    let from_unit = lookup_unit(from_raw)?;
    if from_unit.family != to_unit.family {
        return None;
    }
    let value = evaluate_expression_value(value_part)?;
    let converted = convert_value(value, from_unit, to_unit)?;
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

fn convert_value(value: f64, from: UnitDef, to: UnitDef) -> Option<f64> {
    if from.family != UnitFamily::Temperature {
        return Some(value * from.factor / to.factor);
    }
    let celsius = match from.label {
        "°C" => value,
        "°F" => (value - 32.0) * 5.0 / 9.0,
        "K" => value - 273.15,
        _ => return None,
    };
    match to.label {
        "°C" => Some(celsius),
        "°F" => Some(celsius * 9.0 / 5.0 + 32.0),
        "K" => Some(celsius + 273.15),
        _ => None,
    }
}

fn split_value_and_unit(lhs: &str) -> Option<(&str, &str)> {
    let trimmed = lhs.trim();
    // Allow trailing `2` for area units like `m2`, `km2`, `ft2` without eating leading digits like `2斤`.
    let core = trimmed.strip_suffix('2').unwrap_or(trimmed);
    let unit_start = core
        .char_indices()
        .rev()
        .take_while(|&(_, c)| c.is_alphabetic() || matches!(c, '°' | '/' | '²'))
        .last()?
        .0;
    let value_part = trimmed[..unit_start].trim();
    let unit_part = trimmed[unit_start..].trim();
    if value_part.is_empty() || unit_part.is_empty() {
        return None;
    }
    Some((value_part, unit_part))
}

fn lookup_unit(raw: &str) -> Option<UnitDef> {
    let key = raw.trim().to_ascii_lowercase();
    lookup_length_or_weight(&key)
        .or_else(|| lookup_data_or_speed(&key))
        .or_else(|| lookup_area_volume_angle(&key))
        .or_else(|| lookup_time_css_temp(&key))
}

fn lookup_length_or_weight(key: &str) -> Option<UnitDef> {
    Some(match key {
        "mm" | "millimeter" | "millimeters" | "毫米" => UnitDef {
            family: UnitFamily::Length,
            factor: 0.001,
            label: "mm",
        },
        "cm" | "centimeter" | "centimeters" | "厘米" | "公分" => UnitDef {
            family: UnitFamily::Length,
            factor: 0.01,
            label: "cm",
        },
        "m" | "meter" | "meters" | "米" => UnitDef {
            family: UnitFamily::Length,
            factor: 1.0,
            label: "m",
        },
        "km" | "kilometer" | "kilometers" | "公里" | "千米" => UnitDef {
            family: UnitFamily::Length,
            factor: 1000.0,
            label: "km",
        },
        "in" | "inch" | "inches" | "英寸" => UnitDef {
            family: UnitFamily::Length,
            factor: 0.0254,
            label: "in",
        },
        "ft" | "foot" | "feet" | "英尺" => UnitDef {
            family: UnitFamily::Length,
            factor: 0.3048,
            label: "ft",
        },
        "yd" | "yard" | "yards" | "码" => UnitDef {
            family: UnitFamily::Length,
            factor: 0.9144,
            label: "yd",
        },
        "mi" | "mile" | "miles" | "英里" => UnitDef {
            family: UnitFamily::Length,
            factor: 1609.344,
            label: "mi",
        },
        "mg" | "毫克" => UnitDef {
            family: UnitFamily::Weight,
            factor: 0.001,
            label: "mg",
        },
        "g" | "gram" | "grams" | "克" => UnitDef {
            family: UnitFamily::Weight,
            factor: 1.0,
            label: "g",
        },
        "kg" | "kilogram" | "kilograms" | "公斤" | "千克" => UnitDef {
            family: UnitFamily::Weight,
            factor: 1000.0,
            label: "kg",
        },
        "斤" => UnitDef {
            family: UnitFamily::Weight,
            factor: 500.0,
            label: "斤",
        },
        "两" => UnitDef {
            family: UnitFamily::Weight,
            factor: 50.0,
            label: "两",
        },
        "t" | "ton" | "tons" | "吨" => UnitDef {
            family: UnitFamily::Weight,
            factor: 1_000_000.0,
            label: "t",
        },
        "oz" | "ounce" | "ounces" | "盎司" => UnitDef {
            family: UnitFamily::Weight,
            factor: 28.349_523_125,
            label: "oz",
        },
        "lb" | "lbs" | "pound" | "pounds" | "磅" => UnitDef {
            family: UnitFamily::Weight,
            factor: 453.592_37,
            label: "lb",
        },
        _ => return None,
    })
}

fn lookup_data_or_speed(key: &str) -> Option<UnitDef> {
    Some(match key {
        "b" | "byte" | "bytes" | "字节" => UnitDef {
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
        "pb" => UnitDef {
            family: UnitFamily::Data,
            factor: 1_000_000_000_000_000.0,
            label: "PB",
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
        "m/s" | "mps" | "米每秒" => UnitDef {
            family: UnitFamily::Speed,
            factor: 1.0,
            label: "m/s",
        },
        "km/h" | "kmh" | "kph" | "公里每小时" => UnitDef {
            family: UnitFamily::Speed,
            factor: 1.0 / 3.6,
            label: "km/h",
        },
        "mph" | "英里每小时" => UnitDef {
            family: UnitFamily::Speed,
            factor: 0.447_04,
            label: "mph",
        },
        "knot" | "knots" | "kt" | "节" => UnitDef {
            family: UnitFamily::Speed,
            factor: 1852.0 / 3600.0,
            label: "kt",
        },
        _ => return None,
    })
}

fn lookup_area_volume_angle(key: &str) -> Option<UnitDef> {
    Some(match key {
        "cm2" | "cm²" | "平方厘米" => UnitDef {
            family: UnitFamily::Area,
            factor: 0.0001,
            label: "cm²",
        },
        "m2" | "m²" | "sqm" | "平方米" | "平米" => UnitDef {
            family: UnitFamily::Area,
            factor: 1.0,
            label: "m²",
        },
        "km2" | "km²" | "平方公里" | "平方千米" => UnitDef {
            family: UnitFamily::Area,
            factor: 1_000_000.0,
            label: "km²",
        },
        "ft2" | "ft²" | "sqft" | "平方英尺" => UnitDef {
            family: UnitFamily::Area,
            factor: 0.092_903_04,
            label: "ft²",
        },
        "ha" | "hectare" | "公顷" => UnitDef {
            family: UnitFamily::Area,
            factor: 10_000.0,
            label: "ha",
        },
        "acre" | "acres" | "英亩" => UnitDef {
            family: UnitFamily::Area,
            factor: 4_046.856_422_4,
            label: "acre",
        },
        "亩" => UnitDef {
            family: UnitFamily::Area,
            factor: 2000.0 / 3.0,
            label: "亩",
        },
        "ml" | "毫升" => UnitDef {
            family: UnitFamily::Volume,
            factor: 0.001,
            label: "ml",
        },
        "l" | "liter" | "liters" | "升" => UnitDef {
            family: UnitFamily::Volume,
            factor: 1.0,
            label: "L",
        },
        "gal" | "gallon" | "gallons" | "加仑" => UnitDef {
            family: UnitFamily::Volume,
            factor: 3.785_411_784,
            label: "gal",
        },
        "cup" | "cups" | "杯" => UnitDef {
            family: UnitFamily::Volume,
            factor: 0.236_588_236_5,
            label: "cup",
        },
        "floz" => UnitDef {
            family: UnitFamily::Volume,
            factor: 0.029_573_529_562_5,
            label: "fl oz",
        },
        "deg" | "degree" | "degrees" | "°" | "度" => UnitDef {
            family: UnitFamily::Angle,
            factor: 1.0,
            label: "°",
        },
        "rad" | "radian" | "radians" | "弧度" => UnitDef {
            family: UnitFamily::Angle,
            factor: 180.0 / std::f64::consts::PI,
            label: "rad",
        },
        _ => return None,
    })
}

fn lookup_time_css_temp(key: &str) -> Option<UnitDef> {
    Some(match key {
        "ms" | "millisecond" | "milliseconds" | "毫秒" => UnitDef {
            family: UnitFamily::Time,
            factor: 0.001,
            label: "ms",
        },
        "s" | "sec" | "second" | "seconds" | "秒" => UnitDef {
            family: UnitFamily::Time,
            factor: 1.0,
            label: "s",
        },
        "min" | "minute" | "minutes" | "分钟" | "分" => UnitDef {
            family: UnitFamily::Time,
            factor: 60.0,
            label: "min",
        },
        "h" | "hr" | "hour" | "hours" | "小时" | "时" => UnitDef {
            family: UnitFamily::Time,
            factor: 3600.0,
            label: "h",
        },
        "d" | "day" | "days" | "天" | "日" => UnitDef {
            family: UnitFamily::Time,
            factor: 86_400.0,
            label: "d",
        },
        "w" | "week" | "weeks" | "周" | "星期" => UnitDef {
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
        "c" | "°c" | "celsius" | "摄氏度" => UnitDef {
            family: UnitFamily::Temperature,
            factor: 0.0,
            label: "°C",
        },
        "f" | "°f" | "fahrenheit" | "华氏度" => UnitDef {
            family: UnitFamily::Temperature,
            factor: 1.0,
            label: "°F",
        },
        "k" | "kelvin" | "开尔文" => UnitDef {
            family: UnitFamily::Temperature,
            factor: 2.0,
            label: "K",
        },
        _ => return None,
    })
}
