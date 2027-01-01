//! End-to-end checks for C# importer settings schema, defaults, edits and
//! reconciliation across code changes.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use acacia_asset::{ImporterSettingType, ImporterSettings};
use acacia_binary::Value;

use crate::pipeline::{ImportPipeline, RegistryValidationMode};

use super::{ImporterFixture, Project, read_output};

const SETTINGS_IMPORTER_V1: &str = r#"
using System;
using System.Collections.Generic;
using Acacia.Editor.Assets;
using Acacia.Engine;

namespace Fixture.Import;

public enum ExportMode
{
    Fast,
    Best,
}

[Serializable]
public struct RowOptions
{
    public bool IncludeHeader;
    [Range(1, 32)]
    public int MaxRows;
}

[AssetImporter("acme.settings-csv", Version = FixtureVersion.Value, Extensions = new[] { ".csv" })]
public sealed class SettingsCsvImporter : AssetImporter
{
    private static string BuildPrefix() => "auto:" + (10 + 5);

    [InspectorName("Output Prefix")]
    [Tooltip("Prepended to the imported summary.")]
    public string Prefix = BuildPrefix();

    public ExportMode Mode = ExportMode.Fast;

    [Range(1, 10)]
    public int Limit = 3;

    [HideInInspector]
    public bool InternalFlag = true;

    public RowOptions Options = new() { IncludeHeader = true, MaxRows = 8 };

    public Dictionary<string, int> Weights = new() { ["$special"] = 4, ["base"] = 2 };

    protected override void Import(AssetImportContext context)
    {
        var special = Weights.TryGetValue("$special", out var w) ? w : -1;
        context.SetMain(
            $"prefix={Prefix} mode={Mode} limit={Limit} flag={InternalFlag} "
                + $"hdr={Options.IncludeHeader} max={Options.MaxRows} special={special}"
        );
    }
}
"#;

const RECONCILE_V1: &str = r#"
using Acacia.Editor.Assets;

namespace Fixture.Import;

public enum Kind
{
    Alpha,
    Beta,
}

[AssetImporter("acme.reconcile-csv", Version = FixtureVersion.Value, Extensions = new[] { ".csv" })]
public sealed class ReconcileImporter : AssetImporter
{
    public string OldLabel = "alpha";
    public Kind Selected = Kind.Alpha;

    protected override void Import(AssetImportContext context)
    {
        context.SetMain($"old={OldLabel} selected={Selected}");
    }
}
"#;

const RECONCILE_V2: &str = r#"
using Acacia.Editor.Assets;

namespace Fixture.Import;

public enum Kind
{
    Beta,
    Gamma,
}

[AssetImporter("acme.reconcile-csv", Version = FixtureVersion.Value, Extensions = new[] { ".csv" })]
public sealed class ReconcileImporter : AssetImporter
{
    public int NewCount = 5;
    public Kind Selected = Kind.Beta;

    protected override void Import(AssetImportContext context)
    {
        context.SetMain($"count={NewCount} selected={Selected}");
    }
}
"#;

