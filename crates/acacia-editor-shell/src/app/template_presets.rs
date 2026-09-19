use slint::{ModelRc, SharedString, VecModel};

use crate::{EditorBridge, TemplatePresetRow};

/// Seed the New Project dialog's template options from bundled sample
/// metadata. The preset list is static engine data, not per-project state, so
/// -- it is seeded once at startup rather
/// than each time the dialog opens.
pub(super) fn seed_new_project_template_presets(bridge: &EditorBridge) {
    bridge.set_new_project_template_presets(template_preset_rows());
}

/// Build the Slint `TemplatePresetRow` model from the bundled template
/// presets (already sorted by `(order, id)`). Falls back to an empty model on
/// error (e.g. a malformed profile TOML), which renders the dialog with no
/// selectable template and lets the host draft’s matching
/// fallback surface a clear "choose a template" error on Confirm instead of
/// crashing the shell.
pub(super) fn template_preset_rows() -> ModelRc<TemplatePresetRow> {
    let presets = acacia_project::scaffold::bundled_template_presets().unwrap_or_else(|err| {
        eprintln!("acacia-editor-shell: loading sample template presets failed: {err}");
        Vec::new()
    });
    let rows = presets
        .into_iter()
        .map(|preset| TemplatePresetRow {
            id: SharedString::from(preset.id),
            label: SharedString::from(preset.label),
        })
        .collect::<Vec<_>>();
    ModelRc::new(VecModel::from(rows))
}
