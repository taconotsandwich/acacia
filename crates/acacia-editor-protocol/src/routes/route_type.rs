//! The types the route registry writes: `string`, `list<f64>`,
//! `object { a: string, b?: list<u64> } | null`. Parsed here they give each route
//! a JSON Schema and let an invocation check its arguments before any step runs.

use crate::EditorHostValue;
use serde_json::{Map, Value, json};

#[derive(Clone, Debug, PartialEq)]
pub enum RouteType {
    /// Described in words only, as a type too large to spell in the registry.
    Described,
    Null,
    Bool,
    Integer,
    Number,
    String,
    Enum(Vec<String>),
    List {
        item: Box<RouteType>,
        length: Option<usize>,
    },
    Object(Vec<RouteField>),
    OneOf(Vec<RouteType>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct RouteField {
    pub name: String,
    pub required: bool,
    pub ty: RouteType,
}

/// Split at each `separator` outside any bracket.
fn split_top(text: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (index, c) in text.char_indices() {
        match c {
            '<' | '(' | '{' | '[' => depth += 1,
            '>' | ')' | '}' | ']' => depth = depth.saturating_sub(1),
            c if c == separator && depth == 0 => {
                parts.push(&text[start..index]);
                start = index + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

fn is_word(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn fixed_numbers(length: usize) -> RouteType {
    RouteType::List {
        item: Box::new(RouteType::Number),
        length: Some(length),
    }
}

fn parse_fields(body: &str) -> Vec<RouteField> {
    split_top(body, ',')
        .into_iter()
        .map(str::trim)
        .filter(|field| !field.is_empty())
        .map(|field| {
            let (name, ty) = field
                .split_once(':')
                .map_or((field, RouteType::Described), |(name, ty)| {
                    (name, RouteType::parse(ty))
                });
            let name = name.trim();
            RouteField {
                name: name.trim_end_matches('?').to_owned(),
                required: !name.ends_with('?'),
                ty,
            }
        })
        .collect()
}

impl RouteType {
    pub fn parse(text: &str) -> Self {
        let text = text.trim();
        // `string: Edit | Playing` and `string (cube | sphere)` list a string's values.
        for prefix in ["string:", "string ("] {
            if let Some(values) = text.strip_prefix(prefix)
                && values.contains('|')
            {
                return Self::Enum(
                    values
                        .trim_end_matches(')')
                        .split('|')
                        .map(|value| value.trim().to_owned())
                        .collect(),
                );
            }
        }
        // `X, or null when ...` is `X | null` said in words.
        if let Some((value, _)) = text.split_once(", or null") {
            return Self::OneOf(vec![Self::parse(value), Self::Null]);
        }
        let alternatives = split_top(text, '|');
        if alternatives.len() > 1 {
            let alternatives: Vec<&str> = alternatives
                .into_iter()
                .map(str::trim)
                // An omitted argument is an optional one, which the argument says.
                .filter(|alternative| *alternative != "omitted")
                .collect();
            if alternatives.len() == 1 {
                return Self::parse(alternatives[0]);
            }
            // Named values: `ScanOnly | ImportStale`, or `"2d" | "3d"`.
            if alternatives.iter().all(|alternative| {
                alternative.starts_with('"')
                    || (is_word(alternative) && alternative.starts_with(char::is_uppercase))
            }) {
                return Self::Enum(
                    alternatives
                        .iter()
                        .map(|value| value.trim_matches('"').to_owned())
                        .collect(),
                );
            }
            return Self::OneOf(alternatives.into_iter().map(Self::parse).collect());
        }
        Self::parse_single(text)
    }

    fn parse_single(text: &str) -> Self {
        if let Some(length) = text
            .strip_prefix('[')
            .and_then(|tuple| tuple.strip_suffix(']'))
            .and_then(|tuple| tuple.split_once(';'))
        {
            return Self::List {
                item: Box::new(Self::parse(length.0)),
                length: length.1.trim().parse().ok(),
            };
        }
        let head = text
            .split(|c: char| c.is_whitespace() || "<[{(:;,".contains(c))
            .next()
            .unwrap_or_default();
        match head {
            "string" => Self::String,
            "bool" => Self::Bool,
            "u32" | "u64" | "i32" | "i64" | "integer" => Self::Integer,
            "f32" | "f64" | "number" => Self::Number,
            "null" => Self::Null,
            "vec2" => fixed_numbers(2),
            "vec3" => fixed_numbers(3),
            "quat" => fixed_numbers(4),
            "list" => {
                let close = text.rfind('>').unwrap_or(text.len());
                let item = text.get(5..close).unwrap_or_default();
                let length = text
                    .get(close + 1..)
                    .and_then(|tail| tail.trim_start().strip_prefix('['))
                    .and_then(|tail| tail.split_once(']'))
                    .and_then(|(length, _)| length.trim().parse().ok());
                Self::List {
                    item: Box::new(Self::parse(item)),
                    length,
                }
            }
            "object" => Self::Object(match (text.find('{'), text.rfind('}')) {
                (Some(open), Some(close)) if open < close => parse_fields(&text[open + 1..close]),
                _ => Vec::new(),
            }),
            // A plain command answers with no value.
            "command" | "no-op" if !text.contains(';') && !text.contains(',') => Self::Null,
            _ if text.ends_with("object") => Self::Object(Vec::new()),
            _ => Self::Described,
        }
    }

    /// The JSON Schema of this type.
    pub fn schema(&self) -> Value {
        match self {
            Self::Described => json!({}),
            Self::Null => json!({"type":"null"}),
            Self::Bool => json!({"type":"boolean"}),
            Self::Integer => json!({"type":"integer"}),
            Self::Number => json!({"type":"number"}),
            Self::String => json!({"type":"string"}),
            Self::Enum(values) => json!({"type":"string","enum":values}),
            Self::List { item, length } => {
                let mut schema = json!({"type":"array","items":item.schema()});
                if let Some(length) = length {
                    schema["minItems"] = json!(length);
                    schema["maxItems"] = json!(length);
                }
                schema
            }
            Self::Object(fields) => {
                let mut properties = Map::new();
                let mut required = Vec::new();
                for field in fields {
                    properties.insert(field.name.clone(), field.ty.schema());
                    if field.required {
                        required.push(field.name.as_str());
                    }
                }
                let mut schema = json!({"type":"object"});
                if !fields.is_empty() {
                    schema["properties"] = Value::Object(properties);
                    schema["required"] = json!(required);
                }
                schema
            }
            Self::OneOf(alternatives) => {
                json!({"anyOf":alternatives.iter().map(Self::schema).collect::<Vec<_>>()})
            }
        }
    }

    /// Whether `value` is of this type. Fields the type does not name are allowed:
    /// a type in the registry says what a value has, not all it may have.
    pub fn accepts(&self, value: &EditorHostValue) -> bool {
        match self {
            Self::Described => true,
            Self::Null => matches!(value, EditorHostValue::Null),
            Self::Bool => matches!(value, EditorHostValue::Bool(_)),
            // JSON has one kind of number, so `1.0` is a whole number too.
            Self::Integer => match value {
                EditorHostValue::I64(_) | EditorHostValue::U64(_) => true,
                EditorHostValue::F64(value) => value.fract() == 0.0,
                _ => false,
            },
            Self::Number => matches!(
                value,
                EditorHostValue::I64(_) | EditorHostValue::U64(_) | EditorHostValue::F64(_)
            ),
            Self::String => matches!(value, EditorHostValue::String(_)),
            Self::Enum(values) => {
                matches!(value, EditorHostValue::String(value) if values.contains(value))
            }
            Self::List { item, length } => match value {
                EditorHostValue::List(values) => {
                    length.is_none_or(|length| values.len() == length)
                        && values.iter().all(|value| item.accepts(value))
                }
                _ => false,
            },
            Self::Object(fields) => match value {
                EditorHostValue::Object(values) => {
                    fields.iter().all(|field| match values.get(&field.name) {
                        // Passing null for an optional field is leaving it out.
                        Some(EditorHostValue::Null) if !field.required => true,
                        Some(value) => field.ty.accepts(value),
                        None => !field.required,
                    })
                }
                _ => false,
            },
            Self::OneOf(alternatives) => alternatives.iter().any(|ty| ty.accepts(value)),
        }
    }
}
