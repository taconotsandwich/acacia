use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use acacia_binary::{Table, Value};
use acacia_core::Asset;

use crate::{
    ZoneError, ZoneErrorCode, ZoneFieldBlock, ZoneFieldValue, ZoneProfile, ZoneSchema, ZoneType, ZoneValue,
    ZoneValueKind,
};

fn invalid(message: impl Into<String>) -> ZoneError {
    ZoneError::new(ZoneErrorCode::InvalidValue, message)
}

pub(crate) fn decode_document(bytes: &[u8]) -> Result<BTreeMap<String, Vec<Value>>, ZoneError> {
    let value = acacia_binary::binary_value::decode(bytes).map_err(|e| invalid(e.to_string()))?;
    let table = value
        .as_table()
        .ok_or_else(|| invalid("a zone profile must be a table"))?;
    check_keys(table, &["type", "overrides"])?;
    if table.get("type").and_then(Value::as_str) != Some(ZoneProfile::TYPE_NAME) {
        return Err(invalid("a zone profile must name type acacia.zone.zoneprofile"));
    }
    let mut raw = BTreeMap::new();
    if let Some(overrides) = table.get("overrides") {
        for block in overrides
            .as_array()
            .ok_or_else(|| invalid("overrides must be a flat list"))?
        {
            let block = block
                .as_table()
                .ok_or_else(|| invalid("a type block must be a table"))?;
            check_keys(block, &["type_name", "fields"])?;
            let name = block
                .get("type_name")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
                .ok_or_else(|| invalid("a type block must name its type"))?;
            let fields = block
                .get("fields")
                .and_then(Value::as_array)
                .ok_or_else(|| invalid("fields must be a flat list").context(name, None))?;
            validate_fields(fields).map_err(|e| e.context(name, None))?;
            if raw.insert(name.to_owned(), fields.clone()).is_some() {
                return Err(invalid("duplicate type block").context(name, None));
            }
        }
    }
    Ok(raw)
}

pub(crate) fn encode_document(raw: &BTreeMap<String, Vec<Value>>) -> Result<Vec<u8>, ZoneError> {
    let blocks = raw
        .iter()
        .map(|(name, fields)| {
            Value::Table(Table::from([
                ("type_name".into(), Value::String(name.clone())),
                ("fields".into(), Value::Array(fields.clone())),
            ]))
        })
        .collect();
    let document = Value::Table(Table::from([
        ("type".into(), Value::String(ZoneProfile::TYPE_NAME.into())),
        ("overrides".into(), Value::Array(blocks)),
    ]));
    acacia_binary::binary_value::encode(&document).map_err(|e| invalid(e.to_string()))
}

fn check_keys(table: &Table, allowed: &[&str]) -> Result<(), ZoneError> {
    if let Some(key) = table.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(invalid(format!("unknown key '{key}'")));
    }
    Ok(())
}

fn validate_fields(fields: &[Value]) -> Result<(), ZoneError> {
    let mut names = HashSet::new();
    for field in fields {
        let field = field.as_table().ok_or_else(|| invalid("a field must be a table"))?;
        check_keys(field, &["name", "overrides", "value"])?;
        let name = field
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("field needs a name"))?;
        if name.is_empty() || !names.insert(name) {
            return Err(invalid("empty or duplicate field name"));
        }
        if field.get("overrides").and_then(Value::as_bool).is_none() || !field.contains_key("value") {
            return Err(invalid("field needs overrides and value").context("", Some(name)));
        }
    }
    Ok(())
}

pub(crate) fn decode_fields(schema: Arc<ZoneSchema>, fields: &[Value]) -> Result<ZoneFieldBlock, ZoneError> {
    validate_fields(fields)?;
    let mut block = ZoneFieldBlock::defaults(schema.clone());
    for value in fields {
        let field = value.as_table().expect("field validated");
        let name = field["name"].as_str().expect("field name validated");
        let index = schema.fields.iter().position(|f| f.name == name).ok_or_else(|| {
            ZoneError::new(ZoneErrorCode::UnknownField, "unknown field").context(&schema.type_name, Some(name))
        })?;
        let value = decode_value(schema.fields[index].value_kind, field["value"].clone())
            .map_err(|e| e.context(&schema.type_name, Some(name)))?;
        block.set(
            name,
            ZoneValue {
                overrides: field["overrides"].as_bool().expect("flag validated"),
                value,
            },
        )?;
    }
    Ok(block)
}

