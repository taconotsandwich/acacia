//! End-to-end checks for C# importers emitting `AcaciaDataAsset` outputs,
//! byte-for-byte parity with `.acaciadata`, runtime loading through
//! `DataBridge`, and refusal of editor-assembly data types.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{Sha256Digest, hash_file};

use super::{ImporterFixture, Project, dotnet_build, managed_editor_dir, source_generator_dll, write};

const GAME_DATA_SOURCE: &str = r#"
using System;
using System.IO;
using System.Text;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;

namespace Fixture.GameData;

public interface IWeaponEffect { }

[Serializable]
public sealed class FireEffect : IWeaponEffect
{
    public int Dps;
}

[Serializable]
public struct WeaponBonus
{
    public string Element;
    public float Multiplier;
}

public sealed class WeaponData : AcaciaDataAsset
{
    public string DisplayName = "";
    public int Damage;
    public float Speed;
    public WeaponBonus Bonus = new() { Element = "", Multiplier = 1.0f };
    [Reference]
    public IWeaponEffect? Effect;
}

public sealed class WeaponModData : AcaciaDataAsset
{
    public string Label = "";
    public int ExtraDamage;
}

public static class Program
{
    public static unsafe int Main(string[] args)
    {
        if (args.Length != 2)
        {
            Console.Error.WriteLine("expected <main-bytes-path> <mod-bytes-path>");
            return 2;
        }

        var mainBytes = File.ReadAllBytes(args[0]);
        var modBytes = File.ReadAllBytes(args[1]);

        var mainId = AssetId.New();
        var mainIdBytes = Encoding.UTF8.GetBytes(mainId.Value.ToString("D"));
        int rc1;
        fixed (byte* idPtr = mainIdBytes)
        fixed (byte* dataPtr = mainBytes)
        {
            rc1 = DataBridge.InvokeLoadDataAsset(
                (nint)idPtr,
                mainIdBytes.Length,
                0UL,
                (nint)dataPtr,
                mainBytes.Length
            );
        }
        if (rc1 != 0)
        {
            Console.Error.WriteLine($"InvokeLoadDataAsset(main) returned {rc1}");
            return 10;
        }
        if (!Assets.TryGetLoaded<WeaponData>(new AssetRef<WeaponData>(mainId), out var weaponHandle))
        {
            Console.Error.WriteLine("WeaponData was not loaded into DataBridge cache");
            return 20;
        }
        using var _weaponHandle = weaponHandle;
        var weapon = weaponHandle.Asset;
        if (weapon.DisplayName != "Sunblade"
            || weapon.Damage != 42
            || Math.Abs(weapon.Speed - 1.5f) > 1e-6f
            || weapon.Bonus.Element != "Fire"
            || Math.Abs(weapon.Bonus.Multiplier - 1.25f) > 1e-6f
            || weapon.Effect is not FireEffect fire
            || fire.Dps != 9)
        {
            Console.Error.WriteLine(
                $"WeaponData mismatch: name={weapon.DisplayName} dmg={weapon.Damage} speed={weapon.Speed} "
                    + $"bonus={weapon.Bonus.Element}/{weapon.Bonus.Multiplier} effect={weapon.Effect}"
            );
            return 21;
        }

        var modId = AssetId.New();
        var modIdBytes = Encoding.UTF8.GetBytes(modId.Value.ToString("D"));
        int rc2;
        fixed (byte* idPtr = modIdBytes)
        fixed (byte* dataPtr = modBytes)
        {
            rc2 = DataBridge.InvokeLoadDataAsset(
                (nint)idPtr,
                modIdBytes.Length,
                0UL,
                (nint)dataPtr,
                modBytes.Length
            );
        }
        if (rc2 != 0)
        {
            Console.Error.WriteLine($"InvokeLoadDataAsset(mod) returned {rc2}");
            return 30;
        }
        if (!Assets.TryGetLoaded<WeaponModData>(new AssetRef<WeaponModData>(modId), out var modHandle))
        {
            Console.Error.WriteLine("WeaponModData was not loaded into DataBridge cache");
            return 40;
        }
        using var _modHandle = modHandle;
        var mod = modHandle.Asset;
        if (mod.Label != "Ruby" || mod.ExtraDamage != 7)
        {
            Console.Error.WriteLine($"WeaponModData mismatch: label={mod.Label} extra={mod.ExtraDamage}");
            return 41;
        }

        return 0;
    }
}
"#;

const DATA_IMPORTER_SOURCE: &str = r#"
using System;
using System.IO;
using Acacia.Editor.Assets;
using Acacia.Engine;
using Fixture.GameData;

