//! The closed vocabulary of environment requirements in verifier metadata.

use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StepNeedError {
    Unknown { need: String },
    Duplicate { need: String },
}

impl fmt::Display for StepNeedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown { need } => write!(f, "unknown need `{need}`"),
            Self::Duplicate { need } => write!(f, "need `{need}` is named twice"),
        }
    }
}

impl std::error::Error for StepNeedError {}

pub const TOOL_NEEDS: &[&str] = &[
    "dotnet",
    "cargo-deny",
    "cargo-hack",
    "cargo-llvm-cov",
    "cargo-machete",
    "cargo-mutants",
    "cargo-nextest",
    "kani",
    "mdbook",
    "miri",
    "node",
    "sccache",
    "chrome-for-testing",
];

pub const ENV_NEEDS: &[(&str, bool)] = &[
    ("ACACIA_VIDEO_SOAK_MEDIA", true),
    ("ACACIA_VIDEO_QUALIFICATION_HOST", false),
];

pub fn validate(needs: &[String]) -> Result<(), StepNeedError> {
    for (index, need) in needs.iter().enumerate() {
        if !TOOL_NEEDS.contains(&need.as_str()) && !ENV_NEEDS.iter().any(|(name, _)| need == &format!("env:{name}")) {
            return Err(StepNeedError::Unknown { need: need.clone() });
        }
        if needs[..index].contains(need) {
            return Err(StepNeedError::Duplicate { need: need.clone() });
        }
    }
    Ok(())
}

pub fn parse(value: Option<&String>) -> Result<Vec<String>, StepNeedError> {
    let needs: Vec<String> = value
        .map(|value| value.split(',').map(str::to_owned).collect())
        .unwrap_or_default();
    validate(&needs)?;
    Ok(needs)
}
