use super::super::{object, EditorHostValue, EDITOR_PROTOCOL_VERSION, EDITOR_ROUTE_SCHEMA_VERSION};

#[path = "descriptors/application.rs"]
mod application;
#[path = "descriptors/assets.rs"]
mod assets;
#[cfg(any(
    feature = "editor-package-acacia-graph",
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d",
    feature = "editor-package-acacia-render",
    feature = "editor-package-acacia-render3d"
))]
#[path = "descriptors/authoring.rs"]
mod authoring;
#[path = "descriptors/build.rs"]
mod build;
#[path = "descriptors/catalog.rs"]
mod catalog;
#[path = "descriptors/contract.rs"]
mod contract;
#[path = "descriptors/diagnostics.rs"]
mod diagnostics;
#[path = "descriptors/headless.rs"]
mod headless;
#[path = "descriptors/inspection.rs"]
mod inspection;
#[path = "descriptors/jobs.rs"]
mod jobs;
#[path = "descriptors/launcher.rs"]
mod launcher;
#[path = "descriptors/packages.rs"]
mod packages;
#[path = "descriptors/undo.rs"]
mod undo;
#[path = "descriptors/world.rs"]
mod world;
#[path = "descriptors/world_document.rs"]
mod world_document;

pub(in crate::host) use catalog::SUPPORTED_ROUTES;
pub(in crate::host) use contract::validate_route_descriptor_contract;

type DescriptorProvider = fn(&str) -> Option<EditorHostValue>;

const DESCRIPTOR_PROVIDERS: &[DescriptorProvider] = &[
    headless::descriptor,
    application::descriptor,
    #[cfg(any(
        feature = "editor-package-acacia-graph",
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d",
        feature = "editor-package-acacia-render",
        feature = "editor-package-acacia-render3d"
    ))]
    authoring::descriptor,
    world_document::descriptor,
    build::descriptor,
    packages::descriptor,
    launcher::descriptor,
    assets::descriptor,
    undo::descriptor,
    world::descriptor,
    inspection::descriptor,
    diagnostics::descriptor,
    jobs::descriptor,
];

pub(in crate::host) fn route_descriptor_value(route: &str) -> Option<EditorHostValue> {
    DESCRIPTOR_PROVIDERS
        .iter()
        .find_map(|descriptor| descriptor(route))
}

pub(in crate::host) fn route_descriptor(
    route: &str,
    kind: &'static str,
    description: &'static str,
    arguments: Vec<EditorHostValue>,
    returns: &'static str,
    notes: Vec<&'static str>,
) -> EditorHostValue {
    let expects_result = kind != "command";
    object([
        ("api", route.to_string().into()),
        ("routeId", route.to_string().into()),
        ("protocolVersion", EDITOR_PROTOCOL_VERSION.into()),
        ("schemaVersion", EDITOR_ROUTE_SCHEMA_VERSION.into()),
        ("kind", kind.into()),
        ("description", description.into()),
        (
            "lifecycle",
            object([
                ("stability", "stable".into()),
                ("since", "0.1.0".into()),
                ("deprecated", false.into()),
                ("replacedBy", EditorHostValue::Null),
            ]),
        ),
        (
            "request",
            object([
                ("api", route.to_string().into()),
                ("expectsResult", expects_result.into()),
                ("arguments", EditorHostValue::List(arguments)),
            ]),
        ),
        (
            "response",
            object([
                ("value", returns.into()),
                (
                    "error",
                    "null on success; otherwise object { kind: string, message: string }".into(),
                ),
                ("message", "string command/status message".into()),
                ("refreshHints", "list<string>".into()),
            ]),
        ),
        (
            "notes",
            EditorHostValue::List(
                notes
                    .into_iter()
                    .map(|note| note.to_string().into())
                    .collect(),
            ),
        ),
    ])
}

fn route_arg(
    name: &'static str,
    ty: &'static str,
    required: bool,
    description: &'static str,
) -> EditorHostValue {
    object([
        ("name", name.into()),
        ("type", ty.into()),
        ("required", required.into()),
        ("description", description.into()),
    ])
}
