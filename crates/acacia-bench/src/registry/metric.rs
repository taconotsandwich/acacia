use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::SerializeStruct};
use std::{
    borrow::Cow,
    cmp::Ordering,
    collections::BTreeMap,
    fmt,
    hash::{Hash, Hasher},
};

#[derive(Clone)]
pub struct Metric {
    name: Cow<'static, str>,
    definition: Option<Box<MetricDefinition>>,
}

#[allow(non_upper_case_globals)]
impl Metric {
    pub const Instructions: Self = Self::named("instructions");
    pub const Bytes: Self = Self::named("bytes");
    pub const Count: Self = Self::named("count");

    const fn named(name: &'static str) -> Self {
        Self {
            name: Cow::Borrowed(name),
            definition: None,
        }
    }

    pub fn as_str(&self) -> &str {
        &self.name
    }

    pub fn resolve(&self, definitions: &MetricTable) -> Result<Self, String> {
        let definition = definitions
            .get(self)
            .ok_or_else(|| format!("unknown benchmark metric {self}"))?;
        definition
            .validate()
            .map_err(|error| format!("benchmark metric {self}: {error}"))?;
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
        self.definition()
            .is_some_and(|definition| definition.paired)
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
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Resolved {
            name: String,
            definition: MetricDefinition,
        }
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Value {
            Name(String),
            Resolved(Resolved),
        }
        match Value::deserialize(deserializer)? {
            Value::Name(name) => Ok(Self::from(name)),
            Value::Resolved(value) => {
                value
                    .definition
                    .validate()
                    .map_err(serde::de::Error::custom)?;
                Ok(Self {
                    name: Cow::Owned(value.name),
                    definition: Some(Box::new(value.definition)),
                })
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Lower,
    Higher,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Meaning {
    Instructions,
    Time,
    #[default]
    Counter,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MetricDefinition {
    pub unit: String,
    #[serde(default)]
    pub meaning: Meaning,
    #[serde(default = "one")]
    pub scale: f64,
    #[serde(default)]
    pub quiet: bool,
    #[serde(default)]
    pub paired: bool,
    pub noise: Option<f64>,
    #[serde(default = "one_repeat")]
    pub minimum_repeats: usize,
    #[serde(default)]
    pub counter_fields: Vec<String>,
    pub direction: Direction,
    pub relative_threshold: f64,
}

impl MetricDefinition {
    pub fn validate(&self) -> Result<(), String> {
        if self.unit.trim().is_empty() || self.unit.chars().any(char::is_control) {
            return Err("metric unit must be nonempty and contain no control characters".into());
        }
        if !self.relative_threshold.is_finite() || self.relative_threshold < 0.0 {
            return Err("metric relative_threshold must be finite and nonnegative".into());
        }
        if !self.scale.is_finite() || self.scale <= 0.0 {
            return Err("metric scale must be finite and positive".into());
        }
        if self.minimum_repeats == 0 || self.paired && self.minimum_repeats < 5 {
            return Err(
                "metric minimum_repeats must be positive and at least five when paired".into(),
            );
        }
        if self
            .noise
            .is_some_and(|noise| !noise.is_finite() || noise < 0.0)
        {
            return Err("metric noise must be finite and nonnegative".into());
        }
        if self.counter_fields.iter().any(|field| field.is_empty())
            || self
                .counter_fields
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != self.counter_fields.len()
        {
            return Err("metric counter_fields must be unique and nonempty".into());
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

pub type MetricTable = BTreeMap<Metric, MetricDefinition>;

#[cfg(test)]
#[path = "../tests/registry/metric.rs"]
mod tests;
