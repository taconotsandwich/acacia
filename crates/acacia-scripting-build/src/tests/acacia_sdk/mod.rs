use super::*;
use std::ffi::OsStr;

fn test_sdk(base: &Path) -> DotnetSdk {
    DotnetSdk::from_install(
        base.join("dotnet-root"),
        base.join("dotnet-root/dotnet"),
        "10.0.405".to_owned(),
        "osx-arm64".to_owned(),
        base.to_owned(),
    )
}

#[test]
fn nupkg_name_matches_package_id_and_version() {
    assert_eq!(acacia_sdk_nupkg_name("0.1.0"), "Acacia.Sdk.0.1.0.nupkg");
    assert_eq!(acacia_sdk_nupkg_name("1.2.3-rc.1"), "Acacia.Sdk.1.2.3-rc.1.nupkg");
}

#[test]
fn resolve_prefers_explicit_then_bundled_then_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let explicit = dir.path().join("explicit");
    let bundled = dir.path().join("bundled");
    let workspace = dir.path().join("workspace");
    let nupkg = "Acacia.Sdk.0.1.0.nupkg";
    for candidate in [&explicit, &bundled, &workspace] {
        std::fs::create_dir_all(candidate).unwrap();
    }

    assert_eq!(
        resolve_acacia_sdk_source_in(
            Some(explicit.clone()),
            Some(bundled.clone()),
            Some(workspace.clone()),
            nupkg,
        ),
        None
    );

    std::fs::write(workspace.join(nupkg), b"ws").unwrap();
    assert_eq!(
        resolve_acacia_sdk_source_in(Some(explicit.clone()), None, Some(workspace.clone()), nupkg),
        Some(workspace.clone())
    );
    // An installed bundle must not silently fall back to workspace output.
    assert_eq!(
        resolve_acacia_sdk_source_in(None, Some(bundled.clone()), Some(workspace.clone()), nupkg),
        None
    );

    std::fs::write(bundled.join(nupkg), b"bundle").unwrap();
    assert_eq!(
        resolve_acacia_sdk_source_in(None, Some(bundled.clone()), Some(workspace.clone()), nupkg),
        Some(bundled.clone())
    );

    std::fs::write(explicit.join(nupkg), b"explicit").unwrap();
    assert_eq!(
        resolve_acacia_sdk_source_in(Some(explicit.clone()), Some(bundled.clone()), Some(workspace), nupkg,),
        Some(explicit)
    );
}

#[test]
fn private_sdk_home_writes_escaped_nuget_config_and_rekeys_on_nupkg_change() {
    let dir = tempfile::tempdir().unwrap();
    let feed = dir.path().join("feed & local");
    let fallback = dir.path().join("host-cache");
    std::fs::create_dir_all(&feed).unwrap();
    std::fs::create_dir_all(&fallback).unwrap();
    let nupkg = feed.join("Acacia.Sdk.0.1.0.nupkg");
    std::fs::write(&nupkg, b"sdk-v1").unwrap();

    let base_sdk = test_sdk(dir.path());
    let first = base_sdk.with_sdk_home(None, &feed, "0.1.0", Some(&fallback)).unwrap().0;
    let config_path = first.cli_home().join(".nuget/NuGet/NuGet.Config");
    let config = std::fs::read_to_string(&config_path).unwrap();
    let expected_feed = xml_escape(&dunce::canonicalize(&feed).unwrap().to_string_lossy());
    let expected_fallback = xml_escape(&dunce::canonicalize(&fallback).unwrap().to_string_lossy());
    assert!(config.contains(&format!("key=\"Acacia\" value=\"{expected_feed}\"")));
    assert!(config.contains(&format!("key=\"HostNuGetPackages\" value=\"{expected_fallback}\"")));

    let command = first.command_in(dir.path());
    let envs = command.get_envs().collect::<Vec<_>>();
    assert!(envs.contains(&(OsStr::new("DOTNET_CLI_HOME"), Some(first.cli_home().as_os_str()))));
    let packages = nuget_packages(&first);
    assert!(packages.is_dir());
    assert_eq!(packages.file_name(), first.cli_home().file_name());

    // Same nupkg reuses the exact same immutable private home.
    let same = base_sdk.with_sdk_home(None, &feed, "0.1.0", Some(&fallback)).unwrap().0;
    assert_eq!(same.cli_home(), first.cli_home());

    // Updating the nupkg bytes produces a distinct private home so stale extracted SDKs never linger.
    std::fs::write(&nupkg, b"sdk-v2").unwrap();
    let second = base_sdk.with_sdk_home(None, &feed, "0.1.0", Some(&fallback)).unwrap().0;
    assert_ne!(second.cli_home(), first.cli_home());
    assert_ne!(nuget_packages(&second), packages);
}

