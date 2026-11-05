//! Reading and writing effect documents across schema versions.
//!
//! A document with `schema = 2` is read strictly: an unknown key anywhere is
//! an error, so a typo cannot silently fall back to a default. A document with
//! no `schema` key is a version-1 effect (the original flat layout); it is
//! upgraded on load with [`migrate_v1`](super::migrate_v1), tolerantly, and
//! every lossy or behavior-changing step is reported as a warning. A newer
//! schema than this build understands is refused.
//!
//! Every effect is written back as the current schema.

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

/// The schema version this build reads strictly and always writes.
pub const CURRENT_SCHEMA: u32 = 2;

/// Why an effect document could not be read.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum EffectDecodeError {
    /// The document is not a table.
    NotATable,
    /// The `schema` key is not a whole number.
    InvalidSchema(String),
    /// The document is from a newer schema than this build understands.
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
                "particle effect schema {found} is newer than this engine understands (up to {CURRENT_SCHEMA})"
            ),
            Self::Malformed { schema, message } => {
                write!(f, "particle effect (schema {schema}): {message}")
            }
        }
    }
}

impl std::error::Error for EffectDecodeError {}

/// An effect read from a document, plus what reading it reported.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct DecodedEffect {
    /// The effect, in the current schema.
    pub effect: ParticleEffect,
    /// The schema the document was written in.
    pub source_schema: u32,
    /// Lossy or behavior-changing steps taken while upgrading an older
    /// document; empty for a current one.
    pub warnings: Vec<String>,
}

/// Read an effect document of any supported schema.
pub fn decode_effect(value: Value) -> Result<DecodedEffect, EffectDecodeError> {
    let Some(table) = value.as_table() else {
        return Err(EffectDecodeError::NotATable);
    };
    match table.get("schema") {
        None => super::migrate_v1::migrate(value),
        Some(Value::Integer(2)) => {
            let doc: EffectDocV2 =
                acacia_binary::from_value(value).map_err(|error| EffectDecodeError::Malformed {
                    schema: CURRENT_SCHEMA,
                    message: error.to_string(),
                })?;
            Ok(DecodedEffect {
                effect: doc.into(),
                source_schema: CURRENT_SCHEMA,
                warnings: Vec::new(),
            })
        }
        Some(Value::Integer(found)) if *found > i64::from(CURRENT_SCHEMA) => {
            Err(EffectDecodeError::UnsupportedSchema { found: *found })
        }
        Some(Value::Integer(found)) => Err(EffectDecodeError::Malformed {
            schema: CURRENT_SCHEMA,
            message: format!(
                "`schema = {found}` is not a schema; omit the key for a version-1 document"
            ),
        }),
        Some(other) => Err(EffectDecodeError::InvalidSchema(other.to_string())),
    }
}

impl TryFrom<Value> for ParticleEffect {
    type Error = EffectDecodeError;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        decode_effect(value).map(|decoded| decoded.effect)
    }
}

/// The strict schema-2 document.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EffectDocV2 {
    /// The `.acaciadata` envelope's asset type; read and dropped.
    #[serde(rename = "type", default)]
    _envelope: Option<String>,
    #[allow(dead_code)]
    schema: u32,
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

impl From<EffectDocV2> for ParticleEffect {
    fn from(doc: EffectDocV2) -> Self {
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
