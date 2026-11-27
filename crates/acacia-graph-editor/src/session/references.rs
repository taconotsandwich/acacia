//! What a graph's properties reach outside their document: the assets they hold,
//! and the values a property declares that those assets offer. The domain says
//! which assets to read and its editor reads them, so this knows neither.

use acacia_core::AssetId;
use acacia_graph::{
    GraphChoice, GraphDiagnostic, GraphDocument, GraphElementId, GraphNode, GraphValue,
    PropertyChoiceSource, PropertyDescriptor,
};

use super::schemas::GraphChoiceRequest;
use super::*;
use acacia_editor::presentation::options::asset_matches_kind;
use acacia_editor::state::AssetEntry;

type Answer = Option<Result<Vec<GraphChoice>, String>>;

impl<S: Borrow<EditorSession>> GraphSession<S> {
    /// The options of a sourced property: what the assets its node references
    /// offer. The value it holds is always among them and flagged `selected`.
    pub(super) fn sourced_options(
        &self,
        node: &GraphNode,
        declared: &PropertyDescriptor,
        source: &PropertyChoiceSource,
    ) -> Vec<GraphEnumOption> {
        let held = node
            .properties
            .get(&declared.reference.key)
            .and_then(choice_text);
        let choices = self
            .choice_request(node, source)
            .and_then(|request| self.graph().schemas.property_choices(&request))
            .and_then(Result::ok)
            .unwrap_or_default();
        let mut options: Vec<_> = choices
            .into_iter()
            .map(|choice| GraphEnumOption {
                selected: held.as_deref() == Some(choice.value.as_str()),
                label: choice.label,
                value: choice.value,
            })
            .collect();
        if let Some(held) = held.filter(|_| !options.iter().any(|option| option.selected)) {
            options.push(GraphEnumOption {
                selected: true,
                label: held.clone(),
                value: held,
            });
        }
        options
    }

    /// What the document alone cannot tell about what its nodes reference: an
    /// asset that is gone or of the wrong type, and a sourced value its assets no
    /// longer offer. The animator may run a graph the task does not name, so a
    /// value only warns; an asset that cannot resolve fails the import.
    pub(super) fn reference_diagnostics(&self, graph: &GraphDocument) -> Vec<GraphDiagnostic> {
        let Some(schema) = self.graph().schemas.get(&graph.domain.key) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut answers = Vec::<(GraphChoiceRequest, Answer)>::new();
        for node in &graph.nodes {
            let Some(kind) = schema.node_kind(&node.kind.key) else {
                continue;
            };
            for declared in &kind.properties {
                let problem = match &declared.choice_source {
                    Some(source) => self.choice_problem(node, declared, source, &mut answers),
                    None => self.asset_problem(node, declared),
                };
                if let Some(problem) = problem {
                    out.push(
                        problem
                            .with_element(GraphElementId::Node(node.id))
                            .with_property(declared.reference.clone()),
                    );
                }
            }
        }
        out
    }

    fn asset_problem(
        &self,
        node: &GraphNode,
        declared: &PropertyDescriptor,
    ) -> Option<GraphDiagnostic> {
        let held = match node.properties.get(&declared.reference.key)? {
            GraphValue::Asset(held) if held.asset != AssetId::NIL => held,
            _ => return None,
        };
        let id = held.asset.to_string();
        let name = &declared.display_name;
        let Some(asset) = self.referenced_asset(&id) else {
            return Some(GraphDiagnostic::error(
                "graph.asset_missing",
                format!("{name} references the asset {id}, which the project does not have"),
            ));
        };
        if asset.lifecycle_state == AssetLifecycleState::SourceMissing {
            return Some(GraphDiagnostic::error(
                "graph.asset_missing",
                format!(
                    "{name} references '{}', whose source is missing",
                    asset.name
                ),
            ));
        }
        // Until an import says what an asset is, its kind proves nothing.
        if asset.lifecycle_state != AssetLifecycleState::Imported {
            return None;
        }
        let expected = match declared.field_value() {
            Some(GraphValue::Asset(blank)) => blank.expected,
            _ => None,
        }
        .or_else(|| held.expected.clone())?;
        (!asset_matches_kind(asset, expected.key.as_str())).then(|| {
            GraphDiagnostic::error(
                "graph.asset_type",
                format!(
                    "{name} expects {}, but '{}' is {}",
                    expected.key, asset.name, asset.kind
                ),
            )
        })
    }

    fn choice_problem(
        &self,
        node: &GraphNode,
        declared: &PropertyDescriptor,
        source: &PropertyChoiceSource,
        answers: &mut Vec<(GraphChoiceRequest, Answer)>,
    ) -> Option<GraphDiagnostic> {
        let request = self.choice_request(node, source)?;
        let known = answers.iter().position(|(asked, _)| asked == &request);
        let index = known.unwrap_or_else(|| {
            let answer = self.graph().schemas.property_choices(&request);
            answers.push((request, answer));
            answers.len() - 1
        });
        let name = &declared.display_name;
        let held = node
            .properties
            .get(&declared.reference.key)
            .and_then(choice_text);
        match (answers[index].1.as_ref()?, held) {
            (Ok(_), None) => None,
            (Ok(choices), Some(held)) if choices.iter().any(|choice| choice.value == held) => None,
            (Ok(_), Some(held)) => Some(GraphDiagnostic::warning(
                "graph.choice_missing",
                format!("{name} holds '{held}', which the assets it reads from no longer offer"),
            )),
            (Err(error), _) => Some(GraphDiagnostic::warning(
                "graph.choice_unavailable",
                format!("{name} cannot read what its assets offer: {error}"),
            )),
        }
    }

    /// The question a sourced property asks; `None` while its node references
    /// no asset the project can read, when its value stays free text.
    fn choice_request(
        &self,
        node: &GraphNode,
        source: &PropertyChoiceSource,
    ) -> Option<GraphChoiceRequest> {
        let state = self.editor().editor_state();
        let files: Vec<_> = source
            .from
            .iter()
            .filter_map(|from| match node.properties.get(from)? {
                GraphValue::Asset(held) if held.asset != AssetId::NIL => {
                    let asset = self.referenced_asset(&held.asset.to_string())?;
                    project::asset_source_file(state, &asset.path)
                }
                _ => None,
            })
            .collect();
        if files.is_empty() {
            return None;
        }
        let filter = match &source.filter_from {
            Some(from) => node.properties.get(from).and_then(choice_text),
            None => source.filter.clone(),
        };
        Some(GraphChoiceRequest {
            domain: source.domain.clone(),
            source: source.source.clone(),
            filter,
            files,
        })
    }

    fn referenced_asset(&self, id: &str) -> Option<&AssetEntry> {
        self.editor()
            .editor_state()
            .assets()
            .iter()
            .find(|asset| asset.id == id)
    }
}

/// A sourced value as text. Nothing authored reads as no value.
fn choice_text(value: &GraphValue) -> Option<String> {
    match value {
        GraphValue::String(text) if !text.is_empty() => Some(text.clone()),
        GraphValue::U64(value) => Some(value.to_string()),
        GraphValue::I64(value) => Some(value.to_string()),
        _ => None,
    }
}
