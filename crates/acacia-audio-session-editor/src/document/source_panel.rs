//! The panel of last resort: a document's source text, editable. It gives
//! every typed audio document a working editor until its module mounts a
//! richer panel, and a way out when a document no longer decodes.

use acacia_audio::engine::Validate;
use acacia_audio::{AudioConversionProfile, AudioStateGroup, AudioSurfaceMaterialDefinition};
use acacia_ui_api::UIEvent;

use super::check::{Diagnostic, DocumentCheck, asset_reference_diagnostics, parse_valid};
use super::panel::{AudioPanel, PanelError, PanelHost, PanelRegistration, action_text};

const SOURCE: &str = "audio-source-text";

acacia_editor_rs::package_asset!("document/source.html");

struct SourcePanel;

impl AudioPanel for SourcePanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        host.set_text(SOURCE, host.document.text())
    }

    fn action(&mut self, host: &mut PanelHost<'_>, event: &UIEvent) -> Result<(), PanelError> {
        if let Some(text) = action_text(event)? {
            host.document.set_text(text);
        }
        Ok(())
    }
}

const SOURCE_EVENT: PanelRegistration = PanelRegistration {
    id: "acacia-audio.source.acacia.audio.audioevent",
    title: "Source",
    data_type: "acacia.audio.audioevent",
    document: "package://acacia-audio/document/source.html",
    landmark: SOURCE,
    order: 1000,
    actions: &[SOURCE],
    make: || Box::new(SourcePanel),
};

const SOURCE_SNAPSHOT: PanelRegistration = PanelRegistration {
    id: "acacia-audio.source.acacia.audio.audiosnapshot",
    title: "Source",
    data_type: "acacia.audio.audiosnapshot",
    document: "package://acacia-audio/document/source.html",
    landmark: SOURCE,
    order: 1000,
    actions: &[SOURCE],
    make: || Box::new(SourcePanel),
};

const SOURCE_STATE_GROUP: PanelRegistration = PanelRegistration {
    id: "acacia-audio.source.acacia.audio.audiostategroup",
    title: "Source",
    data_type: "acacia.audio.audiostategroup",
    document: "package://acacia-audio/document/source.html",
    landmark: SOURCE,
    order: 1000,
    actions: &[SOURCE],
    make: || Box::new(SourcePanel),
};

const SOURCE_SURFACE_MATERIAL: PanelRegistration = PanelRegistration {
    id: "acacia-audio.source.acacia.audio.audiosurfacematerial",
    title: "Source",
    data_type: "acacia.audio.audiosurfacematerial",
    document: "package://acacia-audio/document/source.html",
    landmark: SOURCE,
    order: 1000,
    actions: &[SOURCE],
    make: || Box::new(SourcePanel),
};

const SOURCE_CONVERSION_PROFILE: PanelRegistration = PanelRegistration {
    id: "acacia-audio.source.acacia.audio.audioconversionprofile",
    title: "Source",
    data_type: "acacia.audio.audioconversionprofile",
    document: "package://acacia-audio/document/source.html",
    landmark: SOURCE,
    order: 1000,
    actions: &[SOURCE],
    make: || Box::new(SourcePanel),
};

const SOURCE_LANGUAGE_VARIANTS: PanelRegistration = PanelRegistration {
    id: "acacia-audio.source.acacia.audio.audiolanguagevariants",
    title: "Source",
    data_type: "acacia.audio.audiolanguagevariants",
    document: "package://acacia-audio/document/source.html",
    landmark: SOURCE,
    order: 1000,
    actions: &[SOURCE],
    make: || Box::new(SourcePanel),
};

const SOURCE_REFLECT_SETTINGS: PanelRegistration = PanelRegistration {
    id: "acacia-audio.source.acacia.audio.audioreflectsettings",
    title: "Source",
    data_type: "acacia.audio.audioreflectsettings",
    document: "package://acacia-audio/document/source.html",
    landmark: SOURCE,
    order: 1000,
    actions: &[SOURCE],
    make: || Box::new(SourcePanel),
};

const STATE_GROUP_CHECK: DocumentCheck = DocumentCheck {
    data_type: "acacia.audio.audiostategroup",
    check: check_state_group,
};

const SURFACE_MATERIAL_CHECK: DocumentCheck = DocumentCheck {
    data_type: "acacia.audio.audiosurfacematerial",
    check: check_surface_material,
};

const CONVERSION_PROFILE_CHECK: DocumentCheck = DocumentCheck {
    data_type: "acacia.audio.audioconversionprofile",
    check: check_conversion_profile,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(SOURCE_EVENT);
    registry.add(SOURCE_SNAPSHOT);
    registry.add(SOURCE_STATE_GROUP);
    registry.add(SOURCE_SURFACE_MATERIAL);
    registry.add(SOURCE_CONVERSION_PROFILE);
    registry.add(SOURCE_LANGUAGE_VARIANTS);
    registry.add(SOURCE_REFLECT_SETTINGS);
    registry.add(STATE_GROUP_CHECK);
    registry.add(SURFACE_MATERIAL_CHECK);
    registry.add(CONVERSION_PROFILE_CHECK);
}

fn check_state_group(text: &str) -> Vec<Diagnostic> {
    match parse_valid(text, AudioStateGroup::validate) {
        Ok(group) => asset_reference_diagnostics(group.asset_references()),
        Err(diagnostic) => vec![diagnostic],
    }
}

fn check_surface_material(text: &str) -> Vec<Diagnostic> {
    parse_valid(text, AudioSurfaceMaterialDefinition::validate)
        .err()
        .into_iter()
        .collect()
}

fn check_conversion_profile(text: &str) -> Vec<Diagnostic> {
    parse_valid(text, AudioConversionProfile::validate)
        .err()
        .into_iter()
        .collect()
}