/// The packages folder a command of `sdk` restores into.
fn nuget_packages(sdk: &DotnetSdk) -> PathBuf {
    let command = sdk.command_in(sdk.root());
    let (_, value) = command
        .get_envs()
        .find(|(name, _)| *name == OsStr::new("NUGET_PACKAGES"))
        .unwrap();
    value.unwrap().into()
}

/// A feed folder under `root` that holds a package, named so that its path needs escaping.
fn feed_with_package(root: &Path, name: &str) -> PathBuf {
    let feed = root.join(name);
    std::fs::create_dir_all(&feed).unwrap();
    std::fs::write(feed.join("Acacia.Sdk.0.1.0.nupkg"), name.as_bytes()).unwrap();
    feed
}

/// The names of the files in `dir`, sorted.
fn file_names(dir: &Path) -> Vec<String> {
    let mut names = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    names.sort();
    names
}

#[test]
fn project_nuget_config_holds_the_private_bytes_and_is_written_only_when_they_change() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("my game");
    std::fs::create_dir_all(&project).unwrap();
    let feed = feed_with_package(dir.path(), "feed & caf\u{e9} 'local'");
    let sdk = test_sdk(dir.path());
    let project_config = project.join("NuGet.Config");

    let (first, authored) = sdk.with_sdk_home(Some(&project), &feed, "0.1.0", None).unwrap();
    assert_eq!(authored, None);
    let written = std::fs::read_to_string(&project_config).unwrap();
    assert_eq!(
        written,
        std::fs::read_to_string(first.cli_home().join(".nuget/NuGet/NuGet.Config")).unwrap()
    );
    assert_eq!(written, render_nuget_config(&dunce::canonicalize(&feed).unwrap(), None));
    let mut lines = written.lines();
    assert_eq!(lines.next(), Some(r#"<?xml version="1.0" encoding="utf-8"?>"#));
    assert_eq!(lines.next(), Some(GENERATED_NUGET_CONFIG_MARKER));
    let escaped_feed = xml_escape(&dunce::canonicalize(&feed).unwrap().to_string_lossy());
    assert!(
        escaped_feed.contains("feed &amp; caf\u{e9} &apos;local&apos;"),
        "{escaped_feed}"
    );
    assert!(
        written.contains(&format!("<add key=\"Acacia\" value=\"{escaped_feed}\" />")),
        "{written}"
    );
    assert_eq!(file_names(&project), ["NuGet.Config"]);

    // An unchanged configuration is not written again: the file keeps the time it is given here.
    let long_ago = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    let set_long_ago = || {
        std::fs::File::options()
            .write(true)
            .open(&project_config)
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
    };
    let modified = || std::fs::metadata(&project_config).unwrap().modified().unwrap();
    set_long_ago();
    let (same, authored) = sdk.with_sdk_home(Some(&project), &feed, "0.1.0", None).unwrap();
    assert_eq!(authored, None);
    assert_eq!(same.cli_home(), first.cli_home());
    assert_eq!(modified(), long_ago);
    assert_eq!(std::fs::read_to_string(&project_config).unwrap(), written);

    // Another feed is other bytes: the generated file follows it, whatever a release wrote
    // after the start of its marker.
    let moved_feed = feed_with_package(dir.path(), "moved feed");
    let older_marker = written.replace(GENERATED_NUGET_CONFIG_MARKER, "<!-- Generated by Acacia 0.0.1 -->");
    assert_ne!(older_marker, written);
    std::fs::write(&project_config, older_marker).unwrap();
    set_long_ago();
    let (moved, authored) = sdk.with_sdk_home(Some(&project), &moved_feed, "0.1.0", None).unwrap();
    assert_eq!(authored, None);
    assert_ne!(modified(), long_ago);
    let rewritten = std::fs::read_to_string(&project_config).unwrap();
    assert_eq!(
        rewritten,
        std::fs::read_to_string(moved.cli_home().join(".nuget/NuGet/NuGet.Config")).unwrap()
    );
    assert_eq!(
        rewritten,
        render_nuget_config(&dunce::canonicalize(&moved_feed).unwrap(), None)
    );
    assert_eq!(file_names(&project), ["NuGet.Config"]);
}

#[test]
fn an_authored_project_nuget_config_is_left_as_it_is_and_reported_once() {
    let dir = tempfile::tempdir().unwrap();
    let feed = feed_with_package(dir.path(), "feed & local");
    let sdk = test_sdk(dir.path());
    let generated = render_nuget_config(&dunce::canonicalize(&feed).unwrap(), None);
    let own_sources = "<configuration>\n  <packageSources>\n    <add key=\"mine\" value=\"/mine\" />\n  \
                       </packageSources>\n</configuration>\n";
    let marker_on_the_third_line = generated.replacen('\n', "\n\n", 1);
    let marker_on_the_first_line = format!("{GENERATED_NUGET_CONFIG_MARKER}\n{own_sources}");
    for (case, file_name, authored_text) in [
        ("own sources", "NuGet.Config", own_sources),
        ("lower case", "nuget.config", own_sources),
        ("mixed case", "NuGet.config", own_sources),
        ("empty", "NuGet.Config", ""),
        ("one line", "NuGet.Config", GENERATED_NUGET_CONFIG_MARKER),
        ("marker below", "NuGet.Config", marker_on_the_third_line.as_str()),
        ("marker above", "NuGet.Config", marker_on_the_first_line.as_str()),
        ("upper case", "NUGET.CONFIG", own_sources),
    ] {
        let project = dir.path().join(case);
        std::fs::create_dir_all(&project).unwrap();
        let authored_path = project.join(file_name);
        std::fs::write(&authored_path, authored_text).unwrap();

        let (private, authored) = sdk.with_sdk_home(Some(&project), &feed, "0.1.0", None).unwrap();
        let authored = authored.unwrap_or_else(|| panic!("{case}: the file was taken for a generated one"));
        assert_eq!(authored.path(), authored_path, "{case}");
        assert_eq!(
            std::fs::read_to_string(&authored_path).unwrap(),
            authored_text,
            "{case}"
        );
        assert_eq!(file_names(&project), [file_name], "{case}");
        assert_eq!(
            std::fs::read_to_string(private.cli_home().join(".nuget/NuGet/NuGet.Config")).unwrap(),
            generated,
            "{case}"
        );

        let report = authored.to_string();
        let escaped_feed = xml_escape(&dunce::canonicalize(&feed).unwrap().to_string_lossy());
        assert!(
            report.starts_with(&authored_path.display().to_string()),
            "{case}: {report}"
        );
        assert!(
            report.contains(&format!("<add key=\"Acacia\" value=\"{escaped_feed}\" />")),
            "{case}: {report}"
        );
        assert!(
            report.contains("<packageSource key=\"Acacia\"><package pattern=\"Acacia.*\" /></packageSource>"),
            "{case}: {report}"
        );
    }

    let project = dir.path().join("own sources");
    let reported = || {
        let (_, authored) = sdk.with_project_acacia_sdk_source(&project, &feed, "0.1.0").unwrap();
        authored.map(|authored| authored.path().to_path_buf())
    };
    assert_eq!(reported(), Some(project.join("NuGet.Config")));
    assert_eq!(reported(), None);
    assert_eq!(reported(), None);
    let other = dir.path().join("lower case");
    let (_, authored) = sdk.with_project_acacia_sdk_source(&other, &feed, "0.1.0").unwrap();
    assert_eq!(
        authored.map(|authored| authored.path().to_path_buf()),
        Some(other.join("nuget.config"))
    );
    assert_eq!(
        std::fs::read_to_string(project.join("NuGet.Config")).unwrap(),
        own_sources
    );
}

#[test]
fn a_project_nuget_config_that_cannot_be_read_or_written_is_an_error_that_names_it() {
    let dir = tempfile::tempdir().unwrap();
    let feed = feed_with_package(dir.path(), "feed");
    let sdk = test_sdk(dir.path());

    let unreadable = dir.path().join("unreadable");
    std::fs::create_dir_all(unreadable.join("NuGet.Config")).unwrap();
    let error = sdk.with_sdk_home(Some(&unreadable), &feed, "0.1.0", None).unwrap_err();
    assert!(
        matches!(
            &error,
            DotnetSdkError::IO { operation: "read the project's NuGet.Config", path, .. }
                if *path == unreadable.join("NuGet.Config")
        ),
        "{error:?}"
    );
    assert!(
        error.to_string().starts_with("read the project's NuGet.Config at "),
        "{error}"
    );
    assert_eq!(file_names(&unreadable), ["NuGet.Config"]);

    let missing = dir.path().join("missing");
    let error = sdk.with_sdk_home(Some(&missing), &feed, "0.1.0", None).unwrap_err();
    assert!(
        matches!(
            &error,
            DotnetSdkError::IO { operation: "write the project's NuGet.Config", path, .. }
                if *path == missing.join("NuGet.Config")
        ),
        "{error:?}"
    );
    assert!(!missing.exists());
}

/// The text between `open` and `close` in `config`.
fn section<'a>(config: &'a str, open: &str, close: &str) -> &'a str {
    let start = config.find(open).unwrap_or_else(|| panic!("no {open} in {config}")) + open.len();
    let end = config[start..]
        .find(close)
        .unwrap_or_else(|| panic!("no {close} in {config}"));
    &config[start..start + end]
}

