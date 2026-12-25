//! The Animation Graph domain, whose schema, connection rule and validation
//! acacia-animation3d owns beside its compiler.

use std::path::{Path, PathBuf};

use acacia_animation3d::graph::authoring::{AnimationGraphSchema, graph_choices};
use acacia_animation3d::montage::MontageSource;
use acacia_editor_rs::graph_schema;
use acacia_graph::{
    ConnectionDecision, ConnectionEnd, GRAPH_SOURCE_TYPE, GraphChoice, GraphDiagnostics, GraphDocument, GraphSchema,
    GraphSchemaProvider, GraphSourceDocument, PropertyChoicesError,
};

#[derive(Default)]
pub struct AnimationGraph3D;

#[graph_schema("acacia.animation3d")]
impl GraphSchemaProvider for AnimationGraph3D {
    fn schema(&self) -> GraphSchema {
        AnimationGraphSchema::new().schema()
    }

    fn validate(&self, graph: &GraphDocument, out: &mut GraphDiagnostics) {
        AnimationGraphSchema::new().validate(graph, out);
    }

    fn connection_policy(
        &self,
        graph: &GraphDocument,
        output: ConnectionEnd<'_>,
        input: ConnectionEnd<'_>,
    ) -> ConnectionDecision {
        AnimationGraphSchema::new().connection_policy(graph, output, input)
    }

    fn property_choices(
        &self,
        source: &str,
        filter: Option<&str>,
        files: &[PathBuf],
    ) -> Result<Vec<GraphChoice>, PropertyChoicesError> {
        let mut choices = Vec::new();
        for file in files {
            for choice in file_choices(file, source, filter)? {
                if !choices.contains(&choice) {
                    choices.push(choice);
                }
            }
        }
        Ok(choices)
    }
}

/// What one referenced asset offers. A source it does not hold offers nothing,
/// since a task may read one source from assets of several types.
fn file_choices(file: &Path, source: &str, filter: Option<&str>) -> Result<Vec<GraphChoice>, PropertyChoicesError> {
    let parse_err = |source: Box<dyn std::error::Error + Send + Sync>| PropertyChoicesError::ParseAsset {
        path: file.to_path_buf(),
        source,
    };
    let text = std::fs::read_to_string(file).map_err(|source| PropertyChoicesError::ReadAsset {
        path: file.to_path_buf(),
        source,
    })?;
    let header: toml::Table = toml::from_str(&text).map_err(|error| parse_err(Box::new(error)))?;
    if header.get("type").and_then(toml::Value::as_str) == Some(GRAPH_SOURCE_TYPE) {
        let source_document =
            GraphSourceDocument::parse(text.as_bytes()).map_err(|error| parse_err(Box::new(error)))?;
        return graph_choices(source_document.graph(), source, filter).map_err(|error| parse_err(Box::new(error)));
    }
    let montage: MontageSource = toml::from_str(&text).map_err(|error| parse_err(Box::new(error)))?;
    montage.validate_header().map_err(|error| parse_err(Box::new(error)))?;
    let names: Vec<String> = match source {
        "slots" => vec![montage.montage.slot],
        "tags" => montage
            .montage
            .sections
            .into_iter()
            .flat_map(|section| section.events)
            .map(|event| event.name)
            .collect(),
        _ => Vec::new(),
    };
    Ok(names
        .into_iter()
        .map(|name| GraphChoice {
            value: name.clone(),
            label: name,
        })
        .collect())
}
