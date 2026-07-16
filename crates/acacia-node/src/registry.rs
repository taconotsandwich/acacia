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

/// Callable that serializes a component from an entity to a TOML value.
/// Returns `None` if the entity does not have the component.
pub type SerializeFn = Arc<dyn Fn(&World, Entity) -> Option<toml::Value> + Send + Sync>;

/// Callable that deserializes a TOML value and inserts it as a component on an entity.
pub type DeserializeFn =
    Arc<dyn Fn(&mut World, Entity, &toml::Value) -> Result<(), NodeError> + Send + Sync>;

/// Callable that produces the default TOML value for a component.
pub type DefaultFn = Arc<dyn Fn() -> toml::Value + Send + Sync>;

/// Callable that extracts asset dependencies from a serialized component
/// payload. Receives the decoded component field value stored in the node file.
pub type AssetDependencyFn =
    Arc<dyn Fn(&toml::Value) -> Result<Vec<AssetId>, NodeError> + Send + Sync>;

/// Describes how to serialize/deserialize a single component type.
pub struct NodeComponentDescriptor {
    pub name: &'static str,
    pub descriptor: DescriptorRef,
    pub component_descriptor: ComponentDescriptor,
    pub type_id: ComponentTypeId,
    pub serialize_fn: SerializeFn,
    pub deserialize_fn: DeserializeFn,
    /// Optional factory that returns the default TOML representation of the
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
            toml::Value::try_from(component).ok()
        });

        let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
            let component: T = value.clone().try_into().map_err(|e: toml::de::Error| {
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
            toml::Value::try_from(component).ok()
        });

        let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
            let component: T = value.clone().try_into().map_err(|e: toml::de::Error| {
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
            toml::Value::try_from(component).ok()
        });

        let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
            let component: T = value.clone().try_into().map_err(|e: toml::de::Error| {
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
            toml::Value::try_from(component).ok()
        });

        let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
            let component: T = value.clone().try_into().map_err(|e: toml::de::Error| {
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
            toml::Value::try_from(component).ok()
        });

        let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
            let component: T = value.clone().try_into().map_err(|e: toml::de::Error| {
                NodeError::ComponentDeserialize {
                    component: std::any::type_name::<T>().to_string(),
                    message: e.to_string(),
                }
            })?;
            world.add_component(entity, component);
            Ok(())
        });

        let default_fn: Option<DefaultFn> = Some(Arc::new(|| {
            toml::Value::try_from(T::default())
                .unwrap_or_else(|_| toml::Value::Table(Default::default()))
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
            toml::Value::try_from(component).ok()
        });

        let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
            let component: T = value.clone().try_into().map_err(|e: toml::de::Error| {
                NodeError::ComponentDeserialize {
                    component: std::any::type_name::<T>().to_string(),
                    message: e.to_string(),
                }
            })?;
            world.add_component(entity, component);
            Ok(())
        });

        let default_fn: Option<DefaultFn> = Some(Arc::new(|| {
            toml::Value::try_from(T::default())
                .unwrap_or_else(|_| toml::Value::Table(Default::default()))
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
            toml::Value::try_from(component).ok()
        });

        let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
            let component: T = value.clone().try_into().map_err(|e: toml::de::Error| {
                NodeError::ComponentDeserialize {
                    component: std::any::type_name::<T>().to_string(),
                    message: e.to_string(),
                }
            })?;
            world.add_component(entity, component);
            Ok(())
        });

        let default_fn: Option<DefaultFn> = Some(Arc::new(|| {
            toml::Value::try_from(T::default())
                .unwrap_or_else(|_| toml::Value::Table(Default::default()))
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

pub fn default_descriptor_ref_for_component(name: &str) -> DescriptorRef {
    DescriptorRef::new(default_descriptor_key_for_component(name))
}

pub fn default_descriptor_key_for_component(name: &str) -> DescriptorKey {
    let key = match name {
        "LocalTransform3D" | "Transform3D" => "acacia.core.Transform3D".to_string(),
        "LocalTransform2D" | "Transform2D" => "acacia.core.Transform2D".to_string(),
        "GlobalTransform3D" => "acacia.core.GlobalTransform3D".to_string(),
        "Layers" => "acacia.core.Layers".to_string(),
        "Parent" => "acacia.core.Parent".to_string(),
        "Children" => "acacia.core.Children".to_string(),
        "Name" => "acacia.core.Name".to_string(),
        "GameTag" => "acacia.core.GameTag".to_string(),
        "Disabled" => "acacia.core.Disabled".to_string(),
        "DisabledByParent" => "acacia.core.DisabledByParent".to_string(),
        "Camera3D" => "acacia.render3d.Camera3D".to_string(),
        "MeshFilter3D" => "acacia.render3d.MeshFilter3D".to_string(),
        "MeshRenderer3D" => "acacia.render3d.MeshRenderer3D".to_string(),
        "SkinnedMeshRenderer3D" => "acacia.render3d.SkinnedMeshRenderer3D".to_string(),
        "BillboardRenderer3D" => "acacia.render3d.BillboardRenderer3D".to_string(),
        "Decal3D" => "acacia.render3d.Decal3D".to_string(),
        "ParticleSystem3D" | "ParticleEmitter" => "acacia.particles3d.ParticleSystem3D".to_string(),
        "ParticleSystem2D" | "ParticleEmitter2D" => {
            "acacia.particles2d.ParticleSystem2D".to_string()
        }
        "DirectionalLight3D" => "acacia.render3d.DirectionalLight3D".to_string(),
        "PointLight3D" => "acacia.render3d.PointLight3D".to_string(),
        "SpotLight3D" => "acacia.render3d.SpotLight3D".to_string(),
        "LineRenderer3D" => "acacia.render3d.LineRenderer3D".to_string(),
        "TrailRenderer3D" => "acacia.render3d.TrailRenderer3D".to_string(),
        "Animator3D" => "acacia.animation.Animator3D".to_string(),
        "Camera2D" => "acacia.render2d.Camera2D".to_string(),
        "SpriteRenderer2D" => "acacia.render2d.SpriteRenderer2D".to_string(),
        "Animator2D" => "acacia.render2d.Animator2D".to_string(),
        "YSort" => "acacia.render2d.YSort".to_string(),
        "IsometricSort" => "acacia.render2d.IsometricSort".to_string(),
        "ParallaxLayer" => "acacia.render2d.ParallaxLayer".to_string(),
        "Tilemap" => "acacia.render2d.Tilemap".to_string(),
        "Cloth3D" => "acacia.cloth.Cloth3D".to_string(),
        "BoxCollider3D"
        | "SphereCollider3D"
        | "CapsuleCollider3D"
        | "CylinderCollider3D"
        | "ConeCollider3D"
        | "MeshCollider3D"
        | "HeightfieldCollider3D"
        | "Collider3D" => "acacia.physics3d.Collider3D".to_string(),
        "ColliderProps" => "acacia.physics3d.ColliderProps".to_string(),
        "Rigidbody3D" => "acacia.physics3d.Rigidbody3D".to_string(),
        "CharacterController3D" => "acacia.physics3d.CharacterController3D".to_string(),
        "Rigidbody2D" => "acacia.physics2d.Rigidbody2D".to_string(),
        "CircleCollider2D" | "BoxCollider2D" | "CapsuleCollider2D" | "PolygonCollider2D"
        | "EdgeCollider2D" | "Collider2D" => "acacia.physics2d.Collider2D".to_string(),
        "ColliderProps2D" => "acacia.physics2d.ColliderProps2D".to_string(),
        "CharacterController2D" => "acacia.physics2d.CharacterController2D".to_string(),
        "Layers2D" => "acacia.physics2d.Layers2D".to_string(),
        "PointLight2D" => "acacia.render2d.PointLight2D".to_string(),
        "DirectionalLight2D" => "acacia.render2d.DirectionalLight2D".to_string(),
        "AmbientLight2D" => "acacia.render2d.AmbientLight2D".to_string(),
        "ShadowCaster2D" => "acacia.render2d.ShadowCaster2D".to_string(),
        "AudioSource3D" => "acacia.audio.AudioSource3D".to_string(),
        "AudioListener3D" => "acacia.audio.AudioListener3D".to_string(),
        "AudioSource2D" => "acacia.audio.AudioSource2D".to_string(),
        "AudioListener2D" => "acacia.audio.AudioListener2D".to_string(),
        "UICanvas" => "acacia.ui.Canvas".to_string(),
        "NavMeshAgent3D" | "NavMeshAgent" => "acacia.navigation3d.NavMeshAgent".to_string(),
        "NavMeshSurface3D" | "NavMeshSurface" => "acacia.navigation3d.NavMeshSurface".to_string(),
        "NavMeshObstacle3D" | "NavMeshObstacle" => {
            "acacia.navigation3d.NavMeshObstacle".to_string()
        }
        "NavMeshAgent2D" => "acacia.navigation2d.NavMeshAgent2D".to_string(),
        "NavMeshSurface2D" => "acacia.navigation2d.NavMeshSurface2D".to_string(),
        "NavMeshObstacle2D" => "acacia.navigation2d.NavMeshObstacle2D".to_string(),
        "VideoPlayer" => "acacia.video.VideoPlayer".to_string(),
        name if name.contains("://") || name.starts_with("acacia.") => name.to_string(),
        name => format!("acacia.component.{name}"),
    };
    DescriptorKey::new(key).expect("component descriptor keys must be canonical")
}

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
mod tests {
    use super::*;
    use acacia_ecs::World;
    use serde::{Deserialize, Serialize};
    use std::sync::Arc;

    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
    struct TestHealth {
        hp: u32,
        max_hp: u32,
    }

    #[test]
    fn register_and_round_trip() {
        let mut world = World::new();
        world.register_component::<TestHealth>("TestHealth");

        let mut registry = NodeComponentRegistry::new();
        registry.register_runtime::<TestHealth>("TestHealth");

        let entity = world.spawn();
        let original = TestHealth {
            hp: 75,
            max_hp: 100,
        };
        world.add_component(entity, original);

        // Serialize
        let descriptor = registry.get_by_name("TestHealth").unwrap();
        let value = (descriptor.serialize_fn)(&world, entity).unwrap();

        // Deserialize into a new entity
        let entity2 = world.spawn();
        (descriptor.deserialize_fn)(&mut world, entity2, &value).unwrap();

        let loaded = world.get_component::<TestHealth>(entity2).unwrap();
        assert_eq!(*loaded, original);
    }

    #[test]
    fn serialize_returns_none_for_missing_component() {
        let mut world = World::new();
        world.register_component::<TestHealth>("TestHealth");

        let mut registry = NodeComponentRegistry::new();
        registry.register_runtime::<TestHealth>("TestHealth");

        let entity = world.spawn();
        let descriptor = registry.get_by_name("TestHealth").unwrap();
        assert!((descriptor.serialize_fn)(&world, entity).is_none());
    }

    #[test]
    fn get_by_name_and_type_id() {
        let mut registry = NodeComponentRegistry::new();
        registry.register_runtime::<TestHealth>("TestHealth");

        assert!(registry.get_by_name("TestHealth").is_some());
        assert!(registry.get_by_name("Nonexistent").is_none());

        let type_id = ComponentTypeId::of::<TestHealth>();
        assert_eq!(registry.get_name_by_type_id(type_id), Some("TestHealth"));
    }

    #[test]
    fn custom_descriptor() {
        let mut registry = NodeComponentRegistry::new();
        let descriptor = NodeComponentDescriptor {
            name: "Custom",
            descriptor: default_descriptor_ref_for_component("Custom"),
            component_descriptor: ComponentDescriptor::new(
                default_descriptor_key_for_component("Custom"),
                "Custom",
                "Custom",
                ComponentCategory::Custom("test".to_string()),
                ComponentClassification::authoring(),
                ComponentDimension::Any,
            ),
            type_id: ComponentTypeId::of::<TestHealth>(),
            serialize_fn: Arc::new(|_world, _entity| Some(toml::Value::String("custom".into()))),
            deserialize_fn: Arc::new(|_world, _entity, _value| Ok(())),
            default_fn: None,
            requires: Vec::new(),
            asset_dependency_fn: None,
        };
        registry.register_custom(descriptor);

        assert!(registry.get_by_name("Custom").is_some());
    }

    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
    struct TestDefaultComponent {
        value: u32,
    }

    #[test]
    fn register_with_default_provides_default_fn() {
        let mut world = World::new();
        world.register_component::<TestDefaultComponent>("TestDefaultComponent");

        let mut registry = NodeComponentRegistry::new();
        registry.register_runtime_with_default::<TestDefaultComponent>("TestDefaultComponent");

        let descriptor = registry.get_by_name("TestDefaultComponent").unwrap();
        let default_fn = descriptor
            .default_fn
            .as_ref()
            .expect("should have default_fn");
        let value = default_fn();

        let table = value.as_table().expect("default should be a table");
        assert_eq!(table.get("value").unwrap().as_integer(), Some(0));
    }

    #[test]
    fn register_without_default_has_none() {
        let mut registry = NodeComponentRegistry::new();
        registry.register_runtime::<TestHealth>("TestHealth");

        let descriptor = registry.get_by_name("TestHealth").unwrap();
        assert!(descriptor.default_fn.is_none());
    }

    #[test]
    fn requires_field_default_empty() {
        let mut registry = NodeComponentRegistry::new();
        registry.register_runtime::<TestHealth>("TestHealth");
        assert!(registry.requires("TestHealth").is_empty());
    }

    #[test]
    fn default_descriptor_keys_use_package_owned_namespaces() {
        assert_eq!(
            default_descriptor_key_for_component("Camera2D").as_str(),
            "acacia.render2d.Camera2D"
        );
        assert_eq!(
            default_descriptor_key_for_component("Camera3D").as_str(),
            "acacia.render3d.Camera3D"
        );
        assert_eq!(
            default_descriptor_key_for_component("Layers2D").as_str(),
            "acacia.physics2d.Layers2D"
        );
        assert_eq!(
            default_descriptor_key_for_component("Rigidbody3D").as_str(),
            "acacia.physics3d.Rigidbody3D"
        );
        assert_eq!(
            default_descriptor_key_for_component("NavMeshAgent2D").as_str(),
            "acacia.navigation2d.NavMeshAgent2D"
        );
        assert_eq!(
            default_descriptor_key_for_component("NavMeshAgent3D").as_str(),
            "acacia.navigation3d.NavMeshAgent"
        );
        assert_eq!(
            default_descriptor_key_for_component("LineRenderer3D").as_str(),
            "acacia.render3d.LineRenderer3D"
        );
        assert_eq!(
            default_descriptor_key_for_component("ParticleSystem2D").as_str(),
            "acacia.particles2d.ParticleSystem2D"
        );
        assert_eq!(
            default_descriptor_key_for_component("ParticleSystem3D").as_str(),
            "acacia.particles3d.ParticleSystem3D"
        );
    }
}
