//! [`FloatCurve`], the asset holding one authored scalar curve that other
//! assets and node fields reference by id, and its saved document.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_core::{Asset, Resource};
use serde::de;
use serde::{Deserialize, Deserializer};

use crate::curve::{Curve, CurveKey};

/// The version of the saved document this build reads.
const SCHEMA: u32 = 0;

/// One authored scalar [`Curve`] that many assets and node fields share by
/// referencing it through an `AssetRef<FloatCurve>`, saved as an
/// `.acaciadata` file with `type = "acacia.curve.floatcurve"`.
///
/// The asset is immutable: a script loads it and samples its [`curve`](Self::curve).
#[derive(Clone, Debug, PartialEq)]
pub struct FloatCurve {
    curve: Curve<f32>,
}

impl Resource for FloatCurve {}

impl Asset for FloatCurve {
    const TYPE_NAME: &'static str = "acacia.curve.floatcurve";
}

impl FloatCurve {
    /// The curve the asset holds.
    pub fn curve(&self) -> &Curve<f32> {
        &self.curve
    }

    /// Read the saved document: its `type` names this asset, its `schema` is
    /// [`SCHEMA`], and its `curve` is the curve's own serde form. Any other
    /// key is refused.
    ///
    /// The curve must be one C# `Curve<float>` holds too, so the asset samples
    /// the same in both languages: its keys pass [`Curve::new`], and none
    /// has both an ease and a tangent, which a C# key cannot carry. A curve
    /// without keys is accepted and samples as zero.
    pub(crate) fn read<'de, D: Deserializer<'de>>(document: D) -> Result<Self, D::Error> {
        let Document {
            type_name,
            schema,
            curve,
        } = Document::deserialize(document)?;
        if type_name != Self::TYPE_NAME {
            return Err(de::Error::custom(format!(
                "a float curve document has type {}, found {type_name}",
                Self::TYPE_NAME
            )));
        }
        if schema != SCHEMA {
            return Err(de::Error::custom(format!(
                "float curve schema {schema} is not the schema this build reads, {SCHEMA}"
            )));
        }
        let keys: Vec<CurveKey<f32>> = curve.keys().collect();
        let eased_tangent =
            |key: &&CurveKey<f32>| key.ease.is_some() && (key.has_in_tangent() || key.has_out_tangent());
        if let Some(key) = keys.iter().find(eased_tangent) {
            return Err(de::Error::custom(format!(
                "float curve: the key at time {} has an ease and a tangent, and a key takes one or the other",
                key.time
            )));
        }
        let checked = Curve::new(keys, curve.interpolation())
            .map_err(|error| de::Error::custom(format!("float curve: {error}")))?;
        Ok(Self {
            curve: checked
                .with_pre_extrapolation(curve.pre_extrapolation())
                .with_post_extrapolation(curve.post_extrapolation()),
        })
    }
}

/// The saved document.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    #[serde(rename = "type")]
    type_name: String,
    schema: u32,
    curve: Curve<f32>,
}
