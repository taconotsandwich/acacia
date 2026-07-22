use std::collections::HashMap;
use std::sync::Arc;

use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
    DescriptorId, DescriptorKey, DescriptorRef, FieldDescriptor, FieldId, FieldType,
};
use acacia_core::{AssetId, ComponentTypeId, Entity};
use acacia_ecs::{Resource, World};
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::error::NodeError;

/// Callable that serializes a component from an entity to a value.
/// Returns `None` if the entity does not have the component.
pub type SerializeFn = Arc<dyn Fn(&World, Entity) -> Option<acacia_binary::Value> + Send + Sync>;

/// Callable that deserializes a value and inserts it as a component on an entity.
pub type DeserializeFn =
    Arc<dyn Fn(&mut World, Entity, &acacia_binary::Value) -> Result<(), NodeError> + Send + Sync>;

/// Callable that produces the default value value for a component.
pub type DefaultFn = Arc<dyn Fn() -> acacia_binary::Value + Send + Sync>;

/// Callable that extracts asset dependencies from a serialized component
/// payload. Receives the decoded component field value stored in the node file.
pub type AssetDependencyFn =
    Arc<dyn Fn(&acacia_binary::Value) -> Result<Vec<AssetId>, NodeError> + Send + Sync>;

/// Describes how to serialize/deserialize a single component type.
pub struct NodeComponentDescriptor {
    pub name: &'static str,
    pub descriptor: DescriptorRef,
    pub component_descriptor: ComponentDescriptor,
    pub type_id: ComponentTypeId,
    pub serialize_fn: SerializeFn,
    pub deserialize_fn: DeserializeFn,
    /// Optional factory that returns the default value representation of the
    /// component. `None` if the component type does not implement `Default`.
    pub default_fn: Option<DefaultFn>,
    /// Names of components that must be present when this component is present.
    pub requires: Vec<&'static str>,
    /// Optional component-owned dependency collector. If absent, the node
    /// loader derives asset dependencies from authored `AssetRef` field
    /// descriptors.
    pub asset_dependency_fn: Option<AssetDependencyFn>,
}

impl NodeComponentDescriptor {
    pub fn new(
        name: &'static str,
        type_id: ComponentTypeId,
        serialize_fn: SerializeFn,
        deserialize_fn: DeserializeFn,
        default_fn: Option<DefaultFn>,
        requires: Vec<&'static str>,
    ) -> Self {
        Self::with_descriptor(
            name,
            default_descriptor_ref_for_component(name),
            type_id,
            serialize_fn,
            deserialize_fn,
            default_fn,
            requires,
        )
    }

    pub fn with_descriptor(
        name: &'static str,
        descriptor: DescriptorRef,
        type_id: ComponentTypeId,
        serialize_fn: SerializeFn,
        deserialize_fn: DeserializeFn,
        default_fn: Option<DefaultFn>,
        requires: Vec<&'static str>,
    ) -> Self {
        let component_descriptor = ComponentDescriptor::new(
            descriptor.key.clone(),
            name,
            name,
            ComponentCategory::Custom("node".to_string()),
            ComponentClassification::authoring(),
            // Generic (reflective / user / generated) registration path; the
            // dimension is unknown here, so it defaults to `Any`. Builtins that
            // require a dimension classify it through their explicit per-crate
            // descriptors instead.
            ComponentDimension::Any,
        );
        Self::with_component_descriptor(
            name,
            component_descriptor,
            type_id,
            serialize_fn,
            deserialize_fn,
            default_fn,
            requires,
        )
    }

    pub fn with_component_descriptor(
        name: &'static str,
        component_descriptor: ComponentDescriptor,
        type_id: ComponentTypeId,
        serialize_fn: SerializeFn,
        deserialize_fn: DeserializeFn,
        default_fn: Option<DefaultFn>,
        requires: Vec<&'static str>,
    ) -> Self {
        let descriptor = DescriptorRef::new(component_descriptor.key.clone());
        Self {
            name,
            descriptor,
            component_descriptor,
            type_id,
            serialize_fn,
            deserialize_fn,
            default_fn,
            requires,
            asset_dependency_fn: None,
        }
    }

    pub fn with_asset_dependency_collector(mut self, collector: AssetDependencyFn) -> Self {
        self.asset_dependency_fn = Some(collector);
        self
    }
}

/// Registry mapping component names to their serialization descriptors.
pub struct NodeComponentRegistry {
    by_name: HashMap<&'static str, NodeComponentDescriptor>,
    by_type_id: HashMap<ComponentTypeId, &'static str>,
    by_descriptor_id: HashMap<DescriptorId, &'static str>,
    by_descriptor_key: HashMap<DescriptorKey, &'static str>,
}

