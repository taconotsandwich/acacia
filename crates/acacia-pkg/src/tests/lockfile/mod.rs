use super::*;

fn three_package_fixture() -> Lockfile {
    Lockfile {
        version: LOCKFILE_VERSION,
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
    let unsupported = LOCKFILE_VERSION + 1;
    let expected = format!("expected {LOCKFILE_VERSION}");
    let input = format!("version = {unsupported}\n");
    let error = Lockfile::from_toml(&input).unwrap_err();
    assert!(error.to_string().contains(&expected));

    let mut lockfile = Lockfile::new();
    lockfile.version = unsupported;
    let error = lockfile.to_toml().unwrap_err();
    assert!(error.to_string().contains(&expected));
}

#[test]
fn lockfile_shape_rejects_unknown_fields() {
    assert!(Lockfile::from_toml(&format!("version = {LOCKFILE_VERSION}\n")).is_ok());
    assert!(Lockfile::from_toml(&format!("version = {LOCKFILE_VERSION}\nunexpected = true\n")).is_err());

    let entry_with_unknown_field = format!(
        r#"
version = {LOCKFILE_VERSION}

[[package]]
name = "pixel-fx"
version = "0.3.1"
source = "git+https://github.com/studio-acacia/pixel-fx?tag=v0.3.1"
commit = "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0"
unexpected = true
"#
    );
    assert!(matches!(
        Lockfile::from_toml(&entry_with_unknown_field),
        Err(PkgError::LockfileParseError(_))
    ));
}

const SHA1: &str = "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0";

fn one_entry(name: &str, commit: &str, dependencies: &[&str]) -> String {
    let mut entry = toml::Table::new();
    entry.insert("name".into(), name.into());
    entry.insert("version".into(), "1.0.0".into());
    entry.insert("source".into(), "git+https://example.com/pkg?tag=v1.0.0".into());
    entry.insert("commit".into(), commit.into());
    entry.insert(
        "dependencies".into(),
        toml::Value::Array(dependencies.iter().map(|&name| name.into()).collect()),
    );
    let mut lockfile = toml::Table::new();
    lockfile.insert("version".into(), i64::from(LOCKFILE_VERSION).into());
    lockfile.insert("package".into(), toml::Value::Array(vec![toml::Value::Table(entry)]));
    toml::to_string(&lockfile).unwrap()
}

#[test]
fn from_toml_refuses_an_entry_name_that_leaves_the_packages_folder() {
    for (name, cause) in [
        ("..", PackageNameError::LeadingDot),
        (".hidden", PackageNameError::LeadingDot),
        ("../x", PackageNameError::InvalidCharacters),
        ("/abs", PackageNameError::InvalidCharacters),
        ("", PackageNameError::Empty),
        ("nul", PackageNameError::ReservedDeviceName),
    ] {
        let error = Lockfile::from_toml(&one_entry(name, SHA1, &[])).unwrap_err();
        assert!(
            matches!(
                &error,
                PkgError::InvalidLockfileEntry { name: entry, source: LockfileEntryError::Name(source) }
                    if entry == name && *source == cause
            ),
            "{name}: {error:?}"
        );
    }
}

#[test]
fn from_toml_refuses_a_dependency_name_that_leaves_the_packages_folder() {
    let error = Lockfile::from_toml(&one_entry("pixel-fx", SHA1, &["shader-utils", ".."])).unwrap_err();
    assert!(
        matches!(
            &error,
            PkgError::InvalidLockfileEntry {
                name,
                source: LockfileEntryError::DependencyName { name: dependency, source: PackageNameError::LeadingDot },
            } if name == "pixel-fx" && dependency == ".."
        ),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "invalid lockfile entry `pixel-fx`: dependency `..` must not start with a dot"
    );
}

#[test]
fn from_toml_refuses_a_commit_that_is_not_a_full_sha() {
    let not_hex = format!("{}g", &SHA1[..39]);
    let short = &SHA1[..39];
    let long = format!("{SHA1}a");
    for commit in [
        "-x",
        "abc",
        "",
        "HEAD",
        "--output=/tmp/x",
        not_hex.as_str(),
        short,
        long.as_str(),
    ] {
        let error = Lockfile::from_toml(&one_entry("pixel-fx", commit, &[])).unwrap_err();
        assert!(
            matches!(
                &error,
                PkgError::InvalidLockfileEntry { name, source: LockfileEntryError::Commit(refused) }
                    if name == "pixel-fx" && refused == commit
            ),
            "{commit}: {error:?}"
        );
    }
}

#[test]
fn from_toml_accepts_sha1_and_sha256_commits() {
    let sha256 = "0123456789abcdefABCDEF0123456789abcdef0123456789abcdef0123456789";
    assert_eq!(sha256.len(), 64);
    for commit in [SHA1, sha256] {
        let lockfile = Lockfile::from_toml(&one_entry("pixel-fx", commit, &["shader-utils"])).unwrap();
        assert_eq!(lockfile.packages[0].commit, commit);
        assert_eq!(lockfile.packages[0].dependencies, vec!["shader-utils"]);
    }
}

#[test]
fn parse_from_spec_example() {
    let toml_str = format!(
        r#"
# packages.lock -- generated by `acacia pkg install`. Do not edit manually.
version = {LOCKFILE_VERSION}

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
"#
    );
    let lockfile = Lockfile::from_toml(&toml_str).unwrap();
    assert_eq!(lockfile.packages.len(), 3);
    assert_eq!(lockfile.packages[0].name, "pixel-fx");
    assert_eq!(lockfile.packages[0].dependencies, vec!["shader-utils"]);
}