/// Every `name="value"` in `text`, in order.
fn attribute_values<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let open = format!("{name}=\"");
    text.split(&open)
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap())
        .collect()
}

/// The source keys NuGet restores `id` from under the mapping of `config`: those of the exact id,
/// otherwise those of the longest prefix pattern, otherwise those of `*`. Ids compare without case.
fn mapped_sources(config: &str, id: &str) -> Vec<String> {
    let id = id.to_ascii_lowercase();
    let mapping = section(config, "<packageSourceMapping>", "</packageSourceMapping>");
    let mut best: Option<(usize, Vec<String>)> = None;
    for source in mapping.split("<packageSource ").skip(1) {
        let key = attribute_values(source, "key")[0];
        for pattern in attribute_values(source, "pattern") {
            let pattern = pattern.to_ascii_lowercase();
            let rank = match pattern.strip_suffix('*') {
                Some(prefix) if id.starts_with(prefix) => prefix.len(),
                None if id == pattern => usize::MAX,
                _ => continue,
            };
            match &mut best {
                Some((held, keys)) if *held == rank => keys.push(key.to_owned()),
                Some((held, _)) if *held > rank => {}
                held => *held = Some((rank, vec![key.to_owned()])),
            }
        }
    }
    best.map(|(_, keys)| keys).unwrap_or_default()
}

