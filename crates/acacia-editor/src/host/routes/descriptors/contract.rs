use std::collections::BTreeMap;

use crate::host::{EditorHostValue, EDITOR_PROTOCOL_VERSION, EDITOR_ROUTE_SCHEMA_VERSION};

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
