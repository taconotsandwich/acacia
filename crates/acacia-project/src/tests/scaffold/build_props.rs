fn pack_local_acacia_sdk_for_test(feed_dir: &Path) {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let output = std::process::Command::new("dotnet")
        .current_dir(&workspace)
        .args([
            "pack",
            "dotnet/Acacia/Sdk/Acacia.Sdk.csproj",
            "-c",
            "Release",
            "--nologo",
            "--disable-build-servers",
            "-v",
            "quiet",
        ])
        .arg("-o")
        .arg(feed_dir)
        .arg(format!("-p:Version={}", acacia_engine_identity::ENGINE_VERSION))
        .env("MSBUILDDISABLENODEREUSE", "1")
        .env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .env("DOTNET_SKIP_FIRST_TIME_EXPERIENCE", "1")
        .output()
        .expect("pack Acacia.Sdk");
    assert!(
        output.status.success(),
        "dotnet pack Acacia.Sdk failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn write_isolated_nuget_config_for_test(isolated_home: &Path, feed_dir: &Path) {
    let nuget_dir = isolated_home.join(".nuget/NuGet");
    std::fs::create_dir_all(&nuget_dir).unwrap();
    let host_packages = std::env::var_os("NUGET_PACKAGES")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(|home| PathBuf::from(home).join(".nuget/packages"))
        })
        .filter(|path| path.is_dir());
    let fallback = host_packages
        .map(|path| {
            format!(
                "\n  <fallbackPackageFolders>\n    \
                 <add key=\"HostNuGetPackages\" value=\"{}\" />\n  \
                 </fallbackPackageFolders>",
                path.display()
            )
        })
        .unwrap_or_default();
    std::fs::write(
        nuget_dir.join("NuGet.Config"),
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<configuration>
  <packageSources>
    <clear />
    <add key="Acacia" value="{}" />
  </packageSources>{fallback}
</configuration>
"#,
            feed_dir.display()
        ),
    )
    .unwrap();
}

#[test]
#[ignore = "requires the pinned .NET SDK; run breadth.acacia-project.managed-output-exclusions"]
fn redirected_outputs_exclude_conventional_bin_and_obj_compile_items() {
    let dir = tempfile::tempdir().unwrap();
    let feed = dir.path().join("sdk-feed");
    let isolated_home = dir.path().join("home");
    let nuget_packages = isolated_home.join(".nuget/packages");
    std::fs::create_dir_all(&feed).unwrap();
    pack_local_acacia_sdk_for_test(&feed);
    write_isolated_nuget_config_for_test(&isolated_home, &feed);

    let project_path = dir.path().join("managed output exclusions");
    let scripts = project_path.join("assets/scripts/csharp");
    let entry = scripts.join("Game.csproj");
    let library = scripts.join("Core/Moment.Core.csproj");
    std::fs::create_dir_all(&project_path).unwrap();
    std::fs::write(
        project_path.join("acacia.toml"),
        "[project]\nname = \"managed-output-exclusions\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-script-cs\"]\n",
    )
    .unwrap();
    for csproj in [&entry, &library] {
        std::fs::create_dir_all(csproj.parent().unwrap()).unwrap();
        std::fs::write(
            csproj,
            r#"<Project Sdk="Acacia.Sdk">
  <PropertyGroup>
    <TargetFramework>net10.0</TargetFramework>
  </PropertyGroup>
</Project>"#,
        )
        .unwrap();
    }
    write_dotnet_global_json(&project_path).unwrap();
    let sdk_policy: serde_json::Value = serde_json::from_str(&pinned_project_global_json()).unwrap();
    let authored = [
        "Game.cs",
        "Properties/AssemblyInfo.cs",
        "Core/Core.cs",
        "Core/Properties/AssemblyInfo.cs",
        "binary/Keep.cs",
        "objects/Keep.cs",
    ];
    let generated = [
        "obj/Debug/net10.0/.NETCoreApp,Version=v10.0.AssemblyAttributes.cs",
        "obj/Debug/net10.0/Game.AssemblyInfo.cs",
        "bin/Debug/net10.0/Generated.cs",
        "Core/obj/Debug/net10.0/.NETCoreApp,Version=v10.0.AssemblyAttributes.cs",
        "Core/obj/Debug/net10.0/Moment.Core.AssemblyInfo.cs",
        "Core/bin/Release/net10.0/Generated.cs",
    ];
    for source in authored.iter().chain(&generated).chain(&["Tests/GameTests.cs"]) {
        let path = scripts.join(source);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            path,
            "[assembly: System.Reflection.AssemblyMetadata(\"fixture\", \"kept\")]\n",
        )
        .unwrap();
    }

    for csproj in [&library, &entry] {
        for test_assembly in [false, true] {
            let output = std::process::Command::new("dotnet")
                .current_dir(&project_path)
                .args(["msbuild", "-nologo", "-maxCpuCount:1", "-nodeReuse:false"])
                .arg(csproj)
                .arg("-getItem:Compile")
                .arg(
                    "-getProperty:BaseOutputPath,BaseIntermediateOutputPath,\
                     GenerateAssemblyInfo,GenerateTargetFrameworkAttribute,NETCoreSdkVersion",
                )
                .arg(format!("-p:AcaciaTestAssembly={test_assembly}"))
                .env("HOME", &isolated_home)
                .env("DOTNET_CLI_HOME", &isolated_home)
                .env("NUGET_PACKAGES", &nuget_packages)
                .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
                .env("DOTNET_NOLOGO", "1")
                .output()
                .expect("evaluate Acacia.Sdk with the .NET SDK");
            assert!(
                output.status.success(),
                "MSBuild evaluation failed for {} (test={test_assembly}):\n{}\n{}",
                csproj.display(),
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let evaluated: serde_json::Value =
                serde_json::from_slice(&output.stdout).expect("MSBuild Compile items and properties as JSON");
            let mut compile = evaluated["Items"]["Compile"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["Identity"].as_str().unwrap().replace('\\', "/"))
                .collect::<Vec<_>>();
            let mut expected = if csproj == &entry {
                authored.iter().map(|path| path.to_string()).collect::<Vec<_>>()
            } else {
                vec!["Core.cs".to_string(), "Properties/AssemblyInfo.cs".to_string()]
            };
            if test_assembly && csproj == &entry {
                expected.push("Tests/GameTests.cs".to_string());
            }
            compile.sort();
            expected.sort();
            assert_eq!(
                compile,
                expected,
                "Compile items for {} (test={test_assembly})",
                csproj.display()
            );
            let properties = &evaluated["Properties"];
            assert_eq!(
                properties["NETCoreSdkVersion"], sdk_policy["sdk"]["version"],
                "MSBuild must evaluate with Acacia's pinned SDK"
            );
            let output_subdir = if test_assembly { "project-tests" } else { "scripts" };
            for (property, directory) in [("BaseOutputPath", "bin"), ("BaseIntermediateOutputPath", "obj")] {
                let actual = PathBuf::from(properties[property].as_str().unwrap());
                let expected = acacia_paths::project_cache_dir(&project_path)
                    .join(output_subdir)
                    .join(directory)
                    .join(csproj.file_stem().unwrap());
                assert_eq!(actual, expected, "{property}");
            }
            for property in ["GenerateAssemblyInfo", "GenerateTargetFrameworkAttribute"] {
                assert_eq!(properties[property], "true", "{property}");
            }
        }
    }
    for source in generated {
        assert!(scripts.join(source).is_file(), "preserve existing {source}");
    }
}

