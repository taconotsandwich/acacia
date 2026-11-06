use std::any::{Any, TypeId};
use std::fmt;

use acacia_binary::{Table, Value};
use acacia_core::{Asset, Resource};

use crate::registry::{OverrideDecoders, ZoneOverride};

/// The document key that names the asset type, as in every `.acaciadata`
/// document.
const TYPE_KEY: &str = "type";
/// The document key that holds the overrides, keyed by type name.
const OVERRIDES_KEY: &str = "overrides";

type AnyOverride = Box<dyn Any + Send + Sync>;
#[cfg(any(feature = "authoring", test))]
type EncodeOverrideFn = fn(&(dyn Any + Send + Sync)) -> Result<Table, ZoneProfileError>;

enum Data {
    /// An override of a type this build registers.
    Typed {
        type_id: TypeId,
        value: AnyOverride,
        #[cfg(any(feature = "authoring", test))]
        encode: EncodeOverrideFn,
    },
    /// An override of a type this build does not register, kept as loaded so
    /// saving the profile does not drop it.
    #[cfg_attr(
        not(any(feature = "authoring", test)),
        expect(dead_code, reason = "only saving reads the table back")
    )]
    Unknown(Table),
}

pub(crate) struct Entry {
    type_name: String,
    data: Data,
}

impl Entry {
    pub(crate) fn typed<T: ZoneOverride>(value: T) -> Self {
        Self {
            type_name: T::TYPE_NAME.to_string(),
            data: Data::Typed {
                type_id: TypeId::of::<T>(),
                value: Box::new(value),
                #[cfg(any(feature = "authoring", test))]
                encode: encode_override::<T>,
            },
        }
    }

    #[cfg(any(feature = "authoring", test))]
    fn encode(&self) -> Result<Table, ZoneProfileError> {
        match &self.data {
            Data::Typed { value, encode, .. } => encode(value.as_ref()),
            Data::Unknown(table) => Ok(table.clone()),
        }
    }
}

#[cfg(any(feature = "authoring", test))]
fn encode_override<T: ZoneOverride>(
    value: &(dyn Any + Send + Sync),
) -> Result<Table, ZoneProfileError> {
    let value = value
        .downcast_ref::<T>()
        .expect("a typed entry holds the type it was made for");
    crate::registry::ZoneParameters::<T>::declared().encode(value)
}

/// Why a zone profile document could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneProfileError(String);

impl ZoneProfileError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    pub(crate) fn parameter<T: ZoneOverride>(name: &str, error: &str) -> Self {
        Self(format!(
            "override '{}' parameter '{name}': {error}",
            T::TYPE_NAME
        ))
    }
}

impl fmt::Display for ZoneProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ZoneProfileError {}

/// The overrides one zone applies: at most one value per override type.
///
/// A profile is a data asset. Its document is a `.acaciadata` table whose
/// `type` is [`ZoneProfile::TYPE_NAME`] and whose `overrides` table holds,
/// per override type name, a table of that override's parameters, each a
/// `{ overrides, value }` pair. `ZoneProfile::to_value` writes it, and the
/// registry's [`loader`](crate::ZoneOverrideRegistry::loader) reads it back.
#[derive(Default)]
pub struct ZoneProfile {
    entries: Vec<Entry>,
}

impl Resource for ZoneProfile {}

impl Asset for ZoneProfile {
    const TYPE_NAME: &'static str = "acacia.zone.zoneprofile";
}

impl ZoneProfile {
    pub fn new() -> Self {
        Self::default()
    }

    /// The profile with `value` added, replacing any value of the same type.
    pub fn with<T: ZoneOverride>(mut self, value: T) -> Self {
        self.insert(value);
        self
    }

    /// Add `value`, replacing any value of the same type.
    pub fn insert<T: ZoneOverride>(&mut self, value: T) {
        let entry = Entry::typed(value);
        match self
            .entries
            .iter_mut()
            .find(|existing| existing.type_name == entry.type_name)
        {
            Some(existing) => *existing = entry,
            None => self.entries.push(entry),
        }
    }

    /// The override of type `T`, if the profile has one.
    pub fn get<T: ZoneOverride>(&self) -> Option<&T> {
        let wanted = TypeId::of::<T>();
        self.entries.iter().find_map(|entry| match &entry.data {
            Data::Typed { type_id, value, .. } if *type_id == wanted => value.downcast_ref(),
            _ => None,
        })
    }

    /// The type names of the overrides in the profile, including those of
    /// types this build does not register.
    pub fn type_names(&self) -> impl Iterator<Item = &str> + '_ {
        self.entries.iter().map(|entry| entry.type_name.as_str())
    }

    /// The profile's document. Saving is part of the `authoring` feature.
    #[cfg(any(feature = "authoring", test))]
    pub fn to_value(&self) -> Result<Value, ZoneProfileError> {
        let mut overrides = Table::new();
        for entry in &self.entries {
            overrides.insert(entry.type_name.clone(), Value::Table(entry.encode()?));
        }
        let mut document = Table::new();
        document.insert(
            TYPE_KEY.to_string(),
            Value::String(Self::TYPE_NAME.to_string()),
        );
        document.insert(OVERRIDES_KEY.to_string(), Value::Table(overrides));
        Ok(Value::Table(document))
    }

    /// Read a profile document. Overrides of types `decoders` does not know
    /// are kept as they are.
    pub(crate) fn from_value(
        value: &Value,
        decoders: &OverrideDecoders,
    ) -> Result<Self, ZoneProfileError> {
        let document = value
            .as_table()
            .ok_or_else(|| ZoneProfileError::new("a zone profile must be a table"))?;
        if let Some(key) = document
            .keys()
            .find(|key| *key != TYPE_KEY && *key != OVERRIDES_KEY)
        {
            return Err(ZoneProfileError::new(format!(
                "a zone profile has an unknown key '{key}'"
            )));
        }
        match document.get(TYPE_KEY) {
            Some(Value::String(type_name)) if type_name == Self::TYPE_NAME => {}
            Some(other) => {
                return Err(ZoneProfileError::new(format!(
                    "a zone profile has type {other}, expected \"{}\"",
                    Self::TYPE_NAME
                )));
            }
            None => return Err(ZoneProfileError::new("a zone profile names no type")),
        }

        let mut profile = Self::new();
        let Some(overrides) = document.get(OVERRIDES_KEY) else {
            return Ok(profile);
        };
        let overrides = overrides
            .as_table()
            .ok_or_else(|| ZoneProfileError::new("a zone profile's overrides must be a table"))?;
        for (type_name, parameters) in overrides {
            let parameters = parameters.as_table().ok_or_else(|| {
                ZoneProfileError::new(format!("override '{type_name}' must be a table"))
            })?;
            let entry = match decoders.get(type_name) {
                Some(decode) => decode(parameters)?,
                None => Entry {
                    type_name: type_name.clone(),
                    data: Data::Unknown(parameters.clone()),
                },
            };
            profile.entries.push(entry);
        }
        Ok(profile)
    }
}

impl fmt::Debug for ZoneProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZoneProfile")
            .field("overrides", &self.type_names().collect::<Vec<_>>())
            .finish()
    }
}
