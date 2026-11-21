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
    pub const Nanoseconds: Self = Self::named("nanoseconds");
    pub const GpuNanoseconds: Self = Self::named("gpu-nanoseconds");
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

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MetricDefinition {
    pub unit: String,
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
        Ok(())
    }

    pub fn time(&self) -> bool {
        self.unit == "ns"
    }
}

pub type MetricTable = BTreeMap<Metric, MetricDefinition>;

#[cfg(test)]
#[path = "../tests/registry/metric.rs"]
mod tests;
