use acacia_asset::{
    ImportRecord, ImportSourceInput, ImportTarget, ImporterImplementation, ManifestOutput,
};
use acacia_core::AssetId;

use crate::state::InspectorField;

use super::import_settings::ResolvedImporterBinding;

const ACTION_GROUP: &str = "Import Action";
const INPUT_GROUP: &str = "Import Inputs";
const OUTPUT_GROUP: &str = "Import Output";
const ARTIFACT_GROUP: &str = "Import Artifacts";

pub(super) fn inspector_fields(
    target: &ImportTarget,
    binding: Option<&ResolvedImporterBinding<'_>>,
    asset_id: AssetId,
    record: Option<&ImportRecord>,
) -> Vec<InspectorField> {
    let Some(record) = record else {
        return configured_action_fields(target, binding);
    };
    let output = record
        .outputs
        .iter()
        .find(|output| output.asset_id == asset_id)
        .expect("an import record resolved by output id contains that output");
    let action = &record.action;
    let importer = action.importer();

    let mut fields = vec![
        InspectorField::new(ACTION_GROUP, "Publication", "Published"),
        InspectorField::new(
            ACTION_GROUP,
            "Published Action SHA-256",
            action.sha256().to_string(),
        ),
        InspectorField::new(ACTION_GROUP, "Target", format_target(action.target())),
        InspectorField::new(ACTION_GROUP, "Importer", importer.importer_id()),
        InspectorField::new(ACTION_GROUP, "Algorithm", importer.algorithm_version()),
        InspectorField::new(ACTION_GROUP, "Variant", importer.action_variant()),
        InspectorField::new(ACTION_GROUP, "Package", importer.package_identity()),
        InspectorField::new(ACTION_GROUP, "Engine", importer.engine_identity()),
        InspectorField::new(
            ACTION_GROUP,
            "Implementation",
            format_implementation(importer.implementation()),
        ),
        InspectorField::new(
            INPUT_GROUP,
            "Primary Source",
            action.primary().source_key().to_string(),
        ),
        InspectorField::new(
            INPUT_GROUP,
            "Primary Source SHA-256",
            action.primary().content_sha256().to_string(),
        ),
        InspectorField::new(
            INPUT_GROUP,
            "Declared Source Inputs",
            format_source_inputs(action.source_inputs()),
        ),
        InspectorField::new(
            INPUT_GROUP,
            "Asset Dependencies",
            format_asset_dependencies(action.asset_dependencies()),
        ),
        InspectorField::new(
            OUTPUT_GROUP,
            "Selected Output",
            output.subasset.as_deref().unwrap_or("Primary"),
        ),
        InspectorField::new(OUTPUT_GROUP, "Type", &output.type_name),
        InspectorField::new(
            OUTPUT_GROUP,
            "Asset Id",
            format!("asset_id={}", output.asset_id),
        ),
        InspectorField::new(
            OUTPUT_GROUP,
            "Published Object SHA-256",
            output.object_sha256.to_string(),
        ),
        InspectorField::new(
            OUTPUT_GROUP,
            "Dependencies",
            format_output_dependencies(output),
        ),
        InspectorField::new(
            OUTPUT_GROUP,
            "Action Output Count",
            record.outputs.len().to_string(),
        ),
    ];
    if output.subasset.is_none() && record.outputs.len() > 1 {
        fields.extend(record.outputs.iter().map(|artifact| {
            InspectorField::new(
                ARTIFACT_GROUP,
                artifact.subasset.as_deref().unwrap_or("Primary"),
                format_artifact(artifact),
            )
        }));
    }
    fields
}

fn configured_action_fields(
    target: &ImportTarget,
    binding: Option<&ResolvedImporterBinding<'_>>,
) -> Vec<InspectorField> {
    let Some(binding) = binding else {
        return Vec::new();
    };
    let metadata = binding.catalog_entry.metadata();
    vec![
        InspectorField::new(ACTION_GROUP, "Publication", "Not published"),
        InspectorField::new(ACTION_GROUP, "Target", format_target(target)),
        InspectorField::new(ACTION_GROUP, "Importer", binding.importer_id),
        InspectorField::new(ACTION_GROUP, "Algorithm", &metadata.algorithm_version),
        InspectorField::new(ACTION_GROUP, "Package", &metadata.package),
        InspectorField::new(
            ACTION_GROUP,
            "Engine",
            binding.catalog_entry.engine_identity(),
        ),
        InspectorField::new(
            ACTION_GROUP,
            "Implementation",
            format_implementation(binding.catalog_entry.implementation()),
        ),
    ]
}

fn format_target(target: &ImportTarget) -> String {
    format!(
        "{}/{}; role={}; texture={}; max_texture_size={}",
        target.platform(),
        target.architecture(),
        target.role().as_str(),
        target.texture_format().as_str(),
        target.max_texture_size()
    )
}

fn format_implementation(implementation: &ImporterImplementation) -> String {
    match implementation {
        ImporterImplementation::BuiltIn => "Built-in".to_string(),
        ImporterImplementation::Native { library_sha256 } => {
            format!("Native; library_sha256={library_sha256}")
        }
        ImporterImplementation::Managed { assembly_sha256 } => {
            format!("Managed; assembly_sha256={assembly_sha256}")
        }
    }
}

fn format_source_inputs(inputs: &[ImportSourceInput]) -> String {
    if inputs.is_empty() {
        return "None".to_string();
    }
    inputs
        .iter()
        .map(|input| {
            let digest = input
                .content_sha256()
                .map(ToString::to_string)
                .unwrap_or_else(|| "missing".to_string());
            format!(
                "{} @ {}; claimed={}",
                input.source_key(),
                digest,
                input.is_claimed()
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn format_asset_dependencies(dependencies: &[acacia_asset::ImportAssetDependency]) -> String {
    if dependencies.is_empty() {
        return "None".to_string();
    }
    dependencies
        .iter()
        .map(|dependency| {
            let digest = dependency
                .object_sha256()
                .map(ToString::to_string)
                .unwrap_or_else(|| "missing".to_string());
            let references = if dependency.references().is_empty() {
                "none".to_string()
            } else {
                dependency.references().join(", ")
            };
            format!(
                "{} @ {}; references={references}",
                dependency.asset_id(),
                digest
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn format_output_dependencies(output: &ManifestOutput) -> String {
    if output.dependencies.is_empty() {
        "None".to_string()
    } else {
        output
            .dependencies
            .iter()
            .map(|dependency| format!("asset_id={dependency}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn format_artifact(output: &ManifestOutput) -> String {
    format!(
        "asset_id={}; type={}; object_sha256={}; dependencies={}",
        output.asset_id,
        output.type_name,
        output.object_sha256,
        format_output_dependencies(output)
    )
}
