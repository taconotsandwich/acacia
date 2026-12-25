use std::fs;

use super::*;

#[test]
fn register_creates_valid_nuget_config_with_default_and_acacia_sources() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join(".nuget/NuGet/NuGet.Config");
    let source = dir.path().join("Applications/acacia.app/Contents/lib/dotnet/nuget");
    fs::create_dir_all(&source).unwrap();

    register_nuget_source(&config, None, &source, "0.1.0").unwrap();

    let text = fs::read_to_string(&config).unwrap();
    assert!(
        text.contains(r#"<add key="nuget.org" value="https://api.nuget.org/v3/index.json" protocolVersion="3" />"#)
    );
    assert!(text.contains(&format!(r#"<add key="Acacia" value="{}" />"#, source.display())));
}

#[test]
fn register_preserves_other_sources_and_sections_and_replaces_existing_acacia_entry() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("NuGet.Config");
    let first = dir.path().join("install-a/lib/dotnet/nuget");
    let second = dir.path().join("install & b/lib/dotnet/nuget");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&second).unwrap();
    fs::write(
        &config,
        r#"<?xml version="1.0" encoding="utf-8"?>
<configuration>
  <packageSources>
    <add key="nuget.org" value="https://api.nuget.org/v3/index.json" protocolVersion="3" />
    <add key="CompanyFeed" value="https://pkgs.example.invalid/v3/index.json" />
  </packageSources>
  <packageSourceCredentials>
    <CompanyFeed>
      <add key="Username" value="dev" />
    </CompanyFeed>
  </packageSourceCredentials>
</configuration>
"#,
    )
    .unwrap();

    register_nuget_source(&config, None, &first, "0.1.0").unwrap();
    let after_first = fs::read_to_string(&config).unwrap();
    assert!(after_first.contains("CompanyFeed"));
    assert!(after_first.contains("<packageSourceCredentials>"));
    assert!(after_first.contains(&first.display().to_string()));

    register_nuget_source(&config, None, &second, "0.1.0").unwrap();
    let after_second = fs::read_to_string(&config).unwrap();
    assert!(!after_second.contains(&first.display().to_string()));
    assert!(after_second.contains("install &amp; b/lib/dotnet/nuget"));
    assert_eq!(after_second.matches(r#"key="Acacia""#).count(), 1);
    assert!(after_second.contains("CompanyFeed"));
    assert!(after_second.contains("<packageSourceCredentials>"));
}

#[test]
fn register_evicts_cached_acacia_sdk_version_without_touching_other_packages() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("NuGet.Config");
    let packages = dir.path().join(".nuget/packages");
    let cached_current = packages.join("acacia.sdk/0.1.0");
    let cached_other_version = packages.join("acacia.sdk/0.2.0");
    let other_pkg = packages.join("system.io.hashing/9.0.0");
    fs::create_dir_all(&cached_current).unwrap();
    fs::create_dir_all(&cached_other_version).unwrap();
    fs::create_dir_all(&other_pkg).unwrap();
    fs::write(cached_current.join("acacia.sdk.0.1.0.nupkg"), b"stale").unwrap();
    fs::write(cached_other_version.join("marker"), b"keep").unwrap();
    fs::write(other_pkg.join("marker"), b"keep").unwrap();

    let source = dir.path().join("bundle/lib/dotnet/nuget");
    fs::create_dir_all(&source).unwrap();
    register_nuget_source(&config, Some(&packages), &source, "0.1.0").unwrap();

    assert!(!cached_current.exists());
    assert!(cached_other_version.join("marker").is_file());
    assert!(other_pkg.join("marker").is_file());
}

#[test]
fn unregister_removes_acacia_only_when_value_matches_expected_source() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("NuGet.Config");
    let app_source = dir.path().join("app/lib/dotnet/nuget");
    let slot_source = dir.path().join("slot/lib/dotnet/nuget");
    fs::create_dir_all(&app_source).unwrap();
    fs::create_dir_all(&slot_source).unwrap();

    let unregister = |source: &Path| unregister_nuget_source_if_matching(&config, None, source).unwrap();
    assert!(!unregister(&app_source));

    let own = r#"<configuration>
  <packageSources>
    <add key="CompanyFeed" value="https://feed.example" />
  </packageSources>
</configuration>
"#;
    fs::write(&config, own).unwrap();
    register_nuget_source(&config, None, &slot_source, "0.1.0").unwrap();
    assert!(!unregister(&app_source));
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains(&slot_source.display().to_string())
    );

    assert!(unregister(&slot_source));
    assert_eq!(fs::read_to_string(&config).unwrap(), own);
}