namespace Fixture.Import;

public sealed class EditorOnlySecretData : AcaciaDataAsset
{
    public int Secret = 1;
}

[AssetImporter("acme.weapon-csv", Version = FixtureVersion.Value, Extensions = new[] { ".wdat" })]
public sealed class WeaponCsvImporter : AssetImporter
{
    protected override void Import(AssetImportContext context)
    {
        var mode = File.ReadAllText(context.SourcePath).Trim();
        if (mode == "editor-type")
        {
            context.SetMain(new EditorOnlySecretData { Secret = 7 });
            return;
        }

        // Deliberately typed as the base AcaciaDataAsset so runtime type dispatch is exercised.
        AcaciaDataAsset main = new WeaponData
        {
            DisplayName = "Sunblade",
            Damage = 42,
            Speed = 1.5f,
            Bonus = new WeaponBonus { Element = "Fire", Multiplier = 1.25f },
            Effect = new FireEffect { Dps = 9 },
        };
        AcaciaDataAsset sub = new WeaponModData { Label = "Ruby", ExtraDamage = 7 };
        context.SetMain(main);
        context.Add("mod", sub);
    }
}
"#;

const EQUIVALENT_ACACIADATA_TOML: &str = r#"type = "WeaponData"
display_name = "Sunblade"
damage = 42
speed = 1.5

[bonus]
element = "Fire"
multiplier = 1.25

[effect]
type = "Fixture.GameData.FireEffect"
dps = 9
"#;

fn build_game_data_and_importer() -> (tempfile::TempDir, PathBuf, ImporterFixture) {
    let dir = tempfile::tempdir().expect("create data-asset fixture workspace");
    let editor_dir = managed_editor_dir();
    let engine_dll = editor_dir.join("Acacia.Engine.dll");
    let generator_dll = source_generator_dll();

    let game_dir = dir.path().join("game_data");
    fs::create_dir_all(&game_dir).expect("create game data dir");
    let game_csproj = game_dir.join("game_data.csproj");
    let hashing_dll = editor_dir.join("System.IO.Hashing.dll");
    let hashing_ref = if hashing_dll.is_file() {
        format!(
            "    <Reference Include=\"System.IO.Hashing\">\n      \
             <HintPath>{}</HintPath>\n      \
             <Private>true</Private>\n    </Reference>\n",
            hashing_dll.display()
        )
    } else {
        String::new()
    };
    write(
        &game_csproj,
        &format!(
            "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    \
             <OutputType>Exe</OutputType>\n    \
             <TargetFramework>net10.0</TargetFramework>\n    \
             <AssemblyName>fixture_game_data</AssemblyName>\n    \
             <Nullable>enable</Nullable>\n    \
             <AllowUnsafeBlocks>true</AllowUnsafeBlocks>\n    \
             <GenerateDocumentationFile>false</GenerateDocumentationFile>\n  \
             </PropertyGroup>\n  <ItemGroup>\n    \
             <Reference Include=\"Acacia.Engine\">\n      \
             <HintPath>{}</HintPath>\n      \
             <Private>true</Private>\n    </Reference>\n{}\
             <Analyzer Include=\"{}\" />\n  </ItemGroup>\n</Project>\n",
            engine_dll.display(),
            hashing_ref,
            generator_dll.display()
        ),
    );
    write(&game_dir.join("GameData.cs"), GAME_DATA_SOURCE);
    dotnet_build(&game_csproj, &game_dir, &[]);
    let game_dll = game_dir
        .join("bin/Debug/net10.0/fixture_game_data.dll")
        .canonicalize()
        .expect("game data dll");

    let imp_dir = dir.path().join("importer");
    fs::create_dir_all(&imp_dir).expect("create importer dir");
    let imp_csproj = imp_dir.join("importer.csproj");
    let mut references = Vec::new();
    for entry in fs::read_dir(&editor_dir).expect("read editor dir").flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "dll")
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("Acacia."))
        {
            let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
            references.push(format!(
                "    <Reference Include=\"{name}\">\n      \
                 <HintPath>{}</HintPath>\n      \
                 <Private>false</Private>\n    </Reference>",
                path.display()
            ));
        }
    }
    references.push(format!(
        "    <Reference Include=\"fixture_game_data\">\n      \
         <HintPath>{}</HintPath>\n      \
         <Private>true</Private>\n    </Reference>",
        game_dll.display()
    ));
    references.sort();
    write(
        &imp_csproj,
        &format!(
            "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    \
             <TargetFramework>net10.0</TargetFramework>\n    \
             <AssemblyName>weapon_importer_fixture</AssemblyName>\n    \
             <Nullable>enable</Nullable>\n    \
             <ImplicitUsings>enable</ImplicitUsings>\n    \
             <GenerateDocumentationFile>false</GenerateDocumentationFile>\n  \
             </PropertyGroup>\n  <ItemGroup>\n{}\n    <Analyzer Include=\"{}\" />\n  </ItemGroup>\n</Project>\n",
            references.join("\n"),
            generator_dll.display()
        ),
    );
    write(&imp_dir.join("WeaponImporter.cs"), DATA_IMPORTER_SOURCE);
    write(
        &imp_dir.join("FixtureVersion.cs"),
        "namespace Fixture.Import;\ninternal static class FixtureVersion { public const string Value = \"1\"; }\n",
    );
    dotnet_build(&imp_csproj, &imp_dir, &[]);
    let imp_dll = imp_dir
        .join("bin/Debug/net10.0/weapon_importer_fixture.dll")
        .canonicalize()
        .expect("importer dll");
    let sha256: Sha256Digest = hash_file(&imp_dll).expect("hash importer dll");

    let fixture = ImporterFixture {
        _dir: tempfile::tempdir().expect("holder"),
        path: imp_dll,
        sha256,
    };
    (dir, game_dll, fixture)
}

