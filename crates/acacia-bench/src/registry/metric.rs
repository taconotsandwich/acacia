use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::SerializeStruct};
use std::{
    borrow::Cow,
    cmp::Ordering,
    collections::BTreeMap,
    fmt,
    hash::{Hash, Hasher},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MetricError {
    UnknownMetric { metric: String },
    InvalidNamedMetric { metric: String, source: Box<MetricError> },
    InvalidUnit,
    InvalidRelativeThreshold,
    InvalidScale,
    InvalidMinimumRepeats,
    InvalidNoise,
    InvalidCounterFields,
}

impl fmt::Display for MetricError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownMetric { metric } => write!(f, "unknown benchmark metric {metric}"),
            Self::InvalidNamedMetric { metric, source } => write!(f, "benchmark metric {metric}: {source}"),
            Self::InvalidUnit => f.write_str("metric unit must be nonempty and contain no control characters"),
            Self::InvalidRelativeThreshold => f.write_str("metric relative_threshold must be finite and nonnegative"),
            Self::InvalidScale => f.write_str("metric scale must be finite and positive"),
            Self::InvalidMinimumRepeats => {
                f.write_str("metric minimum_repeats must be positive and at least five when paired")
            }
            Self::InvalidNoise => f.write_str("metric noise must be finite and nonnegative"),
            Self::InvalidCounterFields => f.write_str("metric counter_fields must be unique and nonempty"),
        }
    }
}

impl std::error::Error for MetricError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidNamedMetric { source, .. } => Some(source.as_ref()),
            Self::UnknownMetric { .. }
            | Self::InvalidUnit
            | Self::InvalidRelativeThreshold
            | Self::InvalidScale
            | Self::InvalidMinimumRepeats
            | Self::InvalidNoise
            | Self::InvalidCounterFields => None,
        }
    }
}

/// A metric ID from the top-level `metrics` table; target defaults use
/// `instructions`. Registry references are resolved against that table, while
/// persisted samples also carry a definition to preserve the original policy.
#[derive(Clone)]
pub struct Metric {
    name: Cow<'static, str>,
    definition: Option<Box<MetricDefinition>>,
}

#[allow(non_upper_case_globals)]
impl Metric {
    pub const Instructions: Self = Self::named("instructions");

    const fn named(name: &'static str) -> Self {
        Self {
            name: Cow::Borrowed(name),
            definition: None,
        }
    }

    pub fn as_str(&self) -> &str {
        &self.name
    }

    pub fn resolve(&self, definitions: &MetricTable) -> Result<Self, MetricError> {
        let definition = definitions.get(self).ok_or_else(|| MetricError::UnknownMetric {
            metric: self.as_str().to_owned(),
        })?;
        definition
            .validate()
            .map_err(|source| MetricError::InvalidNamedMetric {
                metric: self.as_str().to_owned(),
                source: Box::new(source),
            })?;
        Ok(Self {
            name: self.name.clone(),
            definition: Some(Box::new(definition.clone())),
        })
    }

    pub fn definition(&self) -> Option<&MetricDefinition> {
        self.definition.as_deref()
    }

    pub fn threshold(&self) -> f64 {
        self.definition()
            .map_or(f64::NAN, |definition| definition.relative_threshold)
    }

    pub fn time(&self) -> bool {
        self.definition().is_some_and(MetricDefinition::time)
    }

    pub fn instructions(&self) -> bool {
        self.definition()
            .is_some_and(|definition| definition.meaning == Meaning::Instructions)
    }

    pub fn paired(&self) -> bool {
        self.definition().is_some_and(|definition| definition.paired)
    }

    pub fn quiet(&self) -> bool {
        self.definition().is_some_and(|definition| definition.quiet)
    }

    pub fn scale(&self) -> f64 {
        self.definition().map_or(1.0, |definition| definition.scale)
    }

    pub fn unit(&self) -> Option<&str> {
        self.definition().map(|definition| definition.unit.as_str())
    }

    pub fn direction(&self) -> Option<Direction> {
        self.definition().map(|definition| definition.direction)
    }
}