#[test]
fn private_nuget_config_restores_engine_ids_from_the_local_feed_alone() {
    let feed = Path::new("/feeds/<local> & \"own\" 'feed'");
    let fallback = Path::new("/host/<cache> & more");
    for fallback in [None, Some(fallback)] {
        let config = render_nuget_config(feed, fallback);

        let sources = section(&config, "<packageSources>", "</packageSources>");
        assert_eq!(sources.trim_start().find("<clear />"), Some(0), "{config}");
        assert_eq!(attribute_values(sources, "key"), ["Acacia", "nuget.org"], "{config}");
        assert_eq!(
            attribute_values(sources, "value"),
            [
                "/feeds/&lt;local&gt; &amp; &quot;own&quot; &apos;feed&apos;",
                "https://api.nuget.org/v3/index.json"
            ],
            "{config}"
        );

        let mapping = section(&config, "<packageSourceMapping>", "</packageSourceMapping>");
        assert_eq!(mapping.trim_start().find("<clear />"), Some(0), "{config}");
        assert_eq!(attribute_values(mapping, "key"), ["Acacia", "nuget.org"], "{config}");
        for engine_id in [
            ACACIA_SDK_PACKAGE_ID,
            "acacia.sdk",
            "Acacia.DoesNotExist",
            "Acacia.Sdk.Extra",
            "Acacia.",
        ] {
            assert_eq!(mapped_sources(&config, engine_id), ["Acacia"], "{engine_id}: {config}");
        }
        for public_id in ["Tomlyn", "Mono.Cecil", "Acacia", "AcaciaSdk", "Not.Acacia.Sdk"] {
            assert_eq!(
                mapped_sources(&config, public_id),
                ["nuget.org"],
                "{public_id}: {config}"
            );
        }

        match fallback {
            Some(_) => {
                let folders = section(&config, "<fallbackPackageFolders>", "</fallbackPackageFolders>");
                assert_eq!(attribute_values(folders, "key"), ["HostNuGetPackages"], "{config}");
                assert_eq!(
                    attribute_values(folders, "value"),
                    ["/host/&lt;cache&gt; &amp; more"],
                    "{config}"
                );
            }
            None => assert!(!config.contains("fallbackPackageFolders"), "{config}"),
        }
        assert!(config.ends_with("\n</configuration>\n"), "{config}");
    }
}

