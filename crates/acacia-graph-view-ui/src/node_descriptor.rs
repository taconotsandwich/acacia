use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_graph_view::{GraphView, GraphViewAsset};
use acacia_loader::{Handle, HandleState};
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::GraphViewUi;

const COMPONENT_NAME: &str = "GraphView";

/// Register the authored-scene attachment for an immutable gameplay graph.
///
/// Only the baked asset reference and whether view-state interaction is
/// enabled are serialized. Pan, zoom, selection, hover, and telemetry remain
/// transient; graph topology and source never enter the scene file.
pub fn register_graph_view_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(COMPONENT_NAME).is_some() {
        return;
    }

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let graph = world.get_component::<GraphView>(entity)?;
        let interactive = world
            .get_component::<GraphViewUi>(entity)
            .map(GraphViewUi::interactive)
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
        Some(acacia_binary::Value::Table(table))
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
            .map(|server| server.load::<GraphViewAsset>(asset))
            .filter(|handle| handle.state() != HandleState::Missing)
            .unwrap_or_else(|| Handle::new(asset));
        let mut surface = GraphViewUi::new();
        surface.set_interactive(interactive);
        world.add_component(entity, GraphView::new(handle));
        world.add_component(entity, surface);
        Ok(())
    });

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
        acacia_binary::Value::Table(table)
    });

    let mut component_descriptor = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new("acacia.graph.GraphView").expect("static descriptor key"),
        COMPONENT_NAME,
        "Graph View",
        desc::ComponentCategory::Ui,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Any,
    );
    component_descriptor.fields = vec![
        desc::FieldDescriptor::new(
            "Asset",
            "Graph View Asset",
            desc::FieldType::AssetRef {
                asset_type: Some(desc::DescriptorRef::new(
                    desc::DescriptorKey::new("GraphView").expect("static asset descriptor key"),
                )),
            },
        ),
        desc::FieldDescriptor::new("Interactive", "Interactive", desc::FieldType::Bool),
    ];

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        COMPONENT_NAME,
        component_descriptor,
        ComponentTypeId::of::<GraphView>(),
        serialize_fn,
        deserialize_fn,
        Some(default_fn),
        vec!["UICanvas"],
    ));
}

fn deserialize_error(message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: COMPONENT_NAME.to_owned(),
        message: message.into(),
    }
}
