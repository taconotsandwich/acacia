use serde::{Deserialize, Serialize};

use crate::error::PkgError;

pub const LOCKFILE_V1: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Lockfile {
    pub version: u32,
    #[serde(rename = "package", default)]
    pub packages: Vec<LockfileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LockfileEntry {
    pub name: String,
    pub version: String,
    pub source: String,
    pub commit: String,
    #[serde(default)]
    pub dependencies: Vec<String>,
}

impl Lockfile {
    pub fn new() -> Self {
        Self {
            version: LOCKFILE_V1,
            packages: Vec::new(),
        }
    }

    pub fn from_toml(s: &str) -> Result<Self, PkgError> {
        let lockfile: Self =
            toml::from_str(s).map_err(|e| PkgError::LockfileParseError(e.to_string()))?;
        lockfile.require_v1()?;
        Ok(lockfile)
    }

    pub fn to_toml(&self) -> Result<String, PkgError> {
        self.require_v1()?;
        let mut lockfile = self.clone();
        lockfile.packages.sort_by(|a, b| a.name.cmp(&b.name));
        for entry in &mut lockfile.packages {
            entry.dependencies.sort();
        }
        toml::to_string(&lockfile).map_err(|e| PkgError::LockfileParseError(e.to_string()))
    }

    pub fn find(&self, name: &str) -> Option<&LockfileEntry> {
        self.packages.iter().find(|e| e.name == name)
    }

    pub fn remove(&mut self, name: &str) {
        self.packages.retain(|e| e.name != name);
    }

    fn require_v1(&self) -> Result<(), PkgError> {
        if self.version == LOCKFILE_V1 {
            return Ok(());
        }
        Err(PkgError::LockfileParseError(format!(
            "lockfile version {} is unsupported; expected v1",
            self.version
        )))
    }
}

impl Default for Lockfile {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three_package_fixture() -> Lockfile {
        Lockfile {
            version: LOCKFILE_V1,
            packages: vec![
                LockfileEntry {
                    name: "pixel-fx".into(),
                    version: "0.3.1".into(),
                    source: "git+https://github.com/studio-acacia/pixel-fx?tag=v0.3.1".into(),
                    commit: "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0".into(),
                    dependencies: vec!["shader-utils".into()],
                },
                LockfileEntry {
                    name: "shader-utils".into(),
                    version: "1.0.0".into(),
                    source: "git+https://github.com/studio-acacia/shader-utils?tag=v1.0.0".into(),
                    commit: "b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0c1".into(),
                    dependencies: vec![],
                },
                LockfileEntry {
                    name: "ui-toolkit".into(),
                    version: "2.1.0".into(),
                    source: "git+git@github.com:studio-acacia/ui-toolkit.git?branch=main".into(),
                    commit: "c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0c1d2".into(),
                    dependencies: vec![],
                },
            ],
        }
    }

    #[test]
    fn round_trip() {
        let lockfile = three_package_fixture();
        let toml_str = lockfile.to_toml().unwrap();
        let parsed = Lockfile::from_toml(&toml_str).unwrap();
        assert_eq!(parsed.version, lockfile.version);
        assert_eq!(parsed.packages.len(), lockfile.packages.len());
        for (a, b) in parsed.packages.iter().zip(lockfile.packages.iter()) {
            assert_eq!(a.name, b.name);
            assert_eq!(a.version, b.version);
            assert_eq!(a.source, b.source);
            assert_eq!(a.commit, b.commit);
        }
    }

    #[test]
    fn snapshot_canonical() {
        let lockfile = three_package_fixture();
        let toml_str = lockfile.to_toml().unwrap();
        insta::assert_snapshot!("lockfile_canonical", toml_str);
    }

    #[test]
    fn sorted_by_name() {
        let mut lockfile = Lockfile::new();
        lockfile.packages.push(LockfileEntry {
            name: "zeta".into(),
            version: "1.0.0".into(),
            source: "git+https://example.com/zeta?tag=v1.0.0".into(),
            commit: "aaa".into(),
            dependencies: vec![],
        });
        lockfile.packages.push(LockfileEntry {
            name: "alpha".into(),
            version: "1.0.0".into(),
            source: "git+https://example.com/alpha?tag=v1.0.0".into(),
            commit: "bbb".into(),
            dependencies: vec![],
        });
        let toml_str = lockfile.to_toml().unwrap();
        let alpha_pos = toml_str.find("alpha").unwrap();
        let zeta_pos = toml_str.find("zeta").unwrap();
        assert!(alpha_pos < zeta_pos, "entries should be sorted by name");
    }

    #[test]
    fn find_and_remove() {
        let mut lockfile = three_package_fixture();
        assert!(lockfile.find("pixel-fx").is_some());
        lockfile.remove("pixel-fx");
        assert!(lockfile.find("pixel-fx").is_none());
        assert_eq!(lockfile.packages.len(), 2);
    }

    #[test]
    fn rejects_unsupported_lockfile_versions() {
        let input = format!("version = {}\n", u32::MAX);
        let error = Lockfile::from_toml(&input).unwrap_err();
        assert!(error.to_string().contains("expected v1"));

        let mut lockfile = Lockfile::new();
        lockfile.version = u32::MAX;
        let error = lockfile.to_toml().unwrap_err();
        assert!(error.to_string().contains("expected v1"));
    }

    #[test]
    fn v1_shape_rejects_unknown_fields() {
        assert!(Lockfile::from_toml("version = 1\n").is_ok());
        assert!(Lockfile::from_toml("version = 1\nunexpected = true\n").is_err());

        let entry_with_unknown_field = r#"
version = 1

[[package]]
name = "pixel-fx"
version = "0.3.1"
source = "git+https://github.com/studio-acacia/pixel-fx?tag=v0.3.1"
commit = "a1b2c3"
unexpected = true
"#;
        assert!(Lockfile::from_toml(entry_with_unknown_field).is_err());
    }

    #[test]
    fn parse_from_spec_example() {
        let toml_str = r#"
# packages.lock -- generated by `acacia pkg install`. Do not edit manually.
version = 1

[[package]]
name = "pixel-fx"
version = "0.3.1"
source = "git+https://github.com/studio-acacia/pixel-fx?tag=v0.3.1"
commit = "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0"
dependencies = ["shader-utils"]

[[package]]
name = "shader-utils"
version = "1.0.0"
source = "git+https://github.com/studio-acacia/shader-utils?tag=v1.0.0"
commit = "b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0c1"
dependencies = []

[[package]]
name = "ui-toolkit"
version = "2.1.0"
source = "git+git@github.com:studio-acacia/ui-toolkit.git?branch=main"
commit = "c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0c1d2"
dependencies = []
"#;
        let lockfile = Lockfile::from_toml(toml_str).unwrap();
        assert_eq!(lockfile.version, 1);
        assert_eq!(lockfile.packages.len(), 3);
        assert_eq!(lockfile.packages[0].name, "pixel-fx");
        assert_eq!(lockfile.packages[0].dependencies, vec!["shader-utils"]);
    }
}
