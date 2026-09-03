use std::collections::HashMap;
use std::io::{Error, ErrorKind};

pub(super) fn append_declared_info_plist(
    output: &mut String,
    declared: &HashMap<String, toml::Value>,
    required_keys: &[&str],
    declaration: &str,
) -> Result<(), std::io::Error> {
    let mut keys = declared
        .keys()
        .filter(|key| !required_keys.contains(&key.as_str()))
        .collect::<Vec<_>>();
    keys.sort_unstable();
    for key in keys {
        output.push_str("\n    <key>");
        push_xml_escaped(output, key);
        output.push_str("</key>\n");
        append_plist_value(output, &declared[key], 1, declaration)?;
    }
    Ok(())
}

fn append_plist_value(
    output: &mut String,
    value: &toml::Value,
    indentation: usize,
    declaration: &str,
) -> Result<(), std::io::Error> {
    let indent = "    ".repeat(indentation);
    match value {
        toml::Value::String(value) => {
            output.push_str(&indent);
            output.push_str("<string>");
            push_xml_escaped(output, value);
            output.push_str("</string>");
        }
        toml::Value::Integer(value) => {
            output.push_str(&format!("{indent}<integer>{value}</integer>"));
        }
        toml::Value::Float(value) if value.is_finite() => {
            output.push_str(&format!("{indent}<real>{value}</real>"));
        }
        toml::Value::Float(_) => {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!("{declaration} cannot contain a non-finite real value"),
            ));
        }
        toml::Value::Boolean(true) => output.push_str(&format!("{indent}<true/>")),
        toml::Value::Boolean(false) => output.push_str(&format!("{indent}<false/>")),
        toml::Value::Datetime(value) => {
            output.push_str(&indent);
            output.push_str("<string>");
            push_xml_escaped(output, &value.to_string());
            output.push_str("</string>");
        }
        toml::Value::Array(values) if values.is_empty() => {
            output.push_str(&format!("{indent}<array/>"));
        }
        toml::Value::Array(values) => {
            output.push_str(&format!("{indent}<array>"));
            for value in values {
                output.push('\n');
                append_plist_value(output, value, indentation + 1, declaration)?;
            }
            output.push('\n');
            output.push_str(&indent);
            output.push_str("</array>");
        }
        toml::Value::Table(values) if values.is_empty() => {
            output.push_str(&format!("{indent}<dict/>"));
        }
        toml::Value::Table(values) => {
            output.push_str(&format!("{indent}<dict>"));
            let mut keys = values.keys().collect::<Vec<_>>();
            keys.sort_unstable();
            for key in keys {
                output.push('\n');
                output.push_str(&"    ".repeat(indentation + 1));
                output.push_str("<key>");
                push_xml_escaped(output, key);
                output.push_str("</key>\n");
                append_plist_value(output, &values[key], indentation + 1, declaration)?;
            }
            output.push('\n');
            output.push_str(&indent);
            output.push_str("</dict>");
        }
    }
    Ok(())
}

pub(super) fn xml_escaped(value: &str) -> String {
    let mut escaped = String::new();
    push_xml_escaped(&mut escaped, value);
    escaped
}

fn push_xml_escaped(output: &mut String, value: &str) {
    for character in value.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '\'' => output.push_str("&apos;"),
            '"' => output.push_str("&quot;"),
            _ => output.push(character),
        }
    }
}
