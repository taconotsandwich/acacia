//! End-to-end checks for C# importer `Analyze`, `AddSourceInput`,
//! `AddDependency`, `ReadDependency`, `AssetPath` and `SourceInputs`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use acacia_asset::ImporterSettings;
use acacia_binary::Value;

use super::{ImporterFixture, Project, read_output, write};

const ANALYZE_IMPORTER_SOURCE: &str = r#"
using System;
using System.IO;
using System.Text;
using Acacia.Editor.Assets;

namespace Fixture.Import;

[AssetImporter("acme.base-data", Version = FixtureVersion.Value, Extensions = new[] { ".base" })]
public sealed class BaseDataImporter : AssetImporter
{
    protected override void Import(AssetImportContext context)
    {
        var raw = File.ReadAllText(context.SourcePath).Trim();
        context.SetMain($"main:{raw}");
        context.Add("part", $"sub:{raw}");
    }
}

[AssetImporter("acme.derived-csv", Version = FixtureVersion.Value, Extensions = new[] { ".csv" })]
public sealed class DerivedCsvImporter : AssetImporter
{
    public string OptionalSidecar = "sidecar.txt";
    public string ExtraDep = "";

    protected override void Analyze(AssetImportAnalysisContext context)
    {
        var text = File.ReadAllText(context.SourcePath);
        if (!string.IsNullOrEmpty(OptionalSidecar))
        {
            context.AddSourceInput(OptionalSidecar);
        }

        foreach (var rawLine in text.Split('\n'))
        {
            var line = rawLine.Trim();
            if (line.StartsWith("input:", StringComparison.Ordinal))
            {
                context.AddSourceInput(line.Substring("input:".Length));
            }
            else if (line.StartsWith("dep:", StringComparison.Ordinal))
            {
                context.AddDependency(line.Substring("dep:".Length));
            }
        }

        if (!string.IsNullOrEmpty(ExtraDep))
        {
            context.AddDependency(ExtraDep);
        }
    }

    protected override void Import(AssetImportContext context)
    {
        var sb = new StringBuilder();
        sb.Append("asset=").Append(context.AssetPath);
        sb.Append(" inputs=").Append(context.SourceInputs.Count);
        foreach (var input in context.SourceInputs)
        {
            var name = Path.GetFileName(input);
            var body = File.Exists(input) ? File.ReadAllText(input).Trim() : "<missing>";
            sb.Append(' ').Append(name).Append('=').Append(body);
        }

        var text = File.ReadAllText(context.SourcePath);
        foreach (var rawLine in text.Split('\n'))
        {
            var line = rawLine.Trim();
            if (line.StartsWith("read:", StringComparison.Ordinal))
            {
                var target = line.Substring("read:".Length);
                var data = Encoding.UTF8.GetString(context.ReadDependency(target));
                sb.Append(" read(").Append(target).Append(")=").Append(data);
            }
        }

        context.SetMain(sb.ToString());
    }
}
"#;

#[test]
fn analyze_source_inputs_and_creating_missing_input_triggers_reimport() {
    let importer = ImporterFixture::build_source(1, ANALYZE_IMPORTER_SOURCE);
    let project = Project::new();
    let assets_dir = project.root.join("assets");
    let extra_abs = assets_dir.join("extra.txt");
    write(&extra_abs, "present");
    let sidecar_path = assets_dir.join("sidecar.txt");
    // Sidecar does not exist yet on the first import.
    assert!(!sidecar_path.exists());
    write(&project.source, &format!("input:{}\n", extra_abs.display()));

    let mut pipeline = project.pipeline(&importer);
    let first = pipeline
        .import_file(&project.source)
        .expect("import with existing absolute input and missing relative sidecar");
    assert!(first.executed);
    let out1 = read_output(&pipeline, first.asset_id);
    assert!(out1.contains("asset=assets/table.csv"), "{out1}");
    assert!(out1.contains("inputs=2"), "{out1}");
    assert!(out1.contains("extra.txt=present"), "{out1}");
    assert!(out1.contains("sidecar.txt=<missing>"), "{out1}");
    pipeline.save_state().expect("commit initial import");
    pipeline.load_state().expect("reload state before staleness check");

    assert!(
        pipeline.stale_assets().expect("stale check").is_empty(),
        "nothing is stale before sidecar is created"
    );

    // Creating the previously missing source input must make the asset stale and reimport it.
    write(&sidecar_path, "arrived");
    assert_eq!(
        pipeline.stale_assets().expect("stale check after sidecar creation"),
        vec![first.asset_id],
        "creating a declared non-existent source input must mark the asset stale"
    );
    let second = pipeline
        .import_file(&project.source)
        .expect("reimport after sidecar creation");
    assert!(second.executed);
    let out2 = read_output(&pipeline, second.asset_id);
    assert!(out2.contains("sidecar.txt=arrived"), "{out2}");

    // Settings edits are visible to Analyze as well as Import.
    let other_sidecar = assets_dir.join("alt_sidecar.txt");
    write(&other_sidecar, "alternate");
    let updated = ImporterSettings::new(BTreeMap::from([
        (
            "optional_sidecar".to_owned(),
            Value::String("alt_sidecar.txt".to_owned()),
        ),
        ("extra_dep".to_owned(), Value::String(String::new())),
    ]))
    .expect("valid settings");
    pipeline
        .configure_importer_settings(&project.source, updated)
        .expect("update optional_sidecar setting");
    let third = pipeline
        .import_file(&project.source)
        .expect("reimport with updated Analyze setting");
    assert!(third.executed);
    let out3 = read_output(&pipeline, third.asset_id);
    assert!(out3.contains("alt_sidecar.txt=alternate"), "{out3}");
    assert!(!out3.contains("sidecar.txt=arrived"), "{out3}");

    pipeline.shutdown().expect("stop worker");
}