#[test]
fn settings_schema_defaults_and_edits_round_trip_through_worker() {
    let importer = ImporterFixture::build_source(1, SETTINGS_IMPORTER_V1);
    let project = Project::new();
    let registry = project.registry(&importer);
    let entry = registry
        .catalog_entry_by_id("acme.settings-csv")
        .expect("settings importer is registered");
    let schema = entry.settings_schema();

    let prefix = schema.fields().get("prefix").expect("prefix field");
    assert_eq!(prefix.default_value(), &Value::String("auto:15".to_owned()));
    assert_eq!(prefix.label(), Some("Output Prefix"));
    assert_eq!(prefix.tooltip(), Some("Prepended to the imported summary."));
    assert!(!prefix.is_hidden());

    let mode = schema.fields().get("mode").expect("mode field");
    assert_eq!(
        mode.setting_type(),
        &ImporterSettingType::Choice {
            values: vec!["Fast".to_owned(), "Best".to_owned()],
        }
    );
    assert_eq!(mode.default_value(), &Value::String("Fast".to_owned()));

    let flag = schema.fields().get("internal_flag").expect("internal_flag field");
    assert!(flag.is_hidden());

    let mut pipeline = ImportPipeline::with_importer_registry(&project.root, registry, None);
    let first = pipeline
        .import_file(&project.source)
        .expect("import with non-constant defaults");
    assert!(first.executed);
    assert_eq!(
        read_output(&pipeline, first.asset_id),
        "prefix=auto:15 mode=Fast limit=3 flag=True hdr=True max=8 special=4"
    );
    pipeline.save_state().expect("commit default import");

    let edited = ImporterSettings::new([
        ("prefix", Value::String("custom".to_owned())),
        ("mode", Value::String("Best".to_owned())),
        ("limit", Value::Integer(7)),
        ("internal_flag", Value::Boolean(false)),
        (
            "options",
            Value::Table(BTreeMap::from([
                ("include_header".to_owned(), Value::Boolean(false)),
                ("max_rows".to_owned(), Value::Integer(16)),
            ])),
        ),
        (
            "weights",
            Value::Table(BTreeMap::from([("$special".to_owned(), Value::Integer(9))])),
        ),
    ])
    .expect("valid edited settings");
    pipeline
        .configure_importer_settings(&project.source, edited)
        .expect("update managed importer settings");
    assert_eq!(
        pipeline.stale_assets().expect("edited settings mark asset stale"),
        vec![first.asset_id]
    );
    let second = pipeline
        .import_file(&project.source)
        .expect("reimport with edited settings");
    assert!(second.executed);
    assert_eq!(
        read_output(&pipeline, second.asset_id),
        "prefix=custom mode=Best limit=7 flag=False hdr=False max=16 special=9"
    );

    pipeline.shutdown().expect("stop worker");
}

#[test]
fn settings_reconciliation_drops_incompatible_fields_and_warns_once() {
    let first = ImporterFixture::build_source(1, RECONCILE_V1);
    let second = ImporterFixture::build_source(2, RECONCILE_V2);
    let project = Project::new();

    let mut pipeline = project.pipeline(&first);
    pipeline.import_file(&project.source).expect("import v1");
    pipeline.save_state().expect("commit v1");
    pipeline.shutdown().expect("stop v1 worker");
    drop(pipeline);

    let warnings = Arc::new(Mutex::new(Vec::<String>::new()));
    let subscriber = WarnCaptureSubscriber {
        messages: Arc::clone(&warnings),
    };
    let mut pipeline = ImportPipeline::with_importer_registry_and_validation_mode(
        &project.root,
        project.registry(&second),
        None,
        RegistryValidationMode::TolerateUnbound,
    );
    acacia_tracing_test_support::with_subscriber(subscriber, || {
        pipeline
            .load_state()
            .expect("reconciling changed managed settings must not fail project load");
        let stale = pipeline.stale_assets().expect("check staleness after schema change");
        assert_eq!(stale.len(), 1);
        let outcome = pipeline
            .import_file(&project.source)
            .expect("reimport with reconciled defaults");
        assert!(outcome.executed);
        assert_eq!(read_output(&pipeline, outcome.asset_id), "count=5 selected=Beta");
        // Loading state a second time against the same registry must not repeat warnings.
        pipeline.save_state().expect("commit reconciled state");
        pipeline.load_state().expect("reload committed state");
    });

    let logged = warnings.lock().expect("captured warnings");
    let old_label_warns = logged
        .iter()
        .filter(|msg| msg.contains("assets/table.csv") && msg.contains("old_label"))
        .count();
    let selected_warns = logged
        .iter()
        .filter(|msg| msg.contains("assets/table.csv") && msg.contains("selected"))
        .count();
    assert_eq!(old_label_warns, 1, "old_label must warn exactly once: {logged:?}");
    assert_eq!(
        selected_warns, 1,
        "incompatible enum value must warn exactly once: {logged:?}"
    );
    assert!(
        !logged.iter().any(|msg| msg.contains("new_count")),
        "missing newly added field must silently take default without warning: {logged:?}"
    );

    pipeline.shutdown().expect("stop v2 worker");
}

const UNINITIALIZED_DEFAULTS_IMPORTER: &str = r#"
using System.Collections.Generic;
using Acacia.Editor.Assets;
using Acacia.Engine;

namespace Fixture.Import;

