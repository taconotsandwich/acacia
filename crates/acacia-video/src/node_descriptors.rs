//! Node component descriptor for [`VideoPlayer`].
//!
//! [`VideoPlugin`](crate::plugin::VideoPlugin) registers `VideoPlayer` as an ECS
//! component via `register_component`, but the node serialization layer
//! ([`acacia_node`]) resolves a saved component through a descriptor keyed by a
//! stable [`DescriptorKey`](acacia_api_desc::DescriptorKey). Without it, saving /
//! inspecting / round-tripping a world that contains a `VideoPlayer` cannot
//! resolve a descriptor, and the editor's "Add Component" menu has nothing to
//! offer for video.
//!
//! Mirrors `acacia_vfx::node_descriptors`: the component is registered via
//! [`NodeComponentRegistry::register_with_default_component_descriptor`], reusing
//! the derived `serde` implementation so the on-disk format is the five authored
//! fields (`clip`, `render_mode`, `looping`, `speed`, `desired_state`); the
//! runtime fields are `#[serde(skip)]` and never serialized. The `clip` field is
//! an [`AssetRef`](acacia_core::AssetRef), so the node loader derives the clip
//! asset dependency from it automatically (no custom collector needed).

use acacia_api_desc as desc;
use acacia_node::NodeComponentRegistry;

use crate::components::VideoPlayer;

/// Register the [`VideoPlayer`] node descriptor under `acacia.video.VideoPlayer`.
///
/// Called from [`VideoPlugin::build`](crate::plugin::VideoPlugin). Self-guards
/// against a duplicate so re-running the plugin (or layering another plugin that
/// already registered it) is a no-op.
pub fn register_video_descriptors(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("VideoPlayer").is_some() {
        return;
    }
    registry.register_with_default_component_descriptor::<VideoPlayer>(
        "VideoPlayer",
        video_player_descriptor(),
    );
}

fn video_player_descriptor() -> desc::ComponentDescriptor {
    let mut descriptor = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new("acacia.video.VideoPlayer").unwrap(),
        "VideoPlayer",
        "Video Player",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        // `VideoPlayer` works on any node: `ApiOnly` produces a runtime texture
        // with no transform, `CameraNearPlane` is a fullscreen cutscene, and
        // `MaterialOverride` opportunistically drives a `MeshRenderer` when one
        // is present (analogous to `UICanvas` consuming a transform in
        // world-space mode). So it is dimension-agnostic, not 3D-only.
        desc::ComponentDimension::Any,
    );
    descriptor.fields = video_player_fields();
    descriptor
}

/// The five authored (serde-visible) fields, in inspector display order. The
/// names match the `serde` field names on [`VideoPlayer`]; the enum variant
/// lists match the `serde` representation of
/// [`VideoRenderMode`](crate::components::VideoRenderMode) and
/// [`PlaybackState`](crate::instance::PlaybackState) (unit variants serialize as
/// their names).
fn video_player_fields() -> Vec<desc::FieldDescriptor> {
    vec![
        asset_ref_field("clip", "Clip"),
        enum_field(
            "render_mode",
            "Render Mode",
            &["MaterialOverride", "ApiOnly", "CameraNearPlane"],
        ),
        field("looping", "Looping", desc::FieldType::Bool),
        field("speed", "Speed", desc::FieldType::F32),
        enum_field(
            "desired_state",
            "Desired State",
            &["Stopped", "Playing", "Paused"],
        ),
    ]
}

fn field(
    name: &'static str,
    display_name: &'static str,
    ty: desc::FieldType,
) -> desc::FieldDescriptor {
    desc::FieldDescriptor::new(name, display_name, ty)
}

fn asset_ref_field(name: &'static str, display_name: &'static str) -> desc::FieldDescriptor {
    field(
        name,
        display_name,
        desc::FieldType::AssetRef { asset_type: None },
    )
}

fn enum_field(
    name: &'static str,
    display_name: &'static str,
    variants: &[&str],
) -> desc::FieldDescriptor {
    field(
        name,
        display_name,
        desc::FieldType::Enum {
            variants: variants.iter().map(|v| v.to_string()).collect(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_api_desc::DescriptorKey;
    use acacia_node::NodeComponentRegistry;

    #[test]
    fn registers_video_player_under_video_key() {
        let mut registry = NodeComponentRegistry::new();
        register_video_descriptors(&mut registry);

        let key = DescriptorKey::new("acacia.video.VideoPlayer").unwrap();
        let d = registry
            .get_by_descriptor_key(&key)
            .expect("VideoPlayer descriptor resolves by acacia.video.VideoPlayer");
        assert_eq!(d.name, "VideoPlayer");
        // The descriptor carries a default factory (VideoPlayer implements Default).
        assert!(d.default_fn.is_some());
    }

    #[test]
    fn descriptor_exposes_the_five_authored_fields() {
        let mut registry = NodeComponentRegistry::new();
        register_video_descriptors(&mut registry);

        let descriptor = registry.get_by_name("VideoPlayer").unwrap();
        let names: Vec<&str> = descriptor
            .component_descriptor
            .fields
            .iter()
            .map(|f| f.name.as_str())
            .collect();
        assert_eq!(
            names,
            ["clip", "render_mode", "looping", "speed", "desired_state"]
        );
    }

    #[test]
    fn registration_is_idempotent() {
        let mut registry = NodeComponentRegistry::new();
        register_video_descriptors(&mut registry);
        // Re-running must not panic or duplicate.
        register_video_descriptors(&mut registry);
        assert!(registry.get_by_name("VideoPlayer").is_some());
    }
}
