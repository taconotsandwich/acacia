// ---------------------------------------------------------------------------
// Colors
// ---------------------------------------------------------------------------

/// A color an effect authors: linear RGBA. It is sampled and stored like a
/// [`ParticleValue`](crate::ParticleValue).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ParticleColor {
    /// The same color everywhere.
    Constant(Vec4),
    /// A random color between two colors.
    Range {
        /// One end of the range.
        min: Vec4,
        /// The other end of the range.
        max: Vec4,
        /// One blend for all channels (a hue between the two) or one per
        /// channel.
        random: RandomMode,
    },
    /// A gradient sampled at `x`.
    Gradient {
        /// The gradient.
        gradient: Gradient<Vec4>,
    },
    /// A random blend between two gradients sampled at `x`.
    TwoGradients {
        /// One bounding gradient.
        min: Gradient<Vec4>,
        /// The other bounding gradient.
        max: Gradient<Vec4>,
    },
    /// A color picked at a random point along a gradient (ignores `x`).
    RandomColor {
        /// The gradient to pick from.
        gradient: Gradient<Vec4>,
    },
    /// The current value of a declared `Color` parameter, scaled by
    /// `intensity` (RGB only; alpha is kept).
    Binding {
        /// The parameter name.
        parameter: String,
        /// Scale applied to the RGB channels.
        intensity: f32,
    },
    /// Reserved for a future expression graph; rejected by the validator.
    Expression {
        /// The expression source.
        source: String,
    },
}

impl Default for ParticleColor {
    fn default() -> Self {
        Self::Constant(Vec4::ONE)
    }
}

impl From<Vec4> for ParticleColor {
    fn from(color: Vec4) -> Self {
        Self::Constant(color)
    }
}

impl ParticleColor {
    /// A constant color.
    pub fn constant(color: Vec4) -> Self {
        Self::Constant(color)
    }

    /// A gradient.
    pub fn gradient(gradient: Gradient<Vec4>) -> Self {
        Self::Gradient { gradient }
    }

    /// The color when it is a constant.
    pub fn as_constant(&self) -> Option<Vec4> {
        match self {
            Self::Constant(color) => Some(*color),
            _ => None,
        }
    }

    /// The parameter this color binds to, if any.
    pub fn parameter(&self) -> Option<&str> {
        match self {
            Self::Binding { parameter, .. } => Some(parameter),
            _ => None,
        }
    }

    /// Every number this color is authored with, for finiteness checks.
    pub(crate) fn authored_numbers(&self) -> Vec<f32> {
        let gradient = |g: &Gradient<Vec4>| -> Vec<f32> {
            g.keys()
                .iter()
                .flat_map(|key| key.value.to_array())
                .collect()
        };
        match self {
            Self::Constant(color) => color.to_array().to_vec(),
            Self::Range { min, max, .. } => [min.to_array(), max.to_array()].concat(),
            Self::Gradient { gradient: g } | Self::RandomColor { gradient: g } => gradient(g),
            Self::TwoGradients { min, max } => [gradient(min), gradient(max)].concat(),
            Self::Binding { intensity, .. } => vec![*intensity],
            Self::Expression { .. } => Vec::new(),
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "mode", deny_unknown_fields)]
enum TaggedColor {
    Constant {
        value: Vec4,
    },
    Range {
        min: Vec4,
        max: Vec4,
        #[serde(default)]
        random: RandomMode,
    },
    Gradient {
        gradient: Gradient<Vec4>,
    },
    TwoGradients {
        min: Gradient<Vec4>,
        max: Gradient<Vec4>,
    },
    RandomColor {
        gradient: Gradient<Vec4>,
    },
    Binding {
        parameter: String,
        #[serde(default = "one")]
        intensity: f32,
    },
    Expression {
        source: String,
    },
}

impl From<TaggedColor> for ParticleColor {
    fn from(tagged: TaggedColor) -> Self {
        match tagged {
            TaggedColor::Constant { value } => Self::Constant(value),
            TaggedColor::Range { min, max, random } => Self::Range { min, max, random },
            TaggedColor::Gradient { gradient } => Self::Gradient { gradient },
            TaggedColor::TwoGradients { min, max } => Self::TwoGradients { min, max },
            TaggedColor::RandomColor { gradient } => Self::RandomColor { gradient },
            TaggedColor::Binding {
                parameter,
                intensity,
            } => Self::Binding {
                parameter,
                intensity,
            },
            TaggedColor::Expression { source } => Self::Expression { source },
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "mode")]
enum TaggedColorRef<'a> {
    Range {
        min: &'a Vec4,
        max: &'a Vec4,
        #[serde(skip_serializing_if = "is_uniform")]
        random: &'a RandomMode,
    },
    Gradient {
        gradient: &'a Gradient<Vec4>,
    },
    TwoGradients {
        min: &'a Gradient<Vec4>,
        max: &'a Gradient<Vec4>,
    },
    RandomColor {
        gradient: &'a Gradient<Vec4>,
    },
    Binding {
        parameter: &'a str,
        #[serde(skip_serializing_if = "is_one")]
        intensity: &'a f32,
    },
    Expression {
        source: &'a str,
    },
}

impl Serialize for ParticleColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let tagged = match self {
            Self::Constant(color) => return color.serialize(serializer),
            Self::Range { min, max, random } => TaggedColorRef::Range { min, max, random },
            Self::Gradient { gradient } => TaggedColorRef::Gradient { gradient },
            Self::TwoGradients { min, max } => TaggedColorRef::TwoGradients { min, max },
            Self::RandomColor { gradient } => TaggedColorRef::RandomColor { gradient },
            Self::Binding {
                parameter,
                intensity,
            } => TaggedColorRef::Binding {
                parameter,
                intensity,
            },
            Self::Expression { source } => TaggedColorRef::Expression { source },
        };
        tagged.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ParticleColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(BareOrTagged::<Vec4, TaggedColor, Self>::new(
            "a constant RGBA array or a table with a `mode` key",
        ))
    }
}
