//! How error messages name a tree value, in the words and number format the managed reader
//! uses, so the same broken tree gives the same text on both sides.

use acacia_binary::Value;
use alloc::format;
use alloc::string::String;
use core::fmt::Write;

/// The kind of a value: "a string", "an integer", ...
pub fn kind(value: &Value) -> &'static str {
    match value {
        Value::String(_) => "a string",
        Value::Integer(_) => "an integer",
        Value::Float(_) => "a number",
        Value::Boolean(_) => "a boolean",
        Value::Datetime(_) => "a datetime",
        Value::Array(_) => "an array",
        Value::Table(_) => "a table",
    }
}

/// A value as a reader expectation names it: "the string 'x'", "the integer 3", ...
pub fn describe(value: &Value) -> String {
    match value {
        Value::String(text) => format!("the string '{text}'"),
        Value::Integer(number) => format!("the integer {number}"),
        Value::Float(number) => format!("the number {}", round_trip(*number)),
        Value::Boolean(flag) => String::from(if *flag { "true" } else { "false" }),
        Value::Datetime(text) => text.clone(),
        Value::Array(_) => String::from("an array"),
        Value::Table(_) => String::from("a table"),
    }
}

/// The shortest text that reads back as `value`, laid out the way .NET's invariant `"R"`
/// format lays out a double: fixed point while the decimal point stays within the digits
/// (or 15 places) and the value is at least 0.0001, else `d.dddE+xx`.
pub fn round_trip(value: f64) -> String {
    special(value).unwrap_or_else(|| lay_out(&format!("{value:e}"), 15))
}

/// [`round_trip`] for a single, which .NET lays out within 7 places.
pub fn round_trip_single(value: f32) -> String {
    special(f64::from(value)).unwrap_or_else(|| lay_out(&format!("{value:e}"), 7))
}

fn special(value: f64) -> Option<String> {
    if value.is_nan() {
        Some(String::from("NaN"))
    } else if value.is_infinite() {
        Some(String::from(if value > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        }))
    } else if value == 0.0 {
        Some(String::from(if value.is_sign_negative() {
            "-0"
        } else {
            "0"
        }))
    } else {
        None
    }
}

/// Lays out Rust's shortest scientific text (`-1.5e-7`) in the .NET form.
fn lay_out(scientific: &str, precision: i32) -> String {
    let (negative, body) = match scientific.strip_prefix('-') {
        Some(body) => (true, body),
        None => (false, scientific),
    };
    let (mantissa, exponent) = body.split_once('e').unwrap_or((body, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let scale = exponent + 1;
    let widest = i32::try_from(digits.len())
        .unwrap_or(i32::MAX)
        .max(precision);

    let mut text = String::with_capacity(digits.len() + 8);
    if negative {
        text.push('-');
    }
    if scale > widest || scale < -3 {
        text.push_str(&digits[..1]);
        if digits.len() > 1 {
            text.push('.');
            text.push_str(&digits[1..]);
        }
        text.push('E');
        text.push(if exponent < 0 { '-' } else { '+' });
        let _ = write!(text, "{:02}", exponent.unsigned_abs());
    } else if scale > 0 {
        let point = scale as usize;
        if digits.len() <= point {
            text.push_str(&digits);
            text.extend(core::iter::repeat_n('0', point - digits.len()));
        } else {
            text.push_str(&digits[..point]);
            text.push('.');
            text.push_str(&digits[point..]);
        }
    } else {
        text.push_str("0.");
        text.extend(core::iter::repeat_n('0', scale.unsigned_abs() as usize));
        text.push_str(&digits);
    }
    text
}

/// `FireDamage` as `fire_damage`: an underscore before each uppercase letter after the
/// first, then all lowercase.
pub fn snake_case(name: &str) -> String {
    let mut snake = String::with_capacity(name.len() + 4);
    for (index, character) in name.chars().enumerate() {
        if index > 0 && character.is_uppercase() {
            snake.push('_');
        }
        snake.extend(character.to_lowercase());
    }
    snake
}

#[cfg(test)]
#[path = "tests/text.rs"]
mod tests;
