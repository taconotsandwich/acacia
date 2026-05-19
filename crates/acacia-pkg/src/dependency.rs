use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum PackageDependency {
    GitTag { git: String, tag: String },
    GitBranch { git: String, branch: String },
    GitRev { git: String, rev: String },
    Path { path: PathBuf },
    Registry { version: String },
}

impl PackageDependency {
    pub fn source_display(&self) -> String {
        match self {
            PackageDependency::GitTag { git, tag } => format!("git+{git}?tag={tag}"),
            PackageDependency::GitBranch { git, branch } => format!("git+{git}?branch={branch}"),
            PackageDependency::GitRev { git, rev } => format!("git+{git}?rev={rev}"),
            PackageDependency::Path { path } => format!("path {}", path.display()),
            PackageDependency::Registry { version } => format!("registry {version}"),
        }
    }

    pub fn git_url(&self) -> Option<&str> {
        match self {
            PackageDependency::GitTag { git, .. }
            | PackageDependency::GitBranch { git, .. }
            | PackageDependency::GitRev { git, .. } => Some(git),
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for PackageDependency {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let table: HashMap<String, toml::Value> = HashMap::deserialize(deserializer)?;

        if let Some(path_val) = table.get("path") {
            let path = path_val
                .as_str()
                .ok_or_else(|| serde::de::Error::custom("`path` must be a string"))?;
            return Ok(PackageDependency::Path {
                path: PathBuf::from(path),
            });
        }

        if let Some(toml::Value::Boolean(true)) = table.get("registry") {
            let version = table
                .get("version")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    serde::de::Error::custom("registry dependency requires `version` field")
                })?;
            return Ok(PackageDependency::Registry {
                version: version.to_string(),
            });
        }

        if let Some(git_val) = table.get("git") {
            let git = git_val
                .as_str()
                .ok_or_else(|| serde::de::Error::custom("`git` must be a string"))?
                .to_string();

            if let Some(tag_val) = table.get("tag") {
                let tag = tag_val
                    .as_str()
                    .ok_or_else(|| serde::de::Error::custom("`tag` must be a string"))?;
                return Ok(PackageDependency::GitTag {
                    git,
                    tag: tag.to_string(),
                });
            }
            if let Some(branch_val) = table.get("branch") {
                let branch = branch_val
                    .as_str()
                    .ok_or_else(|| serde::de::Error::custom("`branch` must be a string"))?;
                return Ok(PackageDependency::GitBranch {
                    git,
                    branch: branch.to_string(),
                });
            }
            if let Some(rev_val) = table.get("rev") {
                let rev = rev_val
                    .as_str()
                    .ok_or_else(|| serde::de::Error::custom("`rev` must be a string"))?;
                return Ok(PackageDependency::GitRev {
                    git,
                    rev: rev.to_string(),
                });
            }

            return Err(serde::de::Error::custom(
                "git dependency requires `tag`, `branch`, or `rev`",
            ));
        }

        Err(serde::de::Error::custom(
            "dependency must specify `git`, `path`, or `registry`",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_dep(toml_str: &str) -> PackageDependency {
        #[derive(Deserialize)]
        struct Wrapper {
            dep: PackageDependency,
        }
        let w: Wrapper = toml::from_str(toml_str).expect("parse failed");
        w.dep
    }

    #[test]
    fn parse_git_tag() {
        let dep = parse_dep(r#"dep = { git = "https://github.com/foo/bar", tag = "v1.0.0" }"#);
        assert!(matches!(dep, PackageDependency::GitTag { ref git, ref tag }
            if git == "https://github.com/foo/bar" && tag == "v1.0.0"));
    }

    #[test]
    fn parse_git_branch() {
        let dep = parse_dep(r#"dep = { git = "https://github.com/foo/bar", branch = "main" }"#);
        assert!(matches!(dep, PackageDependency::GitBranch { ref branch, .. } if branch == "main"));
    }

    #[test]
    fn parse_git_rev() {
        let dep = parse_dep(r#"dep = { git = "https://github.com/foo/bar", rev = "a1b2c3d" }"#);
        assert!(matches!(dep, PackageDependency::GitRev { ref rev, .. } if rev == "a1b2c3d"));
    }

    #[test]
    fn parse_path() {
        let dep = parse_dep(r#"dep = { path = "../pixel-fx" }"#);
        assert!(
            matches!(dep, PackageDependency::Path { ref path } if path.to_str() == Some("../pixel-fx"))
        );
    }

    #[test]
    fn parse_registry() {
        let dep = parse_dep(r#"dep = { registry = true, version = ">=1.0.0, <2.0.0" }"#);
        assert!(
            matches!(dep, PackageDependency::Registry { ref version } if version == ">=1.0.0, <2.0.0")
        );
    }

    #[test]
    fn source_display_git_tag() {
        let dep = PackageDependency::GitTag {
            git: "https://github.com/foo/bar".into(),
            tag: "v1.0.0".into(),
        };
        assert_eq!(
            dep.source_display(),
            "git+https://github.com/foo/bar?tag=v1.0.0"
        );
    }

    #[test]
    fn source_display_path() {
        let dep = PackageDependency::Path {
            path: "../pixel-fx".into(),
        };
        assert_eq!(dep.source_display(), "path ../pixel-fx");
    }

    #[test]
    fn git_url_returns_some_for_git_deps() {
        let dep = PackageDependency::GitTag {
            git: "https://example.com/repo".into(),
            tag: "v1.0.0".into(),
        };
        assert_eq!(dep.git_url(), Some("https://example.com/repo"));
    }

    #[test]
    fn git_url_returns_none_for_path_dep() {
        let dep = PackageDependency::Path {
            path: "../foo".into(),
        };
        assert_eq!(dep.git_url(), None);
    }
}
