acacia_editor_protocol::route_group! {
    pub enum UIRoute;
    pub static ROUTES;
    EDITOR_SESSION_ASSETS_CREATE_UI_DOCUMENT => CreateDocument {
        api: "Acacia.Editor.Session.Assets.CreateUIDocument",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-ui", operation: "CreateDocument" })),
        description: "Create a UI document asset at assets/ui/<name>.html from a default template, and register it. Returns the project-relative path.",
        arguments: [
            ("name", "string", true, "Asset file stem; written to assets/ui/<name>.html."),
        ],
        result: "string path",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::OpenProject, acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-ui")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets],
        notes: ["Errors if the name is invalid or assets/ui/<name>.html already exists."],
    }
    EDITOR_SESSION_CSS_ASSETS_SET_STYLESHEET_FIELD => SetCssStylesheetField {
        api: "Acacia.Editor.Session.CssAssets.SetStylesheetField",
        kind: Command,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-ui", operation: "SetCssStylesheetField" })),
        description: "Edit one selector or declaration value in a standalone CSS asset.",
        arguments: [
            ("asset", "string AssetId", true, "CSS asset id."),
            ("field", "string", true, "Stylesheet field: selector:<rule> or decl:<rule>:<declaration>."),
            ("value", "string", true, "Serialized selector or declaration value."),
        ],
        result: "command result",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::OpenProject],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets],
        notes: ["Errors when the asset is not a standalone .css asset, the field is unsupported, or the CSS source cannot be edited. Journaled for undo/redo and reimports the CSS asset."],
    }
    EDITOR_SESSION_UI_DOCUMENTS_SET_ELEMENT_FIELD => SetElementField {
        api: "Acacia.Editor.Session.UIDocuments.SetElementField",
        kind: Command,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-ui", operation: "SetElementField" })),
        description: "Edit one field of a UIDocument element identified by its required acacia-id.",
        arguments: [
            ("asset", "string AssetId", true, "UIDocument asset id."),
            ("element", "string", true, "Stable element id from the acacia-id attribute."),
            ("field", "string", true, "Element field: text, class, style, or attr:<name>."),
            ("value", "string", true, "Serialized field value."),
        ],
        result: "command result",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::OpenProject, acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-ui")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets],
        notes: ["Errors when the asset is not a UIDocument source, the document lacks stable element ids, the element is missing, the field is unsupported, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
    }
    EDITOR_SESSION_UI_DOCUMENTS_SET_STYLESHEET_FIELD => SetStylesheetField {
        api: "Acacia.Editor.Session.UIDocuments.SetStylesheetField",
        kind: Command,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-ui", operation: "SetStylesheetField" })),
        description: "Edit one selector or declaration value in a project-local CSS file linked from a UIDocument.",
        arguments: [
            ("asset", "string AssetId", true, "UIDocument asset id."),
            ("href", "string", true, "Stylesheet href exactly as authored in the UIDocument link tag."),
            ("field", "string", true, "Stylesheet field: selector:<rule> or decl:<rule>:<declaration>."),
            ("value", "string", true, "Serialized selector or declaration value."),
        ],
        result: "command result",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::OpenProject, acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-ui")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets],
        notes: ["Errors when the asset is not a UIDocument source, the href is not a project-local .css file, the stylesheet is missing, the field is unsupported, or the CSS source cannot be edited. Journaled for undo/redo and reimports the owning UIDocument asset."],
    }
    EDITOR_SESSION_UI_DOCUMENTS_SET_STYLE_PROPERTY => SetStyleProperty {
        api: "Acacia.Editor.Session.UIDocuments.SetStyleProperty",
        kind: Command,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-ui", operation: "SetStyleProperty" })),
        description: "Set one CSS property for a UIDocument element identified by its required acacia-id.",
        arguments: [
            ("asset", "string AssetId", true, "UIDocument asset id."),
            ("element", "string", true, "Stable element id from the acacia-id attribute."),
            ("property", "string", true, "CSS property name, for example width or background-color."),
            ("value", "string", true, "Serialized CSS value."),
        ],
        result: "command result",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::OpenProject, acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-ui")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets],
        notes: ["Resolves the element's active declaration and edits that source: inline style, embedded <style>, or linked project-local .css. If the property is missing, creates an explicit #id rule in the last editable stylesheet source. Errors when the element is missing, the property/value is invalid, or the element lacks an id needed for a new explicit rule. Journaled for undo/redo and reimports the owning UIDocument asset."],
    }
    EDITOR_SESSION_UI_DOCUMENTS_INSERT_ELEMENT_TEMPLATE => InsertElementTemplate {
        api: "Acacia.Editor.Session.UIDocuments.InsertElementTemplate",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-ui", operation: "InsertElementTemplate" })),
        description: "Insert one authored HTML/CSS UI element template into a UIDocument. The inserted element receives an explicit acacia-id and the matching CSS class/style block.",
        arguments: [
            ("asset", "string AssetId", true, "UIDocument asset id."),
            ("parent", "string", false, "Parent acacia-id. Empty or omitted inserts under <body>."),
            ("template", "string", true, "Template key: panel, label, button, image, or video."),
        ],
        result: "string inserted acacia-id",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::OpenProject, acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-ui")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets],
        notes: ["Errors when the asset is not a UIDocument source, the document lacks stable element ids, the parent element is missing, the template key is unknown, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
    }
    EDITOR_SESSION_UI_DOCUMENTS_PREPARE_AUTHORING_IDS => PrepareAuthoringIds {
        api: "Acacia.Editor.Session.UIDocuments.PrepareAuthoringIds",
        kind: Command,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(acacia_editor_protocol::routes::HostRoute::Package(acacia_editor_protocol::routes::PackageRoute { package: "acacia-ui", operation: "PrepareAuthoringIds" })),
        description: "Explicitly rewrite an imported UIDocument source to add stable acacia-id attributes for strict hierarchy authoring.",
        arguments: [
            ("asset", "string AssetId", true, "UIDocument asset id."),
        ],
        result: "command result",
        requirements: [acacia_editor_protocol::routes::RouteRequirement::OpenProject, acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-ui")],
        refresh: [acacia_editor_protocol::routes::RefreshTarget::Assets],
        notes: ["Errors when the asset is not a UIDocument source, existing acacia-id values are duplicated, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
    }
    EDITOR_SESSION_LIVE_DEBUGGER_INSPECT => LiveDebuggerInspect {
        api: "Acacia.Editor.Session.LiveDebugger.Inspect",
        kind: CommandValue,
        scope: Session,
        binding: acacia_editor_protocol::routes::RouteBinding::Host(
            acacia_editor_protocol::routes::HostRoute::Package(
                acacia_editor_protocol::routes::PackageRoute {
                    package: "acacia-ui",
                    operation: "LiveDebuggerInspect",
                },
            ),
        ),
        description: "Inspect live mounted UI canvases, element trees, interaction states, geometry, and \
            computed styles in the active Play session over InspectionTransport.",
        arguments: [
            ("canvas", "string", false, "Optional canvas entity UUID filter."),
            ("node", "integer", false, "Optional node index for detailed computed styles."),
            ("elementId", "string", false, "Optional acacia-id or HTML id fallback selector."),
            ("styleMode", "string", false, "Per-element computed style detail: non_initial, summary, or all."),
            ("styleFilter", "string", false, "Optional case-insensitive CSS property substring filter."),
            ("includeHidden", "boolean", false, "Whether hidden or display:none elements are included."),
        ],
        result: "object: { status: \"ok\", session, frame, canvases } | { status: \"unavailable\", reason, detail }",
        requirements: [
            acacia_editor_protocol::routes::RouteRequirement::OpenProject,
            acacia_editor_protocol::routes::RouteRequirement::EnginePackage("acacia-ui"),
        ],
        refresh: [],
        notes: [
            "Talks exclusively through the Play InspectionTransport domain acacia.ui and returns unavailable \
             when Play is not active.",
        ],
    }

}
const CREATE_ROUTES: acacia_editor_protocol::routes::PackageRouteGroup =
    acacia_editor_protocol::routes::PackageRouteGroup {
        order: 71,
        routes: ROUTES.split_at(1).0,
    };
const EDIT_ROUTES: acacia_editor_protocol::routes::PackageRouteGroup =
    acacia_editor_protocol::routes::PackageRouteGroup {
        order: 73,
        routes: ROUTES.split_at(1).1,
    };
const UNDOABLE: &[&str] = &[
    api::EDITOR_SESSION_CSS_ASSETS_SET_STYLESHEET_FIELD,
    api::EDITOR_SESSION_UI_DOCUMENTS_SET_ELEMENT_FIELD,
    api::EDITOR_SESSION_UI_DOCUMENTS_SET_STYLESHEET_FIELD,
    api::EDITOR_SESSION_UI_DOCUMENTS_SET_STYLE_PROPERTY,
    api::EDITOR_SESSION_UI_DOCUMENTS_INSERT_ELEMENT_TEMPLATE,
    api::EDITOR_SESSION_UI_DOCUMENTS_PREPARE_AUTHORING_IDS,
];

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(CREATE_ROUTES);
    registry.add(EDIT_ROUTES);
    registry.add(acacia_editor_protocol::routes::undoable::UndoableRoutes(UNDOABLE));
}