pub struct NodeFieldDescriptor<'a> {
    pub component: &'a NodeComponentDescriptor,
    pub field: &'a FieldDescriptor,
    pub field_path: Vec<String>,
}

impl NodeComponentRegistry {
    pub fn new() -> Self {
        Self {
            by_name: HashMap::new(),
            by_type_id: HashMap::new(),
            by_descriptor_id: HashMap::new(),
            by_descriptor_key: HashMap::new(),
        }
    }

    /// Register a runtime-only serializable component without authored field
    /// metadata. Engine-authored node components must use an explicit
    /// descriptor registration instead.
    /// The component must already be registered with the World's ComponentRegistry
    /// before calling serialize/deserialize functions.
    ///
    /// This variant does **not** set a `default_fn`. Use
    /// [`register_runtime_with_default`](Self::register_runtime_with_default)
    /// for runtime-only types that also implement `Default`.
    pub fn register_runtime<T: 'static + Serialize + DeserializeOwned>(
        &mut self,
        name: &'static str,
    ) {
        let type_id = ComponentTypeId::of::<T>();

        let serialize_fn: SerializeFn = Arc::new(|world, entity| {
            let component = world.get_component::<T>(entity)?;
            acacia_binary::to_value(component).ok()
        });

        let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
            let component: T = acacia_binary::from_value(value.clone()).map_err(|e| {
                NodeError::ComponentDeserialize {
                    component: std::any::type_name::<T>().to_string(),
                    message: e.to_string(),
                }
            })?;
            world.add_component(entity, component);
            Ok(())
        });

        let descriptor = NodeComponentDescriptor::new(
            name,
            type_id,
            serialize_fn,
            deserialize_fn,
            None,
            Vec::new(),
        );

        self.register_custom(descriptor);
    }

    /// Register a runtime-only serializable component that declares an explicit
    /// node dimension. Used for the builtin transform components: their
    /// descriptors are the node's dimension itself (`LocalTransform3D` /
    /// `GlobalTransform3D` are `Requires3D`, the 2D pair is `Requires2D`), so the
    /// editor's Add Component picker never offers a transform on a general node.
    pub fn register_runtime_with_dimension<T: 'static + Serialize + DeserializeOwned>(
        &mut self,
        name: &'static str,
        dimension: ComponentDimension,
    ) {
        let type_id = ComponentTypeId::of::<T>();

        let serialize_fn: SerializeFn = Arc::new(|world, entity| {
            let component = world.get_component::<T>(entity)?;
            acacia_binary::to_value(component).ok()
        });

        let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
            let component: T = acacia_binary::from_value(value.clone()).map_err(|e| {
                NodeError::ComponentDeserialize {
                    component: std::any::type_name::<T>().to_string(),
                    message: e.to_string(),
                }
            })?;
            world.add_component(entity, component);
            Ok(())
        });

        let component_descriptor = ComponentDescriptor::new(
            default_descriptor_key_for_component(name),
            name,
            name,
            ComponentCategory::Custom("node".to_string()),
            ComponentClassification::authoring(),
            dimension,
        );

        let descriptor = NodeComponentDescriptor::with_component_descriptor(
            name,
            component_descriptor,
            type_id,
            serialize_fn,
            deserialize_fn,
            None,
            Vec::new(),
        );

        self.register_custom(descriptor);
    }

    /// Register a serializable component with an explicit authored-field
    /// descriptor. This is the non-reflective path used by generated metadata
    /// and tests that need stable field IDs in node files.
    pub fn register_with_fields<T: 'static + Serialize + DeserializeOwned>(
        &mut self,
        name: &'static str,
        fields: Vec<FieldDescriptor>,
    ) {
        let type_id = ComponentTypeId::of::<T>();

        let serialize_fn: SerializeFn = Arc::new(|world, entity| {
            let component = world.get_component::<T>(entity)?;
            acacia_binary::to_value(component).ok()
        });

        let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
            let component: T = acacia_binary::from_value(value.clone()).map_err(|e| {
                NodeError::ComponentDeserialize {
                    component: std::any::type_name::<T>().to_string(),
                    message: e.to_string(),
                }
            })?;
            world.add_component(entity, component);
            Ok(())
        });

        let mut component_descriptor = ComponentDescriptor::new(
            default_descriptor_key_for_component(name),
            name,
            name,
            ComponentCategory::Custom("node".to_string()),
            ComponentClassification::authoring(),
            // Generic field-driven registration; dimension unknown here -> `Any`.
            ComponentDimension::Any,
        );
        component_descriptor.fields = fields;

        let descriptor = NodeComponentDescriptor::with_component_descriptor(
            name,
            component_descriptor,
            type_id,
            serialize_fn,
            deserialize_fn,
            None,
            Vec::new(),
        );

        self.register_custom(descriptor);
    }

    /// Register a serializable component with a complete explicit descriptor.
    /// Use this for engine-owned components whose stable IDs, category, display
    /// names, and fields are authored rather than inferred from the Rust type.
    pub fn register_with_component_descriptor<T: 'static + Serialize + DeserializeOwned>(
        &mut self,
        name: &'static str,
        component_descriptor: ComponentDescriptor,
    ) {
        let type_id = ComponentTypeId::of::<T>();

        let serialize_fn: SerializeFn = Arc::new(|world, entity| {
            let component = world.get_component::<T>(entity)?;
            acacia_binary::to_value(component).ok()
        });

        let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
            let component: T = acacia_binary::from_value(value.clone()).map_err(|e| {
                NodeError::ComponentDeserialize {
                    component: std::any::type_name::<T>().to_string(),
                    message: e.to_string(),
                }
            })?;
            world.add_component(entity, component);
            Ok(())
        });

        let descriptor = NodeComponentDescriptor::with_component_descriptor(
            name,
            component_descriptor,
            type_id,
            serialize_fn,
            deserialize_fn,
            None,
            Vec::new(),
        );

        self.register_custom(descriptor);
    }

    /// Register a defaultable runtime-only serializable component without
    /// authored field metadata.
    pub fn register_runtime_with_default<T: 'static + Serialize + DeserializeOwned + Default>(
        &mut self,
        name: &'static str,
    ) {
        let type_id = ComponentTypeId::of::<T>();

        let serialize_fn: SerializeFn = Arc::new(|world, entity| {
            let component = world.get_component::<T>(entity)?;
            acacia_binary::to_value(component).ok()
        });

        let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
            let component: T = acacia_binary::from_value(value.clone()).map_err(|e| {
                NodeError::ComponentDeserialize {
                    component: std::any::type_name::<T>().to_string(),
                    message: e.to_string(),
                }
            })?;
            world.add_component(entity, component);
            Ok(())
        });

        let default_fn: Option<DefaultFn> = Some(Arc::new(|| {
            acacia_binary::to_value(T::default())
                .unwrap_or_else(|_| acacia_binary::Value::Table(Default::default()))
        }));

        let descriptor = NodeComponentDescriptor::new(
            name,
            type_id,
            serialize_fn,
            deserialize_fn,
            default_fn,
            Vec::new(),
        );

        self.register_custom(descriptor);
    }

    /// Register a defaultable serializable component with explicit authored
    /// fields for stable node-file storage.
    pub fn register_with_default_and_fields<T: 'static + Serialize + DeserializeOwned + Default>(
        &mut self,
        name: &'static str,
        fields: Vec<FieldDescriptor>,
    ) {
        let type_id = ComponentTypeId::of::<T>();

        let serialize_fn: SerializeFn = Arc::new(|world, entity| {
            let component = world.get_component::<T>(entity)?;
            acacia_binary::to_value(component).ok()
        });

        let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
            let component: T = acacia_binary::from_value(value.clone()).map_err(|e| {
                NodeError::ComponentDeserialize {
                    component: std::any::type_name::<T>().to_string(),
                    message: e.to_string(),
                }
            })?;
            world.add_component(entity, component);
            Ok(())
        });

        let default_fn: Option<DefaultFn> = Some(Arc::new(|| {
            acacia_binary::to_value(T::default())
                .unwrap_or_else(|_| acacia_binary::Value::Table(Default::default()))
        }));

        let mut component_descriptor = ComponentDescriptor::new(
            default_descriptor_key_for_component(name),
            name,
            name,
            ComponentCategory::Custom("node".to_string()),
            ComponentClassification::authoring(),
            // Generic field-driven registration; dimension unknown here -> `Any`.
            ComponentDimension::Any,
        );
        component_descriptor.fields = fields;

        let descriptor = NodeComponentDescriptor::with_component_descriptor(
            name,
            component_descriptor,
            type_id,
            serialize_fn,
            deserialize_fn,
            default_fn,
            Vec::new(),
        );

        self.register_custom(descriptor);
    }

    /// Register a defaultable serializable component with a complete explicit
    /// descriptor.
    pub fn register_with_default_component_descriptor<
        T: 'static + Serialize + DeserializeOwned + Default,
    >(
        &mut self,
        name: &'static str,
        component_descriptor: ComponentDescriptor,
    ) {
        let type_id = ComponentTypeId::of::<T>();

        let serialize_fn: SerializeFn = Arc::new(|world, entity| {
            let component = world.get_component::<T>(entity)?;
            acacia_binary::to_value(component).ok()
        });

        let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
            let component: T = acacia_binary::from_value(value.clone()).map_err(|e| {
                NodeError::ComponentDeserialize {
                    component: std::any::type_name::<T>().to_string(),
                    message: e.to_string(),
                }
            })?;
            world.add_component(entity, component);
            Ok(())
        });

        let default_fn: Option<DefaultFn> = Some(Arc::new(|| {
            acacia_binary::to_value(T::default())
                .unwrap_or_else(|_| acacia_binary::Value::Table(Default::default()))
        }));

        let descriptor = NodeComponentDescriptor::with_component_descriptor(
            name,
            component_descriptor,
            type_id,
            serialize_fn,
            deserialize_fn,
            default_fn,
            Vec::new(),
        );

        self.register_custom(descriptor);
    }

    /// Register a component with custom serialize/deserialize logic.
    pub fn register_custom(&mut self, descriptor: NodeComponentDescriptor) {
        self.by_descriptor_id
            .insert(descriptor.descriptor.id, descriptor.name);
        self.by_descriptor_key
            .insert(descriptor.descriptor.key.clone(), descriptor.name);
        self.by_type_id.insert(descriptor.type_id, descriptor.name);
        self.by_name.insert(descriptor.name, descriptor);
    }

    /// Look up a descriptor by component name.
    pub fn get_by_name(&self, name: &str) -> Option<&NodeComponentDescriptor> {
        self.by_name.get(name)
    }

    /// Reverse lookup: get the registered name for a component type ID.
    pub fn get_name_by_type_id(&self, type_id: ComponentTypeId) -> Option<&'static str> {
        self.by_type_id.get(&type_id).copied()
    }

    /// Look up a descriptor by stable descriptor ID.
    pub fn get_by_descriptor_id(&self, id: DescriptorId) -> Option<&NodeComponentDescriptor> {
        self.by_descriptor_id
            .get(&id)
            .and_then(|name| self.get_by_name(name))
    }

    /// Look up a descriptor by stable descriptor key.
    pub fn get_by_descriptor_key(&self, key: &DescriptorKey) -> Option<&NodeComponentDescriptor> {
        self.by_descriptor_key
            .get(key)
            .and_then(|name| self.get_by_name(name))
    }

    /// Look up an authored field by stable component and field descriptor ids.
    pub fn get_field_by_ids(
        &self,
        component_id: DescriptorId,
        field_id: FieldId,
    ) -> Option<NodeFieldDescriptor<'_>> {
        let component = self.get_by_descriptor_id(component_id)?;
        let field_path = find_field_path_by_id(
            &component.component_descriptor.key,
            &component.component_descriptor.fields,
            Vec::new(),
            field_id,
        )?;
        let field = get_field_descriptor(&component.component_descriptor.fields, &field_path)?;
        Some(NodeFieldDescriptor {
            component,
            field,
            field_path,
        })
    }

    /// Resolve a component saved in a node file. Stable descriptor identity wins
    /// when present; authored component names and keys are display metadata only.
    pub fn resolve_saved_component(
        &self,
        _component_name: &str,
        descriptor_id: Option<DescriptorId>,
        _descriptor_key: Option<&DescriptorKey>,
    ) -> Option<&NodeComponentDescriptor> {
        if let Some(id) = descriptor_id {
            return self.get_by_descriptor_id(id);
        }
        None
    }

    /// Get the requirement names for a component.
    pub fn requires(&self, name: &str) -> &[&'static str] {
        self.get_by_name(name)
            .map(|d| d.requires.as_slice())
            .unwrap_or(&[])
    }

    /// Iterate over all registered descriptors.
    pub fn descriptors(&self) -> impl Iterator<Item = &NodeComponentDescriptor> {
        self.by_name.values()
    }
}