#[test]
fn pack_workspace_acacia_sdk_preserves_output_lock_error_source() {
    use std::error::Error;

    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("dotnet/Acacia/Sdk/Acacia.Sdk.csproj");
    std::fs::create_dir_all(project.parent().unwrap()).unwrap();
    std::fs::create_dir(dir.path().join(".git")).unwrap();
    std::fs::write(&project, b"<Project />").unwrap();
    let lock_blocker = WHOLE_ENGINE.output_root(&dir.path().join("target")).join(".lock");
    std::fs::create_dir_all(&lock_blocker).unwrap();

    let sdk = test_sdk(dir.path());
    let error = pack_workspace_acacia_sdk(&sdk, dir.path(), "0.1.0", &Default::default()).unwrap_err();
    assert!(
        matches!(&error, DotnetSdkError::OutputLock(crate::DotnetOutputError::IO { .. })),
        "{error:?}"
    );
    let output_err = error
        .source()
        .and_then(|source| source.downcast_ref::<crate::DotnetOutputError>())
        .expect("DotnetOutputError source");
    assert!(output_err.source().is_some(), "io::Error source");
}

#[test]
fn packing_a_source_that_is_neither_a_checkout_nor_stamped_names_its_missing_stamp() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("dotnet/Acacia/Sdk/Acacia.Sdk.csproj");
    std::fs::create_dir_all(project.parent().unwrap()).unwrap();
    std::fs::write(&project, b"<Project />").unwrap();

    let sdk = test_sdk(dir.path());
    let error = pack_workspace_acacia_sdk(&sdk, dir.path(), "0.1.0", &Default::default()).unwrap_err();
    assert!(
        matches!(
            &error,
            DotnetSdkError::Paths(acacia_paths::AcaciaPathError::UnreadableEngineStamp { path, .. })
                if *path == dir.path().join(acacia_paths::install::INSTALL_IDENTITY_FILE)
        ),
        "{error:?}"
    );
    assert!(!dir.path().join("target").exists());
}