#[test]
fn unregister_removes_the_configuration_and_the_packages_that_only_the_engine_put_there() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let config = user_nuget_config_path(&home);
    let packages = user_nuget_packages_dir(&home);
    let source = dir.path().join("app/lib/dotnet/nuget");
    fs::create_dir_all(&source).unwrap();
    let unregister = || unregister_nuget_source_if_matching(&config, Some(&packages), &source).unwrap();
    let cached = packages.join("acacia.sdk/0.0.9");

    register_nuget_source(&config, Some(&packages), &source, "0.1.0").unwrap();
    fs::create_dir_all(&cached).unwrap();
    assert!(unregister());
    assert_eq!(fs::read_dir(&home).unwrap().count(), 0);

    register_nuget_source(&config, Some(&packages), &source, "0.1.0").unwrap();
    fs::create_dir_all(&cached).unwrap();
    let other = packages.join("system.io.hashing");
    fs::create_dir_all(&other).unwrap();
    assert!(unregister());
    assert!(!config.exists());
    assert!(!packages.join("acacia.sdk").exists());
    assert!(other.is_dir());
}

#[test]
fn register_handles_self_closing_and_missing_package_sources_sections() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("sdk-source");
    fs::create_dir_all(&source).unwrap();

    let self_closing = dir.path().join("self-closing.config");
    fs::write(
        &self_closing,
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<configuration>\n  <packageSources />\n</configuration>\n",
    )
    .unwrap();
    register_nuget_source(&self_closing, None, &source, "0.1.0").unwrap();
    assert!(
        fs::read_to_string(&self_closing)
            .unwrap()
            .contains(&format!(r#"<add key="Acacia" value="{}" />"#, source.display()))
    );

    let missing_section = dir.path().join("missing-section.config");
    fs::write(
        &missing_section,
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<configuration>\n</configuration>\n",
    )
    .unwrap();
    register_nuget_source(&missing_section, None, &source, "0.1.0").unwrap();
    assert!(
        fs::read_to_string(&missing_section)
            .unwrap()
            .contains(&format!(r#"<add key="Acacia" value="{}" />"#, source.display()))
    );
}

#[test]
fn dotnet_nuget_lists_registered_source_from_isolated_configfile() {
    let dir = tempfile::tempdir().unwrap();
    let isolated_home = dir.path().join("home");
    let config = user_nuget_config_path(&isolated_home);
    let source = dir.path().join("bundle/lib/dotnet/nuget");
    fs::create_dir_all(&source).unwrap();
    register_nuget_source(&config, None, &source, "0.1.0").unwrap();

    let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default()).unwrap();
    let mut command = dotnet.command_in(dir.path());
    command
        .args(["nuget", "list", "source", "--format", "Detailed", "--configfile"])
        .arg(&config)
        .env("HOME", &isolated_home)
        .env("DOTNET_CLI_HOME", &isolated_home);
    let output = command.output().expect("run dotnet nuget list source");
    assert!(
        output.status.success(),
        "dotnet nuget list source failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Acacia [Enabled]"), "{stdout}");
    assert!(stdout.contains(&source.display().to_string()), "{stdout}");
}

#[test]
fn expand_to_whole_line_preserves_trailing_text_without_newline() {
    let text = "  <add key=\"Acacia\" value=\"/sdk\" />x";
    let start = text.find('<').unwrap();
    let end = text.find('x').unwrap();
    assert_eq!(expand_to_whole_line(text, start, end), (start, end));

    let whole = "  <add key=\"Acacia\" value=\"/sdk\" />\r\n";
    let whole_start = whole.find('<').unwrap();
    let whole_end = whole.find('\r').unwrap();
    assert_eq!(expand_to_whole_line(whole, whole_start, whole_end), (0, whole.len()));
}