impl PartialEq for Metric {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for Metric {}

impl PartialOrd for Metric {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Metric {
    fn cmp(&self, other: &Self) -> Ordering {
        self.name.cmp(&other.name)
    }
}

impl Hash for Metric {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.name.hash(state);
    }
}

impl Default for Metric {
    fn default() -> Self {
        Self::Instructions
    }
}

impl From<String> for Metric {
    fn from(id: String) -> Self {
        Self {
            name: Cow::Owned(id),
            definition: None,
        }
    }
}

impl From<&str> for Metric {
    fn from(id: &str) -> Self {
        Self::from(id.to_owned())
    }
}

impl fmt::Display for Metric {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl fmt::Debug for Metric {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

impl Serialize for Metric {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if let Some(definition) = self.definition() {
            let mut value = serializer.serialize_struct("Metric", 2)?;
            value.serialize_field("name", self.as_str())?;
            value.serialize_field("definition", definition)?;
            value.end()
        } else {
            serializer.serialize_str(self.as_str())
        }
    }
}

impl<'de> Deserialize<'de> for Metric {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        /// Self-contained metric form used by persisted samples.
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Resolved {
            /// Required metric ID; registry loading still resolves it from the table.
            name: String,
            /// Required original policy, validated before accepting stored samples.
            definition: MetricDefinition,
        }
        /// String references and self-contained stored definitions share a reader.
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Value {
            /// An ID resolved by the registry before use.
            Name(String),
            /// A persisted ID and its policy at measurement time.
            Resolved(Resolved),
        }
        match Value::deserialize(deserializer)? {
            Value::Name(name) => Ok(Self::from(name)),
            Value::Resolved(value) => {
                value.definition.validate().map_err(serde::de::Error::custom)?;
                Ok(Self {
                    name: Cow::Owned(value.name),
                    definition: Some(Box::new(value.definition)),
                })
            }
        }
    }
}

/// Required regression direction, serialized as `lower` or `higher`.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// `lower`: an increase beyond the relative threshold is a regression.
    Lower,
    /// `higher`: a decrease beyond the relative threshold is a regression.
    Higher,
}

/// Measurement category, independent of the metric ID or display unit.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Meaning {
    /// `instructions`: fixed-work instruction counts, collected under Callgrind.
    Instructions,
    /// `time`: durations whose observations are reduced within each repeat.
    Time,
    /// `counter` (default): quantities such as bytes or allocations.
    #[default]
    Counter,
}

/// Policy for a named metric. Numeric observations are divided by `scale`
/// before comparison; absolute bounds therefore use this definition's units.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MetricDefinition {
    /// Required nonblank unit label without control characters, such as `ns`.
    pub unit: String,
    /// `instructions`, `time` or `counter` (default); controls collection semantics.
    #[serde(default)]
    pub meaning: Meaning,
    /// Finite positive raw units per displayed unit; default `1.0`.
    #[serde(default = "one")]
    pub scale: f64,
    /// Require quiet qualification for relative comparisons; default `false`.
    /// Absolute bounds remain enforceable when qualification fails.
    #[serde(default)]
    pub quiet: bool,
    /// Compare freshly paired reference/candidate repeats with 95% confidence
    /// bounds instead of medians; default `false`.
    #[serde(default)]
    pub paired: bool,
    /// Optional finite nonnegative noise fraction (for example `0.05` = 5%).
    /// Limits confidence half-width when paired, deviation from median otherwise;
    /// omission disables the noise limit.
    pub noise: Option<f64>,
    /// Independent repeats required for paired comparison; default `1`.
    /// Must be positive, and at least `5` when `paired = true`.
    #[serde(default = "one_repeat")]
    pub minimum_repeats: usize,
    /// Counter stdout field names emitted as separate `cargo-counter` measurements;
    /// empty by default. Names must be nonempty, unique here and not shared
    /// with another metric.
    #[serde(default)]
    pub counter_fields: Vec<String>,
    /// Required `lower` or `higher` regression direction.
    pub direction: Direction,
    /// Required finite nonnegative allowed relative change; `0.05` means 5%.
    pub relative_threshold: f64,
}

impl MetricDefinition {
    pub fn validate(&self) -> Result<(), MetricError> {
        if self.unit.trim().is_empty() || self.unit.chars().any(char::is_control) {
            return Err(MetricError::InvalidUnit);
        }
        if !self.relative_threshold.is_finite() || self.relative_threshold < 0.0 {
            return Err(MetricError::InvalidRelativeThreshold);
        }
        if !self.scale.is_finite() || self.scale <= 0.0 {
            return Err(MetricError::InvalidScale);
        }
        if self.minimum_repeats == 0 || self.paired && self.minimum_repeats < 5 {
            return Err(MetricError::InvalidMinimumRepeats);
        }
        if self.noise.is_some_and(|noise| !noise.is_finite() || noise < 0.0) {
            return Err(MetricError::InvalidNoise);
        }
        if self.counter_fields.iter().any(|field| field.is_empty())
            || self
                .counter_fields
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != self.counter_fields.len()
        {
            return Err(MetricError::InvalidCounterFields);
        }
        Ok(())
    }

    pub fn time(&self) -> bool {
        self.meaning == Meaning::Time
    }
}

fn one() -> f64 {
    1.0
}
fn one_repeat() -> usize {
    1
}

impl Default for MetricDefinition {
    fn default() -> Self {
        Self {
            unit: String::new(),
            meaning: Meaning::Counter,
            scale: 1.0,
            quiet: false,
            paired: false,
            noise: None,
            minimum_repeats: 1,
            counter_fields: Vec::new(),
            direction: Direction::Lower,
            relative_threshold: 0.0,
        }
    }
}

/// Named policies; metric IDs use the registry ID grammar.
pub type MetricTable = BTreeMap<Metric, MetricDefinition>;

#[cfg(test)]
#[path = "../tests/registry/metric.rs"]
mod tests;