/// A zip archive of stored entries that were all written at `dos_time`.
fn stored_zip(dos_time: u16, entries: &[(&str, &[u8])]) -> Vec<u8> {
    let crc32 = |bytes: &[u8]| {
        !bytes.iter().fold(!0_u32, |crc, &byte| {
            (0..8).fold(crc ^ u32::from(byte), |crc, _| {
                (crc >> 1) ^ (0xedb8_8320 & (0_u32.wrapping_sub(crc & 1)))
            })
        })
    };
    let (mut archive, mut directory) = (Vec::new(), Vec::new());
    for (name, content) in entries {
        let mut fields = Vec::new();
        for field in [20, 0, 0, dos_time, 0x21] {
            fields.extend_from_slice(&u16::to_le_bytes(field));
        }
        for field in [crc32(content), content.len() as u32, content.len() as u32] {
            fields.extend_from_slice(&field.to_le_bytes());
        }
        fields.extend_from_slice(&(name.len() as u16).to_le_bytes());
        fields.extend_from_slice(&[0; 2]);
        directory.extend_from_slice(b"PK\x01\x02\x14\x00");
        directory.extend_from_slice(&fields);
        directory.extend_from_slice(&[0; 10]);
        directory.extend_from_slice(&(archive.len() as u32).to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
        archive.extend_from_slice(b"PK\x03\x04");
        archive.extend_from_slice(&fields);
        archive.extend_from_slice(name.as_bytes());
        archive.extend_from_slice(content);
    }
    let count = (entries.len() as u16).to_le_bytes();
    let offset = archive.len() as u32;
    archive.extend_from_slice(&directory);
    archive.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    archive.extend_from_slice(&count);
    archive.extend_from_slice(&count);
    archive.extend_from_slice(&(directory.len() as u32).to_le_bytes());
    archive.extend_from_slice(&offset.to_le_bytes());
    archive.extend_from_slice(&[0; 2]);
    archive
}

#[test]
fn packages_are_compared_by_their_entries() {
    let packed = stored_zip(0, &[("sdk/Sdk.props", b"props"), ("tools/weaver", b"weaver")]);
    for (name, published, same) in [
        ("equal bytes", Some(packed.clone()), true),
        (
            "other entry times",
            Some(stored_zip(
                1,
                &[("sdk/Sdk.props", b"props"), ("tools/weaver", b"weaver")],
            )),
            true,
        ),
        (
            "other content",
            Some(stored_zip(
                0,
                &[("sdk/Sdk.props", b"props"), ("tools/weaver", b"reaver")],
            )),
            false,
        ),
        (
            "other name",
            Some(stored_zip(
                0,
                &[("sdk/Sdk.props", b"props"), ("tools/reaver", b"weaver")],
            )),
            false,
        ),
        (
            "fewer entries",
            Some(stored_zip(0, &[("sdk/Sdk.props", b"props")])),
            false,
        ),
        ("torn", Some(packed[..packed.len() / 2].to_vec()), false),
        ("missing", None, false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let packed_path = dir.path().join("packed.nupkg");
        let published_path = dir.path().join("published.nupkg");
        std::fs::write(&packed_path, &packed).unwrap();
        if let Some(published) = published {
            std::fs::write(&published_path, published).unwrap();
        }
        let scratch = dir.path().join("scratch");
        assert_eq!(
            hold_the_same_entries(&packed_path, &published_path, &scratch, &Default::default()),
            same,
            "{name}"
        );
    }

    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.nupkg");
    assert!(!hold_the_same_entries(
        &missing,
        &missing,
        dir.path(),
        &Default::default()
    ));
}

#[cfg(unix)]
#[test]
fn packing_replaces_the_feed_package_only_when_its_entries_differ() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("dotnet/Acacia/Sdk/Acacia.Sdk.csproj");
    std::fs::create_dir_all(project.parent().unwrap()).unwrap();
    std::fs::create_dir(dir.path().join(".git")).unwrap();
    std::fs::write(&project, b"<Project />").unwrap();
    let sdk = test_sdk(dir.path());
    std::fs::create_dir_all(sdk.root()).unwrap();
    let script = "#!/bin/sh\nwhile [ \"$1\" != -o ]; do shift; done\n\
                  [ ! -f next.nupkg ] || cp next.nupkg \"$2/Acacia.Sdk.0.1.0.nupkg\"\n";
    let program = dir.path().join("dotnet-root/dotnet");
    acacia_process_supervisor::write_executable(&program, script.as_bytes()).unwrap();
    let feed = dir.path().join("target/dotnet/nuget");
    let staging = dir.path().join("target/dotnet/nuget-staging");
    let published = feed.join("Acacia.Sdk.0.1.0.nupkg");
    let pack = |package: &[u8]| {
        std::fs::write(dir.path().join("next.nupkg"), package).unwrap();
        pack_workspace_acacia_sdk(&sdk, dir.path(), "0.1.0", &Default::default())
    };

    let first = stored_zip(0, &[("sdk/Sdk.props", b"first")]);
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(staging.join("left-over"), b"").unwrap();
    assert_eq!(pack(&first).unwrap(), feed);
    assert_eq!(std::fs::read(&published).unwrap(), first);
    assert!(!staging.exists());

    pack(&stored_zip(1, &[("sdk/Sdk.props", b"first")])).unwrap();
    assert_eq!(std::fs::read(&published).unwrap(), first);
    assert!(!staging.exists());

    let second = stored_zip(1, &[("sdk/Sdk.props", b"second")]);
    pack(&second).unwrap();
    assert_eq!(std::fs::read(&published).unwrap(), second);

    std::fs::remove_file(dir.path().join("next.nupkg")).unwrap();
    let error = pack_workspace_acacia_sdk(&sdk, dir.path(), "0.1.0", &Default::default()).unwrap_err();
    assert!(matches!(&error, DotnetSdkError::InvalidInstall(reason) if reason.contains("did not produce")));
    assert_eq!(std::fs::read(&published).unwrap(), second);
}