#[test]
fn data_asset_outputs_match_acaciadata_bytes_load_in_runtime_and_refuse_editor_types() {
    let (_workspace_guard, game_dll, importer) = build_game_data_and_importer();
    let project = Project::new();
    let wdat_source = project.root.join("assets/sword.wdat");
    let toml_source = project.root.join("assets/sword.acaciadata");
    write(&wdat_source, "valid");
    write(&toml_source, EQUIVALENT_ACACIADATA_TOML);

    let mut pipeline = project.pipeline(&importer);
    let managed_outcome = pipeline
        .import_file(&wdat_source)
        .expect("import game data assets from managed importer");
    assert!(managed_outcome.executed);
    let main_artifact = managed_outcome
        .artifacts
        .iter()
        .find(|a| a.subasset.is_none())
        .expect("main artifact");
    assert_eq!(main_artifact.type_name, "WeaponData");
    let mod_artifact = managed_outcome
        .artifacts
        .iter()
        .find(|a| a.subasset.as_deref() == Some("mod"))
        .expect("mod sub-asset");
    assert_eq!(mod_artifact.type_name, "WeaponModData");

    let toml_outcome = pipeline
        .import_file(&toml_source)
        .expect("import equivalent .acaciadata file");
    assert!(toml_outcome.executed);
    assert_eq!(toml_outcome.artifacts[0].type_name, "WeaponData");

    let main_path = pipeline
        .output_path(main_artifact.asset_id)
        .expect("main path")
        .expect("main exists");
    let mod_path = pipeline
        .output_path(mod_artifact.asset_id)
        .expect("mod path")
        .expect("mod exists");
    let managed_main_bytes = fs::read(&main_path).expect("read managed main bytes");
    let toml_bytes = fs::read(
        pipeline
            .output_path(toml_outcome.asset_id)
            .expect("toml path")
            .expect("toml exists"),
    )
    .expect("read toml bytes");
    assert_eq!(
        managed_main_bytes, toml_bytes,
        "managed AcaciaDataAsset output must produce byte-for-byte identical AVAL to .acaciadata"
    );

    // Load the imported bytes in a pure game runtime process (Acacia.Engine + game_dll, no Acacia.Editor)
    // and verify every field matches.
    verify_in_runtime(&game_dll, &main_path, &mod_path);

    // Editor-assembly AcaciaDataAsset must be refused with a clear message.
    write(&wdat_source, "editor-type");
    let failure = pipeline
        .import_file(&wdat_source)
        .expect_err("data asset declared in an editor assembly must be refused");
    assert!(
        failure.message().contains("EditorOnlySecretData") && failure.message().contains("editor assembly"),
        "error must name the editor-assembly data type: {failure}"
    );

    pipeline.shutdown().expect("stop worker");
}

fn verify_in_runtime(game_dll: &Path, main_path: &Path, mod_path: &Path) {
    let sdk = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default()).expect("pinned sdk");
    let output = sdk
        .command_in(game_dll.parent().expect("game dir"))
        .arg(game_dll)
        .arg(main_path)
        .arg(mod_path)
        .output()
        .expect("run game runtime verifier");
    assert!(
        output.status.success(),
        "runtime DataBridge load & field check failed ({}):\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