fn decode_value(kind: ZoneValueKind, value: Value) -> Result<ZoneFieldValue, ZoneError> {
    macro_rules! decode {
        ($ty:ty, $variant:ident) => {
            acacia_binary::from_value::<$ty>(value)
                .map(ZoneFieldValue::$variant)
                .map_err(|e| invalid(e.to_string()))
        };
    }
    match kind {
        ZoneValueKind::Bool => decode!(bool, Bool),
        ZoneValueKind::I32 => decode!(i32, I32),
        ZoneValueKind::U32 => decode!(u32, U32),
        ZoneValueKind::F32 => decode!(f32, F32),
        ZoneValueKind::Vec2 => decode!(glam::Vec2, Vec2),
        ZoneValueKind::Vec3 => decode!(glam::Vec3, Vec3),
        ZoneValueKind::Vec4 => decode!(glam::Vec4, Vec4),
        ZoneValueKind::Color => decode!(acacia_core::Color, Color),
        ZoneValueKind::Enum => decode!(i32, Enum),
        ZoneValueKind::AssetReference => decode!(acacia_core::AssetId, AssetReference),
        ZoneValueKind::NameReference => decode!(String, NameReference),
    }
}

pub(crate) fn encode_fields(block: &ZoneFieldBlock) -> Result<Vec<Value>, ZoneError> {
    block
        .schema
        .fields
        .iter()
        .zip(&block.values)
        .map(|(field, value)| {
            let value_data = match &value.value {
                ZoneFieldValue::Bool(v) => acacia_binary::to_value(v),
                ZoneFieldValue::I32(v) | ZoneFieldValue::Enum(v) => acacia_binary::to_value(v),
                ZoneFieldValue::U32(v) => acacia_binary::to_value(v),
                ZoneFieldValue::F32(v) => acacia_binary::to_value(v),
                ZoneFieldValue::Vec2(v) => acacia_binary::to_value(v),
                ZoneFieldValue::Vec3(v) => acacia_binary::to_value(v),
                ZoneFieldValue::Vec4(v) => acacia_binary::to_value(v),
                ZoneFieldValue::Color(v) => acacia_binary::to_value(v),
                ZoneFieldValue::AssetReference(v) => acacia_binary::to_value(v),
                ZoneFieldValue::NameReference(v) => acacia_binary::to_value(v),
            }
            .map_err(|e| invalid(e.to_string()).context(&block.schema.type_name, Some(&field.name)))?;
            Ok(Value::Table(Table::from([
                ("name".into(), Value::String(field.name.clone())),
                ("overrides".into(), Value::Boolean(value.overrides)),
                ("value".into(), value_data),
            ])))
        })
        .collect()
}

impl TryFrom<&ZoneFieldBlock> for Vec<u8> {
    type Error = ZoneError;
    fn try_from(block: &ZoneFieldBlock) -> Result<Self, Self::Error> {
        acacia_binary::binary_value::encode(&Value::Array(encode_fields(block)?)).map_err(|e| invalid(e.to_string()))
    }
}

impl TryFrom<(&ZoneType<ZoneFieldBlock>, &[u8])> for ZoneFieldBlock {
    type Error = ZoneError;
    fn try_from((binding, bytes): (&ZoneType<ZoneFieldBlock>, &[u8])) -> Result<Self, Self::Error> {
        let value = acacia_binary::binary_value::decode(bytes).map_err(|e| invalid(e.to_string()))?;
        let fields = value
            .as_array()
            .ok_or_else(|| invalid("field block must be a flat list"))?;
        binding.checked_slot()?;
        decode_fields(binding.schema_arc().clone(), fields)
    }
}
