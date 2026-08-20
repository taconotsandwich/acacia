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
