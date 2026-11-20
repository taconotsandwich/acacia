use super::*;

#[test]
fn install_requires_id_and_forwards_only_build_options() {
    let directory = tempfile::tempdir().unwrap();
    let prefix = directory.path().join("acacia-dev");
    let options = BundleInstallOptions::parse(vec![
        "nightly".into(),
        "acacia-ui".into(),
        format!("--prefix={}", prefix.display()),
        "--release".into(),
        "--target-platform=ubuntu".into(),
    ])
    .unwrap();

    assert_eq!(options.id.as_str(), "nightly");
    assert_eq!(options.prefix, Some(prefix));
    assert_eq!(options.target_platform, Some(TargetPlatform::Ubuntu));
    assert_eq!(
        options.build_args,
        ["acacia-ui", "--release", "--target-platform=ubuntu"]
    );
    let default = BundleInstallOptions::parse(vec!["nightly".into(), "--release".into()]).unwrap();
    assert_eq!(default.id.as_str(), "nightly");
    assert_eq!(default.build_args, ["--release"]);
    assert!(BundleInstallOptions::parse(Vec::new()).is_err());
    assert!(BundleInstallOptions::parse(vec!["Nightly".into(), "core".into()]).is_err());
}

#[test]
fn use_and_list_have_strict_arity() {
    assert_eq!(
        BundleUseOptions::parse(vec!["nightly".into()])
            .unwrap()
            .id
            .as_str(),
        "nightly"
    );
    assert!(BundleUseOptions::parse(Vec::new()).is_err());
    assert!(BundleUseOptions::parse(vec!["one".into(), "two".into()]).is_err());
    assert!(BundleListOptions::parse(Vec::new()).is_ok());
    assert!(BundleListOptions::parse(vec!["all".into()]).is_err());
    assert_eq!(
        BundleUninstallOptions::parse(vec!["nightly".into()])
            .unwrap()
            .id
            .as_str(),
        "nightly"
    );
    assert!(BundleUninstallOptions::parse(Vec::new()).is_err());
}
