use super::PanelSurfaces;
use acacia_editor::presentation::inspector::InspectorTarget;

pub(super) fn set_inspector_target(surfaces: &PanelSurfaces, target: InspectorTarget) {
    let bridge = surfaces.bridge();
    let inspector = surfaces.inspector();
    bridge.set_has_inspector_selection(target.has_selection.into());
    bridge.set_inspector_target_id(target.id.into());
    bridge.set_inspector_target_name(target.name.into());
    inspector.set_inspector_target_kind(target.kind.into());
    inspector.set_inspector_target_data_type(target.data_type.into());
    inspector.set_inspector_target_icon(target.icon.into());
    inspector.set_inspector_target_source(target.source.into());
    bridge.set_inspector_target_type(target.target_type.into());
    bridge.set_inspector_can_rename(target.can_rename.into());
    inspector.set_inspector_has_enabled_toggle(target.has_enabled_toggle.into());
    inspector.set_inspector_target_enabled(target.enabled.into());
}
