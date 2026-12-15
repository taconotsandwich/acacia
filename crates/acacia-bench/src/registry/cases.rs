use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fmt,
    ops::{Deref, DerefMut},
};

#[derive(Debug)]
pub enum CasesError {
    PartialCasesPlaceholder,
    UnusedParameterMap,
    MissingParameterMap,
    ParameterIdsMismatch,
    SerializeParameters(serde_json::Error),
}

impl fmt::Display for CasesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PartialCasesPlaceholder => f.write_str("{cases} must occupy an entire workload argument"),
            Self::UnusedParameterMap => {
                f.write_str("case parameter map is unused; add an exact {cases} workload argument")
            }
            Self::MissingParameterMap => f.write_str("{cases} requires cases declared as a parameter map"),
            Self::ParameterIdsMismatch => f.write_str("case ids differ from their parameter map"),
            Self::SerializeParameters(error) => write!(f, "serialize workload case parameters: {error}"),
        }
    }
}

impl std::error::Error for CasesError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::SerializeParameters(error) => Some(error),
            Self::PartialCasesPlaceholder
            | Self::UnusedParameterMap
            | Self::MissingParameterMap
            | Self::ParameterIdsMismatch => None,
        }
    }
}

/// `cases` accepts an ID array or a table mapping IDs to arbitrary serializable
/// parameters. The table is encoded as one JSON argument wherever the workload
/// argv contains exactly `{cases}`; partial substitutions are rejected so argv
/// boundaries survive encoding. Omission produces an empty list, which target
/// validation rejects. IDs must be globally unique across targets.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cases {
    ids: Vec<String>,
    parameters: Option<BTreeMap<String, Value>>,
}

impl Cases {
    pub fn arguments(&self, arguments: &[String]) -> Result<Vec<String>, CasesError> {
        if arguments
            .iter()
            .any(|argument| argument != "{cases}" && argument.contains("{cases}"))
        {
            return Err(CasesError::PartialCasesPlaceholder);
        }
        let used = arguments.iter().any(|argument| argument == "{cases}");
        let encoded = match (&self.parameters, used) {
            (Some(parameters), true) => {
                self.validate_parameters()?;
                Some(serde_json::to_string(parameters).map_err(CasesError::SerializeParameters)?)
            }
            (Some(_), false) => {
                return Err(CasesError::UnusedParameterMap);
            }
            (None, true) => {
                return Err(CasesError::MissingParameterMap);
            }
            (None, false) => None,
        };
        Ok(arguments
            .iter()
            .map(|argument| {
                if argument == "{cases}" {
                    encoded.as_deref().unwrap_or_default().to_owned()
                } else {
                    argument.clone()
                }
            })
            .collect())
    }

    fn validate_parameters(&self) -> Result<(), CasesError> {
        if let Some(parameters) = &self.parameters
            && !parameters.keys().eq(self.ids.iter())
        {
            return Err(CasesError::ParameterIdsMismatch);
        }
        Ok(())
    }
}

impl From<Vec<String>> for Cases {
    fn from(ids: Vec<String>) -> Self {
        Self { ids, parameters: None }
    }
}

impl Deref for Cases {
    type Target = Vec<String>;

    fn deref(&self) -> &Self::Target {
        &self.ids
    }
}

impl DerefMut for Cases {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ids
    }
}

impl<'a> IntoIterator for &'a Cases {
    type Item = &'a String;
    type IntoIter = std::slice::Iter<'a, String>;

    fn into_iter(self) -> Self::IntoIter {
        self.ids.iter()
    }
}

impl Serialize for Cases {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.validate_parameters().map_err(serde::ser::Error::custom)?;
        match &self.parameters {
            Some(parameters) => parameters.serialize(serializer),
            None => self.ids.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Cases {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        /// The two accepted TOML shapes for a case declaration.
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Declaration {
            /// Explicit case IDs in execution order.
            Ids(Vec<String>),
            /// Case parameters keyed by ID, executed in sorted ID order.
            Parameters(BTreeMap<String, Value>),
        }
        Ok(match Declaration::deserialize(deserializer)? {
            Declaration::Ids(ids) => Self::from(ids),
            Declaration::Parameters(parameters) => Self {
                ids: parameters.keys().cloned().collect(),
                parameters: Some(parameters),
            },
        })
    }
}

#[cfg(test)]
#[path = "../tests/registry/cases.rs"]
mod tests;