#[test]
fn csharp_scaffold_uses_acacia_sdk_without_directory_build_props() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("sdk-scaffold-test");

    create_project_with_packages(
        &project_path,
        "sdk-scaffold-test",
        PackageScaffoldOptions {
            engine_packages: vec![
                "acacia-rendering3d".to_string(),
                "acacia-input".to_string(),
                "acacia-script-cs".to_string(),
            ],
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();

    assert!(!project_path.join("Directory.Build.props").exists());
    let csproj = std::fs::read_to_string(project_path.join("assets/scripts/csharp/SdkScaffoldTest.csproj")).unwrap();
    assert!(csproj.starts_with("<Project Sdk=\"Acacia.Sdk\">"), "{csproj}");
    let global_json = std::fs::read_to_string(project_path.join("global.json")).unwrap();
    assert_eq!(global_json, pinned_project_global_json());
    assert!(!acacia_paths::project_cache_dir(&project_path).join("input/layouts").exists());

    let settings_path = project_path.join("settings/project/input.acaciadata");
    let settings = std::fs::read_to_string(&settings_path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let schemes = settings["input"]["schemes"].as_table().unwrap();
    let declared = schemes
        .iter()
        .map(|(name, scheme)| (name, scheme.get("default").and_then(|item| item.as_bool())))
        .collect::<Vec<_>>();
    assert_eq!(
        declared,
        [("KeyboardMouse", Some(true)), ("Gamepad", None), ("Touch", None)]
    );
}

#[test]
fn editor_dll_beside_detects_sibling_editor_assembly() {
    let dir = tempfile::tempdir().unwrap();
    let engine_dll = dir.path().join("Acacia.Engine.dll");
    std::fs::write(&engine_dll, b"engine").unwrap();
    assert_eq!(editor_dll_beside(&engine_dll), None);

    let editor_dll = dir.path().join("Acacia.Editor.dll");
    std::fs::write(&editor_dll, b"editor").unwrap();
    assert_eq!(editor_dll_beside(&engine_dll), Some(editor_dll));
}
