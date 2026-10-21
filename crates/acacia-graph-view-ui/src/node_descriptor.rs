use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_graph_view::{GraphView, GraphViewer};
use acacia_loader::{Handle, HandleState};
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::GraphViewUi;

const COMPONENT_NAME: &str = "GraphViewer";

/// Register the authored-scene attachment for an immutable gameplay graph.
///
/// Only the baked asset reference and whether view-state interaction is
/// enabled are serialized. Pan, zoom, selection, hover, and telemetry remain
/// transient; graph topology and source never enter the scene file.
pub fn register_graph_view_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(COMPONENT_NAME).is_some() {
        return;
    }

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(graph) = world.get_component::<GraphViewer>(entity) else {
            return Ok(None);
        };
        let interactive = world
            .get_component::<GraphViewUi>(entity)
            .map(|ui| ui.interactive())
            .unwrap_or(true);
        let mut table = acacia_binary::Table::new();
        table.insert(
            "Asset".to_owned(),
            acacia_binary::Value::String(graph.asset().id().to_string()),
        );
        table.insert(
            "Interactive".to_owned(),
            acacia_binary::Value::Boolean(interactive),
        );
        Ok(Some(acacia_binary::Value::Table(table)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let table = value
            .as_table()
            .ok_or_else(|| deserialize_error("expected a value table"))?;
        let asset = table
            .get("Asset")
            .and_then(acacia_binary::Value::as_str)
            .ok_or_else(|| deserialize_error("missing Asset id"))?
            .parse::<AssetId>()
            .map_err(|error| deserialize_error(format!("invalid Asset id: {error}")))?;
        let interactive = table
            .get("Interactive")
            .and_then(acacia_binary::Value::as_bool)
            .unwrap_or(true);
        let handle = world
            .get_resource::<acacia_loader::AssetServer>()
            .map(|server| server.load::<GraphView>(asset))
            .filter(|handle| handle.state() != HandleState::Missing)
            .unwrap_or_else(|| Handle::new(asset));
        let mut surface = GraphViewUi::new();
        surface.set_interactive(interactive);
        world.add_component(entity, GraphViewer::new(handle));
        world.add_component(entity, surface);
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: acacia_node::DefaultFn = Arc::new(|| {
        let mut table = acacia_binary::Table::new();
        table.insert(
            "Asset".to_owned(),
            acacia_binary::Value::String(AssetId::NIL.to_string()),
        );
        table.insert(
            "Interactive".to_owned(),
            acacia_binary::Value::Boolean(true),
        );
        Ok(acacia_binary::Value::Table(table))
    });

    let mut component_descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.graph.GraphViewer").expect("static descriptor key"),
        COMPONENT_NAME,
        "Graph Viewer",
        desc::ComponentCategory::Ui,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Any,
    )
    .with_icon(desc::EditorIcons::SHARE);
    component_descriptor.fields = vec![
        desc::field_descriptor!(
            "Asset",
            "Graph View Asset",
            desc::FieldType::AssetRef {
                asset_type: Some(desc::DescriptorRef::new(
                    desc::DescriptorKey::new("acacia.graphview.graphview")
                        .expect("static asset descriptor key"),
                )),
            },
        ),
        desc::field_descriptor!("Interactive", "Interactive", desc::FieldType::Bool),
    ];

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        COMPONENT_NAME,
        component_descriptor,
        ComponentTypeId::of::<GraphViewer>(),
        deserialize_fn,
        vec!["UICanvas"],
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, Some(default_fn));
    registry.register_custom(descriptor);
}

fn deserialize_error(message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: COMPONENT_NAME.to_owned(),
        message: message.into(),
    }
}
