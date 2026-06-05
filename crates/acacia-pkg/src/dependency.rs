use std::path::PathBuf;

use semver::VersionReq;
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
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct RawDependency {
            git: Option<String>,
            tag: Option<String>,
            branch: Option<String>,
            rev: Option<String>,
            path: Option<String>,
            registry: Option<bool>,
            version: Option<String>,
        }

        let raw = RawDependency::deserialize(deserializer)?;
        let source_count = usize::from(raw.path.is_some())
            + usize::from(raw.registry.is_some())
            + usize::from(raw.git.is_some());
        if source_count != 1 {
            return Err(serde::de::Error::custom(
                "dependency must specify exactly one of `git`, `path`, or `registry`",
            ));
        }

        if let Some(path) = raw.path {
            reject_present(&raw.tag, "`tag`", "path dependency")?;
            reject_present(&raw.branch, "`branch`", "path dependency")?;
            reject_present(&raw.rev, "`rev`", "path dependency")?;
            reject_present(&raw.version, "`version`", "path dependency")?;
            require_non_blank(&path, "`path`")?;
            return Ok(PackageDependency::Path {
                path: PathBuf::from(path),
            });
        }

        if let Some(registry) = raw.registry {
            if !registry {
                return Err(serde::de::Error::custom(
                    "`registry` must be true when present",
                ));
            }
            reject_present(&raw.tag, "`tag`", "registry dependency")?;
            reject_present(&raw.branch, "`branch`", "registry dependency")?;
            reject_present(&raw.rev, "`rev`", "registry dependency")?;
            let version = raw.version.ok_or_else(|| {
                serde::de::Error::custom("registry dependency requires `version` field")
            })?;
            require_non_blank(&version, "`version`")?;
            VersionReq::parse(&version).map_err(|e| {
                serde::de::Error::custom(format!("invalid registry `version`: {e}"))
            })?;
            return Ok(PackageDependency::Registry {
                version: version.to_string(),
            });
        }

        if let Some(git) = raw.git {
            reject_present(&raw.version, "`version`", "git dependency")?;
            require_non_blank(&git, "`git`")?;
            let selector_count = usize::from(raw.tag.is_some())
                + usize::from(raw.branch.is_some())
                + usize::from(raw.rev.is_some());
            if selector_count != 1 {
                return Err(serde::de::Error::custom(
                    "git dependency requires exactly one of `tag`, `branch`, or `rev`",
                ));
            }

            if let Some(tag) = raw.tag {
                require_non_blank(&tag, "`tag`")?;
                return Ok(PackageDependency::GitTag {
                    git,
                    tag: tag.to_string(),
                });
            }
            if let Some(branch) = raw.branch {
                require_non_blank(&branch, "`branch`")?;
                return Ok(PackageDependency::GitBranch {
                    git,
                    branch: branch.to_string(),
                });
            }
            if let Some(rev) = raw.rev {
                require_non_blank(&rev, "`rev`")?;
                return Ok(PackageDependency::GitRev {
                    git,
                    rev: rev.to_string(),
                });
            }
        }

        Err(serde::de::Error::custom(
            "dependency must specify exactly one of `git`, `path`, or `registry`",
        ))
    }
}

fn require_non_blank<E>(value: &str, field: &str) -> Result<(), E>
where
    E: serde::de::Error,
{
    if value.trim().is_empty() {
        return Err(E::custom(format!("{field} must not be empty")));
    }
    Ok(())
}

fn reject_present<E>(value: &Option<String>, field: &str, owner: &str) -> Result<(), E>
where
    E: serde::de::Error,
{
    if value.is_some() {
        return Err(E::custom(format!("{owner} cannot include {field}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_dep(toml_str: &str) -> PackageDependency {
        #[derive(Deserialize)]
        struct Wrapper {
            #[allow(dead_code)]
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
    fn rejects_multiple_dependency_sources() {
        #[derive(Deserialize)]
        struct Wrapper {
            #[allow(dead_code)]
            dep: PackageDependency,
        }

        let result = toml::from_str::<Wrapper>(
            r#"dep = { path = "../pixel-fx", git = "https://example.com/repo", tag = "v1" }"#,
        );
        assert!(result.is_err());
    }

    #[test]
    fn rejects_multiple_git_selectors() {
        #[derive(Deserialize)]
        struct Wrapper {
            #[allow(dead_code)]
            dep: PackageDependency,
        }

        let result = toml::from_str::<Wrapper>(
            r#"dep = { git = "https://example.com/repo", tag = "v1", branch = "main" }"#,
        );
        assert!(result.is_err());
    }

    #[test]
    fn rejects_blank_dependency_values() {
        #[derive(Deserialize)]
        struct Wrapper {
            #[allow(dead_code)]
            dep: PackageDependency,
        }

        let result = toml::from_str::<Wrapper>(r#"dep = { registry = true, version = " " }"#);
        assert!(result.is_err());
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
