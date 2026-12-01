use serde_json::{Value, json};

use super::{
    super::{EditorProjectError, TweenDocument, invalid},
    Fields,
};

pub(super) fn fields(fields: &mut Fields<'_>, node: &Value) {
    let target = &node["target"];
    let source = target.get("source");
    let binding = source.unwrap_or(target);
    fields.value(
        "Target binding",
        if source.is_some() {
            "/target/source/name"
        } else {
            "/target/name"
        },
        &binding["name"],
    );
    if !node["to"].as_object().is_some_and(|map| map.contains_key("float")) {
        return;
    }
    let kind = match target["source_shape"].as_str() {
        None => 0,
        Some("vec2") => 1,
        Some("vec3") => 2,
        Some(_) => unreachable!("validated source shape"),
    };
    fields.options(
        "Binding type",
        "@binding-type",
        ["Float", "Vector2", "Vector3"][kind],
        &["Float", "Vector2", "Vector3"],
    );
    if kind != 0 {
        let labels = if kind == 1 {
            &[(1, "X"), (2, "Y"), (3, "All (uniform)")][..]
        } else {
            &[(1, "X"), (2, "Y"), (4, "Z"), (7, "All (uniform)")][..]
        };
        let selected = labels
            .iter()
            .find(|(mask, _)| target["mask"] == *mask)
            .expect("validated mask")
            .1;
        fields.options(
            "Channels",
            "@channels",
            selected,
            &labels.iter().map(|(_, label)| *label).collect::<Vec<_>>(),
        );
    }
}

pub(super) fn apply(
    document: &mut TweenDocument,
    index: usize,
    path: &str,
    value: &str,
) -> Result<(), EditorProjectError> {
    let target = &document.nodes()[index]["target"];
    let old_shape = target["source_shape"].as_str().unwrap_or("");
    let old_mask = target["mask"].as_u64().unwrap_or(1);
    let name = target.get("source").unwrap_or(target)["name"].clone();
    let shape = if path == "@binding-type" {
        match value {
            "Float" => "",
            "Vector2" => "vec2",
            "Vector3" => "vec3",
            _ => return Err(invalid("unknown binding type")),
        }
    } else {
        old_shape
    };
    let mask = if path == "@channels" {
        match value {
            "X" => 1,
            "Y" => 2,
            "Z" => 4,
            "All (uniform)" => {
                if shape == "vec2" {
                    3
                } else {
                    7
                }
            }
            _ => return Err(invalid("unknown channels")),
        }
    } else if shape == old_shape {
        old_mask
    } else {
        1
    };
    let target = if shape.is_empty() {
        json!({"name":name})
    } else {
        json!({"source":{"name":name},"source_shape":shape,"mask":mask})
    };
    document.set_field(index, "/target", target)
}

#[cfg(test)]
#[path = "../../tests/project/inspector/target.rs"]
mod tests;
