//! The language document's panel: what one asset means in each language, and
//! which languages the project's documents leave to their reference.

use acacia_audio::engine::AssetReferences;
use acacia_audio::engine::Validate;
use std::collections::BTreeSet;

use acacia_audio::{AudioLanguageVariant, AudioLanguageVariantsDefinition};
use acacia_ui_api::UIEvent;
use serde::Deserialize;

use super::DeliveryTemplateError;
use acacia_audio_session_editor::document::{
    AudioPanel, Diagnostic, DocumentError, PanelError, PanelHost, action_text, asset_reference_diagnostics, host,
    parse_valid,
};
use acacia_audio_session_editor::{audio_panel, document_check};

pub const LANGUAGE_DATA_TYPE: &str = "acacia.audio.audiolanguagevariants";

const REFERENCE: &str = "language-reference";
const VARIANTS: &str = "language-variants";
const REFRESH: &str = "language-refresh";
const REPORT: &str = "language-report";

acacia_editor_rs::package_asset!("delivery/language.html");

audio_panel! {
    id: "acacia-audio.delivery.language",
    title: "Languages",
    data_type: LANGUAGE_DATA_TYPE,
    document: "package://acacia-audio/delivery/language.html",
    landmark: REFERENCE,
    order: 0,
    actions: &[REFERENCE, VARIANTS, REFRESH],
    make: || Box::new(LanguagePanel::default()),
}

document_check!(LANGUAGE_DATA_TYPE, check_language);

fn check_language(text: &str) -> Vec<Diagnostic> {
    match parse_valid(text, AudioLanguageVariantsDefinition::validate) {
        Ok(document) => asset_reference_diagnostics(document.asset_references()),
        Err(diagnostic) => vec![diagnostic],
    }
}

/// The text of a new document that means `reference` in every language, or why
/// it could not import.
pub fn language_template(reference: &str) -> Result<String, DeliveryTemplateError> {
    let reference = toml::Value::String(reference.to_owned());
    let text = format!("type = \"{LANGUAGE_DATA_TYPE}\"\nreference = {reference}\n");
    let document =
        parse_valid(&text, AudioLanguageVariantsDefinition::validate).map_err(DeliveryTemplateError::Validation)?;
    match asset_reference_diagnostics(document.asset_references())
        .into_iter()
        .next()
    {
        Some(diagnostic) => Err(DeliveryTemplateError::AssetReference(diagnostic)),
        None => Ok(text),
    }
}

/// `de=project://assets/de.wav, fr=project://assets/fr.wav`, the form the
/// variants field shows and takes.
fn format_variants(variants: &[AudioLanguageVariant]) -> String {
    variants
        .iter()
        .map(|variant| format!("{}={}", variant.language, variant.reference))
        .collect::<Vec<_>>()
        .join(", ")
}

fn parse_variants(text: &str) -> Result<Vec<AudioLanguageVariant>, String> {
    text.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let (language, reference) = entry
                .split_once('=')
                .ok_or_else(|| format!("'{entry}' is not language=reference."))?;
            Ok(AudioLanguageVariant {
                language: language.trim().to_owned(),
                reference: reference.trim().to_owned(),
            })
        })
        .collect()
}

/// The field `id` set from `text`. What could never import stops here, before
/// it reaches the document.
fn edited(
    document: &AudioLanguageVariantsDefinition,
    id: &str,
    text: &str,
) -> Result<AudioLanguageVariantsDefinition, String> {
    let mut document = document.clone();
    match id {
        REFERENCE => document.reference = text.trim().to_owned(),
        VARIANTS => document.variants = parse_variants(text)?,
        _ => return Err(format!("'{id}' is not a language field.")),
    }
    document.validate().map_err(|error| error.to_string())?;
    Ok(document)
}

