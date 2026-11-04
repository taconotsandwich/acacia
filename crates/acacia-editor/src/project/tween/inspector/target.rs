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
    if node["value_kind"] != 0 {
        return;
    }
    let kind = target["source_kind"].as_u64().unwrap_or(0);
    fields.options(
        "Binding type",
        "@binding-type",
        ["Float", "Vector2", "Vector3"][kind as usize],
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
    let old_kind = target["source_kind"].as_u64().unwrap_or(0);
    let old_mask = target["mask"].as_u64().unwrap_or(1);
    let name = target.get("source").unwrap_or(target)["name"].clone();
    let kind = if path == "@binding-type" {
        match value {
            "Float" => 0,
            "Vector2" => 1,
            "Vector3" => 2,
            _ => return Err(invalid("unknown binding type")),
        }
    } else {
        old_kind
    };
    let mask = if path == "@channels" {
        match value {
            "X" => 1,
            "Y" => 2,
            "Z" => 4,
            "All (uniform)" => {
                if kind == 1 {
                    3
                } else {
                    7
                }
            }
            _ => return Err(invalid("unknown channels")),
        }
    } else if kind == old_kind {
        old_mask
    } else {
        1
    };
    let target = if kind == 0 {
        json!({"name":name})
    } else {
        json!({"source":{"name":name},"source_kind":kind,"mask":mask})
    };
    document.set_field(index, "/target", target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_tween::{
        TweenBindings, TweenClip, TweenClock, TweenPlugin, TweenSettings, TweenTarget,
    };

    #[test]
    fn scalar_axis_authoring_changes_only_the_selected_native_channel() {
        let clip = TweenClip::to(
            TweenTarget::<f32>::named("scale").unwrap(),
            10.,
            1.,
            TweenSettings {
                clock: TweenClock::Manual,
                ..Default::default()
            },
        )
        .unwrap();
        let mut doc = TweenDocument::read(&clip.serialize().unwrap()).unwrap();
        super::super::edit::apply(&mut doc, "tween:0:@binding-type", "Vector3").unwrap();
        super::super::edit::apply(&mut doc, "tween:0:@channels", "Y").unwrap();
        doc.encode().unwrap();
        let values = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = values.clone();
        let target = TweenTarget::output(glam::Vec3::new(1., 2., 3.), move |_, value| {
            recorded.lock().unwrap().push(value)
        })
        .unwrap();
        let mut bindings = TweenBindings::new();
        bindings.bind_target("scale", target).unwrap();
        let mut world = acacia_ecs::World::new();
        let handle = doc
            .clip()
            .unwrap()
            .play_with(&mut world, &bindings)
            .unwrap();
        TweenPlugin::advance_manual(&mut world, 1.).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        assert!(!handle.is_active(&world));
        assert_eq!(*values.lock().unwrap(), [glam::Vec3::new(1., 10., 3.)]);
        super::super::edit::apply(&mut doc, "tween:0:@channels", "All (uniform)").unwrap();
        doc.encode().unwrap();
        super::super::edit::apply(&mut doc, "tween:0:@binding-type", "Float").unwrap();
        assert_eq!(doc.nodes()[0]["target"], json!({"name":"scale"}));
    }
}