#[test]
fn analyze_dependencies_read_main_and_subasset_and_reimport_on_upstream_change() {
    let importer = ImporterFixture::build_source(1, ANALYZE_IMPORTER_SOURCE);
    let project = Project::new();
    let base_source = project.root.join("assets/shared.base");
    write(&base_source, "v1");
    write(
        &project.source,
        "dep:assets/shared.base\ndep:assets/shared.base#part\nread:assets/shared.base\nread:assets/shared.base#part\n",
    );

    let mut pipeline = project.pipeline(&importer);
    let outcomes = pipeline
        .import_all()
        .expect("import_all resolves dependency order and reads main + sub-asset");
    let derived = outcomes
        .iter()
        .find(|o| Path::new(&o.source_path).ends_with("table.csv"))
        .expect("derived outcome");
    assert!(derived.executed);
    let out1 = read_output(&pipeline, derived.asset_id);
    assert!(out1.contains("read(assets/shared.base)=main:v1"), "{out1}");
    assert!(out1.contains("read(assets/shared.base#part)=sub:v1"), "{out1}");
    pipeline.save_state().expect("commit v1 batch");

    // Changing the upstream asset must trigger reimport of the dependent.
    write(&base_source, "v2");
    let outcomes2 = pipeline
        .import_all()
        .expect("reimport after upstream dependency changed");
    let derived2 = outcomes2
        .iter()
        .find(|o| Path::new(&o.source_path).ends_with("table.csv"))
        .expect("derived v2 outcome");
    assert!(derived2.executed, "upstream change must reimport dependent");
    let out2 = read_output(&pipeline, derived2.asset_id);
    assert!(out2.contains("read(assets/shared.base)=main:v2"), "{out2}");
    assert!(out2.contains("read(assets/shared.base#part)=sub:v2"), "{out2}");

    pipeline.shutdown().expect("stop worker");
}

#[test]
fn analyze_unknown_dependency_and_undeclared_read_fail_with_clear_messages() {
    let importer = ImporterFixture::build_source(1, ANALYZE_IMPORTER_SOURCE);
    let project = Project::new();
    let base_source = project.root.join("assets/shared.base");
    write(&base_source, "v1");

    let mut pipeline = project.pipeline(&importer);

    // 1. Declaring an unknown asset fails analysis and names the missing reference.
    write(&project.source, "dep:assets/does_not_exist.base\n");
    let missing_err = pipeline
        .import_all()
        .expect_err("declaring an unknown dependency must fail");
    assert!(
        missing_err.message().contains("assets/does_not_exist.base"),
        "error must name the unresolved asset reference: {missing_err}"
    );

    // 2. Reading an existing asset not declared in Analyze fails import and says so.
    write(&project.source, "read:assets/shared.base\n");
    let undeclared_err = pipeline
        .import_all()
        .expect_err("reading an undeclared dependency must fail");
    assert!(
        undeclared_err.message().contains("assets/shared.base")
            && undeclared_err.message().to_lowercase().contains("declar"),
        "error must name the asset and explain it was not declared: {undeclared_err}"
    );

    // Keep fs import used cleanly even if directory stays intact.
    assert!(fs::metadata(&base_source).is_ok());
    pipeline.shutdown().expect("stop worker");
}
