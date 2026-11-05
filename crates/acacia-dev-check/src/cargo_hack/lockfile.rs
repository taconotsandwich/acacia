use std::{collections::BTreeMap, path::Path};

// Removing dev-dependencies necessarily prunes Cargo.lock. Permit only that
// pruning, never a different registry/git release or checksum in passing evidence.
pub(super) struct Lockfile {
    packages: BTreeMap<[String; 3], Option<String>>,
}

impl Lockfile {
    pub(super) fn read(root: &Path) -> Result<Self, String> {
        let path = root.join("Cargo.lock");
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        let value: toml::Value =
            toml::from_str(&text).map_err(|error| format!("parse {}: {error}", path.display()))?;
        let entries = value
            .get("package")
            .and_then(toml::Value::as_array)
            .ok_or_else(|| format!("{} has no locked packages", path.display()))?;
        let mut packages = BTreeMap::new();
        for entry in entries {
            let name = required(entry, "name")?;
            let version = required(entry, "version")?;
            let source = entry
                .get("source")
                .and_then(toml::Value::as_str)
                .unwrap_or("");
            let checksum = entry
                .get("checksum")
                .and_then(toml::Value::as_str)
                .map(str::to_owned);
            packages.insert(
                [name.to_owned(), version.to_owned(), source.to_owned()],
                checksum,
            );
        }
        Ok(Self { packages })
    }

    pub(super) fn require_subset_of(&self, original: &Self) -> Result<(), String> {
        for (identity, checksum) in &self.packages {
            if original.packages.get(identity) != Some(checksum) {
                return Err(format!(
                    "feature check changed locked dependency identity/checksum: {} {} {}; only dev-dependency pruning is allowed",
                    identity[0], identity[1], identity[2]
                ));
            }
        }
        Ok(())
    }
}

fn required<'a>(entry: &'a toml::Value, field: &str) -> Result<&'a str, String> {
    entry
        .get(field)
        .and_then(toml::Value::as_str)
        .ok_or_else(|| format!("locked package lacks {field}"))
}
