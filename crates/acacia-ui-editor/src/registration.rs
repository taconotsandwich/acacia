use crate::session::{CssEditing, UiEditing};
use acacia_editor::package::{
    ASSET_INSPECTORS, ASSET_STRUCTURE_EDITING, ASSET_STRUCTURES, AssetInspectorProvider,
    AssetInspectorRows, AssetStructureAction, AssetStructureEditingProvider,
    AssetStructureProvider, INSPECTOR_ACTIONS, INSPECTOR_EDITS, InspectorActionProvider,
    InspectorEditProvider, NEW_ASSET_TEMPLATES, NEW_ASSETS, NewAssetProvider,
    NewAssetTemplateProvider,
};
use acacia_editor::presentation::asset_structure::{AssetStructureKind, AssetStructurePanel};
use acacia_editor::presentation::inspector::{InspectorPanel, InspectorRow, InspectorTarget};
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorPanelSnapshot;
const PACKAGE: &str = "acacia-ui";
#[linkme::distributed_slice(ASSET_STRUCTURES)]
static STRUCTURE: AssetStructureProvider = AssetStructureProvider {
    package: PACKAGE,
    panel: |snapshot| {
        let asset = acacia_editor::presentation::assets::selected_asset(snapshot)?;
        if crate::authoring_source::is_ui_document_asset(asset) {
            Some(crate::presentation::asset_structure::ui_document(
                snapshot, asset,
            ))
        } else if crate::authoring_source::is_css_stylesheet_asset(asset) {
            Some(crate::presentation::asset_structure::css_stylesheet(
                snapshot, asset,
            ))
        } else {
            None
        }
    },
    inspector_rows: |snapshot, selected| {
        crate::presentation::asset_inspector::css_asset_inspector_rows(snapshot, selected)
            .unwrap_or_default()
    },
};
#[linkme::distributed_slice(ASSET_INSPECTORS)]
static INSPECTOR: AssetInspectorProvider = AssetInspectorProvider {
    package: PACKAGE,
    target_asset: crate::presentation::ui_document::ui_document_target_asset,
    rows: inspector,
};
fn inspector(
    snapshot: &EditorPanelSnapshot,
    structure: &AssetStructurePanel,
) -> Option<AssetInspectorRows> {
    let view = &snapshot.presentation.inspector.asset_detail;
    let selection =
        if structure.kind == AssetStructureKind::Package("UI Document") && structure.authorable {
            acacia_editor::presentation::AssetElementSelection {
                asset_id: structure.asset_id.clone(),
                element_id: structure.selected_id.clone(),
            }
        } else {
            view.selection.clone()
        };
    let rows = crate::presentation::ui_document::ui_document_inspector_rows(
        snapshot,
        &selection.asset_id,
        &selection.element_id,
        view.collapsed,
    )?;
    let focused = rows.focused_element
        && structure.asset_id == rows.selected_asset_id
        && structure.selected_id == rows.selected_element_id;
    let target = focused.then(|| InspectorTarget {
        id: snapshot.inspector_target_id.clone(),
        name: rows.selected_element_label,
        source: if rows.selected_asset_path.is_empty() {
            format!("UI Document: {}", rows.selected_asset_name)
        } else {
            rows.selected_asset_path
        },
        target_type: "ui-element".into(),
        kind: "UI Element".into(),
        icon: "ui-document".into(),
        has_selection: true,
        enabled: true,
        ..InspectorTarget::default()
    });
    Some(AssetInspectorRows {
        rows: rows.rows,
        target,
        selection: acacia_editor::presentation::AssetElementSelection {
            asset_id: rows.selected_asset_id,
            element_id: rows.selected_element_id,
        },
        collapsed: view.collapsed,
        focused,
    })
}
#[linkme::distributed_slice(INSPECTOR_EDITS)]
static EDITS: InspectorEditProvider = InspectorEditProvider {
    package: PACKAGE,
    claims: |row| {
        matches!(
            row.editor_kind.as_str(),
            "ui-element-field" | "ui-stylesheet-field" | "css-stylesheet-field"
        ) || row.editor_kind.starts_with("ui-style-")
    },
    set: edit_field,
};
fn edit_field(
    session: &mut EditorSession,
    panel: &InspectorPanel,
    row: &InspectorRow,
    field: &str,
    value: &str,
) -> acacia_editor::session::EditorCommandResult {
    match row.editor_kind.as_str() {
        "ui-element-field" => {
            session
                .presentation_mut()
                .select_asset_element(&row.raw_value, &row.component);
            session.set_ui_document_element_field(&row.raw_value, &row.component, field, value)
        }
        "ui-stylesheet-field" => {
            session
                .presentation_mut()
                .select_asset_element(&row.raw_value, &panel.asset_selection.element_id);
            session.set_ui_document_stylesheet_field(&row.raw_value, &row.component, field, value)
        }
        "css-stylesheet-field" => {
            session
                .presentation_mut()
                .select_structure(&row.raw_value, field);
            session.set_css_stylesheet_field(&row.raw_value, field, value)
        }
        _ => {
            session
                .presentation_mut()
                .select_asset_element(&row.raw_value, &row.component);
            session.set_ui_document_style_property(&row.raw_value, &row.component, field, value)
        }
    }
}
#[linkme::distributed_slice(NEW_ASSETS)]
static NEW_DOCUMENT: NewAssetProvider = NewAssetProvider {
    package: PACKAGE,
    kind: "ui-document",
    create: <EditorSession as UiEditing>::create_ui_document,
    create_route: Some(crate::host::create_route),
};
#[linkme::distributed_slice(NEW_ASSET_TEMPLATES)]
static NEW_TEMPLATE: NewAssetTemplateProvider = NewAssetTemplateProvider {
    package: PACKAGE,
    kind: "ui-document",
    folder: "ui",
    name: |_, _| Some("UIDocument".into()),
    create: |session, _, name| session.create_ui_document(name),
};
#[linkme::distributed_slice(ASSET_STRUCTURE_EDITING)]
static STRUCTURE_EDITS: AssetStructureEditingProvider = AssetStructureEditingProvider {
    package: PACKAGE,
    kind: "UI Document",
    move_element: <EditorSession as UiEditing>::move_ui_element,
    rename_element: <EditorSession as UiEditing>::rename_ui_element_id,
    edit: |session, asset, action| match action {
        AssetStructureAction::Insert { parent, template } => {
            session
                .insert_ui_document_template(asset, parent, template)
                .0
        }
        AssetStructureAction::Duplicate(element) => session.duplicate_ui_element(asset, element).0,
        AssetStructureAction::Delete(element) => session.delete_ui_element(asset, element),
    },
};
#[linkme::distributed_slice(INSPECTOR_ACTIONS)]
static ACTIONS: InspectorActionProvider = InspectorActionProvider {
    package: PACKAGE,
    action: |session, row, action| {
        (action == "prepare-authoring-ids" && row.editor_kind == "ui-authoring-action-row")
            .then(|| session.prepare_ui_document_authoring_ids(&row.raw_value))
    },
};

#[linkme::distributed_slice(acacia_editor::package::ASSET_SOURCES)]
static SOURCE: acacia_editor::package::AssetSourceProvider =
    acacia_editor::package::AssetSourceProvider {
        package: PACKAGE,
        kind: "ui-document",
        path: crate::authoring_source::ui_document_source_path,
    };
