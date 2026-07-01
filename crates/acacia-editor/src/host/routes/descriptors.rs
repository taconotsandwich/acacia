use std::collections::BTreeMap;

use super::super::{object, EditorHostValue, EDITOR_PROTOCOL_VERSION, EDITOR_ROUTE_SCHEMA_VERSION};

#[path = "descriptors/application.rs"]
mod application;
#[path = "descriptors/assets.rs"]
mod assets;
#[cfg(any(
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

type DescriptorProvider = fn(&str) -> Option<EditorHostValue>;

const DESCRIPTOR_PROVIDERS: &[DescriptorProvider] = &[
    headless::descriptor,
    application::descriptor,
    #[cfg(any(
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

pub(in crate::host) fn validate_route_descriptor_contract(
    descriptors: &[EditorHostValue],
) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    let mut route_ids = BTreeMap::<String, usize>::new();

    for (index, descriptor) in descriptors.iter().enumerate() {
        let Some(fields) = host_object_fields(descriptor) else {
            errors.push(format!("descriptor {index} is not an object"));
            continue;
        };

        let api = match host_string_field(fields, "api") {
            Some(api) if !api.is_empty() => api,
            _ => {
                errors.push(format!("descriptor {index} is missing api"));
                ""
            }
        };
        let route_id = match host_string_field(fields, "routeId") {
            Some(route_id) if !route_id.is_empty() => {
                *route_ids.entry(route_id.to_string()).or_insert(0) += 1;
                route_id
            }
            _ => {
                errors.push(format!("descriptor {index} is missing routeId"));
                ""
            }
        };
        if !api.is_empty() && !route_id.is_empty() && route_id != api {
            errors.push(format!(
                "descriptor {index} routeId {route_id:?} does not match api {api:?}"
            ));
        }

        match host_string_field(fields, "protocolVersion") {
            Some(EDITOR_PROTOCOL_VERSION) => {}
            Some(version) => errors.push(format!(
                "descriptor {index} protocolVersion {version:?} is unsupported"
            )),
            None => errors.push(format!("descriptor {index} is missing protocolVersion")),
        }
        match host_u64_field(fields, "schemaVersion") {
            Some(EDITOR_ROUTE_SCHEMA_VERSION) => {}
            Some(version) => errors.push(format!(
                "descriptor {index} schemaVersion {version} is unsupported"
            )),
            None => errors.push(format!("descriptor {index} is missing schemaVersion")),
        }

        let Some(lifecycle) = fields.get("lifecycle").and_then(host_object_fields) else {
            errors.push(format!("descriptor {index} is missing lifecycle"));
            continue;
        };
        match host_string_field(lifecycle, "stability") {
            Some("stable" | "experimental" | "deprecated") => {}
            Some(stability) => errors.push(format!(
                "descriptor {index} lifecycle stability {stability:?} is unsupported"
            )),
            None => errors.push(format!("descriptor {index} lifecycle is missing stability")),
        }
        if host_string_field(lifecycle, "since").is_none() {
            errors.push(format!("descriptor {index} lifecycle is missing since"));
        }
        if host_bool_field(lifecycle, "deprecated").is_none() {
            errors.push(format!(
                "descriptor {index} lifecycle is missing deprecated"
            ));
        }
        if !lifecycle.contains_key("replacedBy") {
            errors.push(format!(
                "descriptor {index} lifecycle is missing replacedBy"
            ));
        }
    }

    for (route_id, count) in route_ids {
        if count > 1 {
            errors.push(format!(
                "duplicate routeId {route_id:?} appears {count} times"
            ));
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn host_object_fields(value: &EditorHostValue) -> Option<&BTreeMap<String, EditorHostValue>> {
    match value {
        EditorHostValue::Object(fields) => Some(fields),
        _ => None,
    }
}

fn host_string_field<'a>(
    fields: &'a BTreeMap<String, EditorHostValue>,
    name: &str,
) -> Option<&'a str> {
    fields.get(name).and_then(EditorHostValue::as_str)
}

fn host_u64_field(fields: &BTreeMap<String, EditorHostValue>, name: &str) -> Option<u64> {
    fields.get(name).and_then(EditorHostValue::as_u64)
}

fn host_bool_field(fields: &BTreeMap<String, EditorHostValue>, name: &str) -> Option<bool> {
    fields.get(name).and_then(EditorHostValue::as_bool)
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
