use std::fmt;
use std::path::Path;

use acacia_core::AssetId;
use acacia_loader::{BinaryCatalog, Catalog, TomlCatalog};

use crate::error::BuildError;

// ---------------------------------------------------------------------------
// ValidationError
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq, Eq)]
pub enum ValidationError {
    TypeMismatch {
        asset_id: AssetId,
        key: Option<String>,
        base_type: String,
        dlc_type: String,
    },
    UnsatisfiedDependency {
        asset_id: AssetId,
        key: Option<String>,
        missing_dep: AssetId,
    },
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ValidationError::TypeMismatch {
                asset_id,
                key,
                base_type,
                dlc_type,
            } => {
                let label = key
                    .as_deref()
                    .map(|k| format!(" (key: {k})"))
                    .unwrap_or_default();
                write!(
                    f,
                    "type mismatch for asset {asset_id}{label}: base has \"{base_type}\", DLC has \"{dlc_type}\""
                )
            }
            ValidationError::UnsatisfiedDependency {
                asset_id,
                key,
                missing_dep,
            } => {
                let label = key
                    .as_deref()
                    .map(|k| format!(" (key: {k})"))
                    .unwrap_or_default();
                write!(
                    f,
                    "unsatisfied dependency for asset {asset_id}{label}: depends on {missing_dep} which exists in neither base nor DLC"
                )
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Loading helpers
// ---------------------------------------------------------------------------

fn load_catalog(path: &Path) -> Result<Box<dyn Catalog>, BuildError> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");

    match ext {
        "toml" => {
            let content = std::fs::read_to_string(path)?;
            let catalog = TomlCatalog::from_toml(&content).map_err(|e| {
                BuildError::Other(format!("failed to parse catalog {}: {e}", path.display()))
            })?;
            Ok(Box::new(catalog))
        }
        "bin" => {
            let bytes = std::fs::read(path)?;
            let catalog = BinaryCatalog::from_bytes(&bytes)?;
            Ok(Box::new(catalog))
        }
        _ => Err(BuildError::Other(format!(
            "unsupported catalog format for {}: expected .toml or .bin",
            path.display()
        ))),
    }
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

pub fn validate_dlc(dlc_path: &Path, base_path: &Path) -> Result<Vec<ValidationError>, BuildError> {
    let base = load_catalog(base_path)?;
    let dlc = load_catalog(dlc_path)?;

    let mut errors = Vec::new();

    for entry in dlc.all_entries() {
        let first_key = entry.keys.first().cloned();

        // Check type mismatch: if this asset exists in the base, the types must agree.
        if let Some(base_entry) = base.resolve_id(entry.asset_id) {
            if base_entry.type_name != entry.type_name {
                errors.push(ValidationError::TypeMismatch {
                    asset_id: entry.asset_id,
                    key: first_key.clone(),
                    base_type: base_entry.type_name.clone(),
                    dlc_type: entry.type_name.clone(),
                });
            }
        }

        // Check all dependencies are satisfiable (exist in base or DLC).
        for &dep in &entry.dependencies {
            if dlc.resolve_id(dep).is_none() && base.resolve_id(dep).is_none() {
                errors.push(ValidationError::UnsatisfiedDependency {
                    asset_id: entry.asset_id,
                    key: first_key.clone(),
                    missing_dep: dep,
                });
            }
        }
    }

    Ok(errors)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/dlc/mod.rs"]
mod tests;
