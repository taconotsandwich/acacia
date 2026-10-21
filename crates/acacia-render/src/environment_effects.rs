use std::ops::{BitAnd, BitOr, Not};

use acacia_api_desc::{FieldDescriptor, FieldType};
use acacia_binary::Table;
use acacia_node::node_component::group_key;
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct EnvironmentEffects(u8);

impl EnvironmentEffects {
    pub const NONE: Self = Self(0);
    pub const SKY: Self = Self(1);
    pub const FOG: Self = Self(2);
    pub const CLOUDS: Self = Self(4);
    pub const WATER: Self = Self(8);
    pub const ALL: Self = Self(15);
    const FIELDS: [(&'static str, Self); 4] = [
        ("Sky", Self::SKY),
        ("Fog", Self::FOG),
        ("Clouds", Self::CLOUDS),
        ("Water", Self::WATER),
    ];

    pub const fn bits(self) -> u8 {
        self.0
    }

    pub const fn from_bits(bits: u8) -> Option<Self> {
        if bits & !Self::ALL.0 == 0 {
            Some(Self(bits))
        } else {
            None
        }
    }

    pub const fn contains(self, effects: Self) -> bool {
        self.0 & effects.0 == effects.0
    }
}

impl Default for EnvironmentEffects {
    fn default() -> Self {
        Self::ALL
    }
}

impl BitOr for EnvironmentEffects {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitAnd for EnvironmentEffects {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl Not for EnvironmentEffects {
    type Output = Self;

    fn not(self) -> Self {
        Self(self.0 ^ Self::ALL.0)
    }
}

impl From<EnvironmentEffects> for u8 {
    fn from(value: EnvironmentEffects) -> Self {
        value.bits()
    }
}

impl TryFrom<u8> for EnvironmentEffects {
    type Error = &'static str;

    fn try_from(bits: u8) -> Result<Self, Self::Error> {
        Self::from_bits(bits).ok_or("environment effects contain unknown bits")
    }
}

impl DescriptorFieldGroup for EnvironmentEffects {
    type Value = Self;

    fn group_fields(field: &str, _display: &str) -> Vec<FieldDescriptor> {
        Self::FIELDS
            .into_iter()
            .map(|(name, _)| {
                acacia_api_desc::field_descriptor!(
                    format!("{field}{name}"),
                    format!("{_display} {name}"),
                    FieldType::Bool,
                )
            })
            .collect()
    }

    fn encode_group(value: &Self, field: &str, table: &mut Table) {
        for (name, effect) in Self::FIELDS {
            table.insert(
                format!("{field}{name}"),
                value.contains(effect).encode_field(),
            );
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self, NodeError> {
        let mut effects = Self::NONE;
        for (name, effect) in Self::FIELDS {
            if group_key(component, &format!("{field}{name}"), table, true)? {
                effects = effects | effect;
            }
        }
        Ok(effects)
    }
}

#[cfg(test)]
#[path = "tests/environment_effects/mod.rs"]
mod tests;