[Serializable]
public struct NestedNotes
{
    public string Note;
    public string[] Labels;
}

[AssetImporter("acme.null-defaults-csv", Version = FixtureVersion.Value, Extensions = new[] { ".csv" })]
public sealed class UninitializedDefaultsImporter : AssetImporter
{
    public string Prefix;
    public int[] Counts;
    public List<string> Tags;
    public Dictionary<string, int> Weights;
    public NestedNotes Notes = new();

    protected override void Import(AssetImportContext context)
    {
        context.SetMain(
            $"prefix='{Prefix}' counts={Counts.Length} tags={Tags.Count} "
                + $"weights={Weights.Count} note='{Notes.Note}' labels={Notes.Labels.Length}"
        );
    }
}
"#;

const NULL_OBJECT_DEFAULT_IMPORTER: &str = r#"
using Acacia.Editor.Assets;
using Acacia.Engine;

namespace Fixture.Import;

[Serializable]
public sealed class NestedBox
{
    public int Size = 1;
}

[AssetImporter("acme.null-object-csv", Version = FixtureVersion.Value, Extensions = new[] { ".csv" })]
public sealed class NullObjectDefaultImporter : AssetImporter
{
    public NestedBox Box;

    protected override void Import(AssetImportContext context) => context.SetMain($"size={Box.Size}");
}
"#;

#[test]
fn uninitialized_string_collection_and_map_settings_default_empty_while_null_object_fails() {
    let empty_defaults = ImporterFixture::build_source(1, UNINITIALIZED_DEFAULTS_IMPORTER);
    let project = Project::new();
    let registry = project.registry(&empty_defaults);
    let entry = registry
        .catalog_entry_by_id("acme.null-defaults-csv")
        .expect("importer with uninitialized string/collection/map defaults loads");
    let schema = entry.settings_schema();

    assert_eq!(
        schema.fields().get("prefix").expect("prefix").default_value(),
        &Value::String(String::new())
    );
    assert_eq!(
        schema.fields().get("counts").expect("counts").default_value(),
        &Value::Array(Vec::new())
    );
    assert_eq!(
        schema.fields().get("tags").expect("tags").default_value(),
        &Value::Array(Vec::new())
    );
    assert_eq!(
        schema.fields().get("weights").expect("weights").default_value(),
        &Value::Table(BTreeMap::new())
    );
    assert_eq!(
        schema.fields().get("notes").expect("notes").default_value(),
        &Value::Table(BTreeMap::from([
            ("note".to_owned(), Value::String(String::new())),
            ("labels".to_owned(), Value::Array(Vec::new())),
        ]))
    );

    let mut pipeline = ImportPipeline::with_importer_registry(&project.root, registry, None);
    let outcome = pipeline
        .import_file(&project.source)
        .expect("import with normalized empty defaults succeeds");
    assert_eq!(
        read_output(&pipeline, outcome.asset_id),
        "prefix='' counts=0 tags=0 weights=0 note='' labels=0"
    );
    pipeline.shutdown().expect("stop worker");

    let null_object = ImporterFixture::build_source(1, NULL_OBJECT_DEFAULT_IMPORTER);
    let initialization = project.initialization(&null_object, &[]);
    let error = crate::registry::ImporterRegistry::start_worker(
        &crate::test_support::fixture_worker_path(),
        &initialization,
        crate::ImportPreparationControl::default(),
    )
    .err()
    .expect("null object setting default must still fail worker startup")
    .to_string();
    assert!(
        error.contains("acme.null-object-csv") && error.contains("box") && error.contains("defaults to null"),
        "error should name importer, field and null default: {error}"
    );
}

struct WarnCaptureSubscriber {
    messages: Arc<Mutex<Vec<String>>>,
}

impl tracing::Subscriber for WarnCaptureSubscriber {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        *metadata.level() <= tracing::Level::WARN
    }

    fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        if *event.metadata().level() != tracing::Level::WARN {
            return;
        }
        let mut visitor = MessageVisitor(String::new());
        event.record(&mut visitor);
        self.messages.lock().expect("lock warnings").push(visitor.0);
    }

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}

struct MessageVisitor(String);

impl tracing::field::Visit for MessageVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.0 = value.to_owned();
        }
    }
}
