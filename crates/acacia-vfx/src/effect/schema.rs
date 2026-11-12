//! Reading and writing effect documents.
//!
//! A document must carry `schema = 1` and is read strictly: an unknown key
//! anywhere is an error, so a typo cannot silently fall back to a default. A
//! document without `schema`, or with any other version, is refused.
//!
//! Every effect is written with the current schema.

use std::fmt;

use acacia_binary::Value;
use serde::{Deserialize, Serialize};

use super::{
    EmissionConfig, EmitterShapeDesc, InitialValues, LifecycleConfig, ModifierDesc, ParticleEffect,
    RenderConfig, ShapeOptions, SubEmitterDesc,
};
use crate::budget::CullingConfig;
use crate::events::{CollisionConfig, EventConfig};
use crate::lod::LodConfig;
use crate::parameters::ParameterDecl;

/// The schema version this build reads and writes.
pub const CURRENT_SCHEMA: u32 = 1;

/// Why an effect document could not be read.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum EffectDecodeError {
    /// The document is not a table.
    NotATable,
    /// The `schema` key is not a whole number.
    InvalidSchema(String),
    /// The document declares a schema this build does not read.
    UnsupportedSchema {
        /// The version the document declares.
        found: i64,
    },
    /// The document does not match its schema.
    Malformed {
        /// The schema the document was read as.
        schema: u32,
        /// What did not match.
        message: String,
    },
}

impl fmt::Display for EffectDecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotATable => f.write_str("a particle effect document must be a table"),
            Self::InvalidSchema(found) => {
                write!(
                    f,
                    "particle effect `schema` must be a whole number, found {found}"
                )
            }
            Self::UnsupportedSchema { found } => write!(
                f,
                "particle effect: unsupported version {found}; expected {CURRENT_SCHEMA}"
            ),
            Self::Malformed { schema, message } => {
                write!(f, "particle effect (schema {schema}): {message}")
            }
        }
    }
}

impl std::error::Error for EffectDecodeError {}

/// Read an effect document.
pub fn decode_effect(value: Value) -> Result<ParticleEffect, EffectDecodeError> {
    let Some(table) = value.as_table() else {
        return Err(EffectDecodeError::NotATable);
    };
    match table.get("schema") {
        Some(Value::Integer(found)) if *found == i64::from(CURRENT_SCHEMA) => {}
        Some(Value::Integer(found)) => {
            return Err(EffectDecodeError::UnsupportedSchema { found: *found });
        }
        Some(other) => return Err(EffectDecodeError::InvalidSchema(other.to_string())),
        None => {
            return Err(EffectDecodeError::Malformed {
                schema: CURRENT_SCHEMA,
                message: "missing field `schema`".to_owned(),
            });
        }
    }
    let doc: EffectDoc =
        acacia_binary::from_value(value).map_err(|error| EffectDecodeError::Malformed {
            schema: CURRENT_SCHEMA,
            message: error.to_string(),
        })?;
    Ok(doc.into())
}

impl TryFrom<Value> for ParticleEffect {
    type Error = EffectDecodeError;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        decode_effect(value)
    }
}

/// The strict effect document.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EffectDoc {
    /// The `.acaciadata` envelope's asset type; read and dropped.
    #[serde(rename = "type", default)]
    _envelope: Option<String>,
    /// Checked by [`decode_effect`] before the document is read.
    #[serde(rename = "schema")]
    _schema: u32,
    #[serde(default)]
    parameters: Vec<ParameterDecl>,
    #[serde(default)]
    lifecycle: LifecycleConfig,
    #[serde(default)]
    emission: EmissionConfig,
    #[serde(default)]
    shape: EmitterShapeDesc,
    #[serde(default)]
    shape_options: ShapeOptions,
    #[serde(default)]
    initial: InitialValues,
    #[serde(default)]
    modifiers: Vec<ModifierDesc>,
    #[serde(default)]
    render: RenderConfig,
    #[serde(default)]
    collision: CollisionConfig,
    #[serde(default)]
    events: EventConfig,
    #[serde(default)]
    lod: Option<LodConfig>,
    #[serde(default)]
    culling: CullingConfig,
    #[serde(default)]
    sub_emitters: Vec<SubEmitterDesc>,
}

impl From<EffectDoc> for ParticleEffect {
    fn from(doc: EffectDoc) -> Self {
        Self {
            parameters: doc.parameters,
            lifecycle: doc.lifecycle,
            emission: doc.emission,
            shape: doc.shape,
            shape_options: doc.shape_options,
            initial: doc.initial,
            modifiers: doc.modifiers,
            render: doc.render,
            collision: doc.collision,
            events: doc.events,
            lod: doc.lod,
            culling: doc.culling,
            sub_emitters: doc.sub_emitters,
        }
    }
}

/// The document an effect writes: the current schema key, then every section.
#[derive(Serialize)]
struct EffectDocRef<'a> {
    schema: u32,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    parameters: &'a [ParameterDecl],
    lifecycle: &'a LifecycleConfig,
    emission: &'a EmissionConfig,
    shape: &'a EmitterShapeDesc,
    shape_options: &'a ShapeOptions,
    initial: &'a InitialValues,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    modifiers: &'a [ModifierDesc],
    render: &'a RenderConfig,
    collision: &'a CollisionConfig,
    events: &'a EventConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    lod: &'a Option<LodConfig>,
    culling: &'a CullingConfig,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    sub_emitters: &'a [SubEmitterDesc],
}

impl Serialize for ParticleEffect {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        EffectDocRef {
            schema: CURRENT_SCHEMA,
            parameters: &self.parameters,
            lifecycle: &self.lifecycle,
            emission: &self.emission,
            shape: &self.shape,
            shape_options: &self.shape_options,
            initial: &self.initial,
            modifiers: &self.modifiers,
            render: &self.render,
            collision: &self.collision,
            events: &self.events,
            lod: &self.lod,
            culling: &self.culling,
            sub_emitters: &self.sub_emitters,
        }
        .serialize(serializer)
    }
}