/// Every language some document names, then each document short of one. A
/// document plays its reference in a language it does not name.
fn missing_language_lines(documents: &[(String, AudioLanguageVariantsDefinition)]) -> Vec<String> {
    let languages: BTreeSet<&str> = documents
        .iter()
        .flat_map(|(_, document)| &document.variants)
        .map(|variant| variant.language.as_str())
        .collect();
    if languages.is_empty() {
        return vec!["No document names a language yet.".to_owned()];
    }
    let mut lines = vec![format!(
        "Languages: {}",
        languages.iter().copied().collect::<Vec<_>>().join(", ")
    )];
    let start = lines.len();
    for (path, document) in documents {
        let missing: Vec<&str> = languages
            .iter()
            .copied()
            .filter(|language| !document.variants.iter().any(|variant| variant.language == *language))
            .collect();
        if !missing.is_empty() {
            lines.push(format!("{path}: missing {}", missing.join(", ")));
        }
    }
    if lines.len() == start {
        lines.push("Every document names them all.".to_owned());
    }
    lines
}

/// The project's language documents as last read from its files.
#[derive(Default)]
struct ProjectLanguages {
    documents: Vec<(String, AudioLanguageVariantsDefinition)>,
    /// A line for each that does not decode.
    unreadable: Vec<String>,
}

#[derive(Deserialize)]
struct Header {
    #[serde(rename = "type")]
    data_type: Option<String>,
}

fn read_project() -> Result<ProjectLanguages, DocumentError> {
    let mut project = ProjectLanguages::default();
    for asset in host::assets_under("assets")? {
        if !asset.path.ends_with(".acaciadata") {
            continue;
        }
        let Ok(text) = String::from_utf8(host::read_bytes(&asset.id)?) else {
            continue;
        };
        let is_language =
            toml::from_str::<Header>(&text).is_ok_and(|header| header.data_type.as_deref() == Some(LANGUAGE_DATA_TYPE));
        if !is_language {
            continue;
        }
        match toml::from_str(&text) {
            Ok(document) => project.documents.push((asset.path, document)),
            Err(error) => project.unreadable.push(format!("{}: {error}", asset.path)),
        }
    }
    Ok(project)
}

/// The report over the project, with `draft` standing in for the file at `path`.
fn report(project: &ProjectLanguages, path: &str, draft: AudioLanguageVariantsDefinition) -> String {
    let mut documents = project.documents.clone();
    match documents.iter_mut().find(|(other, _)| other == path) {
        Some((_, document)) => *document = draft,
        None => documents.push((path.to_owned(), draft)),
    }
    documents.sort_by(|left, right| left.0.cmp(&right.0));
    let mut lines = missing_language_lines(&documents);
    for (path, document) in &documents {
        lines.extend(
            asset_reference_diagnostics(document.asset_references())
                .into_iter()
                .map(|diagnostic| format!("{path}: {}", diagnostic.message)),
        );
    }
    lines.extend(project.unreadable.iter().cloned());
    lines.join("\n")
}

/// The project's documents are read once, and again on request: the panel is
/// one view of a project that other windows change.
#[derive(Default)]
struct LanguagePanel {
    project: Option<ProjectLanguages>,
}

impl AudioPanel for LanguagePanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let document: AudioLanguageVariantsDefinition = host.document.read()?;
        host.set_text(REFERENCE, &document.reference)?;
        host.set_text(VARIANTS, &format_variants(&document.variants))?;
        if self.project.is_none() {
            self.project = Some(read_project()?);
        }
        let project = self.project.get_or_insert_default();
        let report = report(project, host.document.path(), document);
        host.set_text(REPORT, &report)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: &UIEvent) -> Result<(), PanelError> {
        let id = action.authored_id();
        if id == REFRESH {
            if action.event_type() == "click" {
                self.project = None;
                self.present(host)?;
            }
            return Ok(());
        }
        let Some(text) = action_text(action)? else {
            return Ok(());
        };
        let document: AudioLanguageVariantsDefinition = host.document.read()?;
        match edited(&document, id, &text) {
            Ok(document) => {
                host.document
                    .stage(|draft: &mut AudioLanguageVariantsDefinition| *draft = document)?;
                self.present(host)
            }
            Err(message) => {
                host.document.report(Diagnostic::error(Some(id), message));
                Ok(())
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/delivery/language.rs"]
mod tests;