impl Default for NodeComponentRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for NodeComponentRegistry {}

mod default_keys;

pub use default_keys::{
    default_descriptor_key_for_component, default_descriptor_ref_for_component,
};

fn find_field_path_by_id(
    component_key: &DescriptorKey,
    fields: &[FieldDescriptor],
    prefix: Vec<String>,
    field_id: FieldId,
) -> Option<Vec<String>> {
    for field in fields {
        let mut path = prefix.clone();
        path.push(field.name.clone());
        if FieldId::from_component_field(component_key, &path.join(".")) == field_id {
            return Some(path);
        }
        if let FieldType::Table { fields } = &field.ty {
            if let Some(found) = find_field_path_by_id(component_key, fields, path, field_id) {
                return Some(found);
            }
        }
    }
    None
}

fn get_field_descriptor<'a>(
    fields: &'a [FieldDescriptor],
    path: &[String],
) -> Option<&'a FieldDescriptor> {
    let (first, rest) = path.split_first()?;
    let field = fields.iter().find(|field| &field.name == first)?;
    if rest.is_empty() {
        Some(field)
    } else if let FieldType::Table { fields } = &field.ty {
        get_field_descriptor(fields, rest)
    } else {
        None
    }
}

#[cfg(test)]
#[path = "registry/tests.rs"]
mod tests;
