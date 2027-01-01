use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use acacia_core::__private::collections::HashMap;
use acacia_core::__private::sync::Once;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use acacia_api_desc::{ComponentCategory, ComponentClassification};
use acacia_api_desc::{
    ComponentDescriptor, ComponentDimension, DescriptorId, DescriptorKey, DescriptorRef, FieldDescriptor, FieldId,
    FieldType, default_descriptor_key_for_component, default_descriptor_ref_for_component,
};
use acacia_core::{AssetId, ComponentTypeId, Entity};
use acacia_ecs::{Resource, World};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::NodeError;
use crate::file::StoredFields;

pub type DeserializeFn = Arc<dyn Fn(&mut World, Entity, &acacia_binary::Value) -> Result<(), NodeError> + Send + Sync>;

pub type AssetDependencyFn = Arc<dyn Fn(&acacia_binary::Value) -> Result<Vec<AssetId>, NodeError> + Send + Sync>;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub type SerializeFn = Arc<dyn Fn(&World, Entity) -> Result<Option<acacia_binary::Value>, NodeError> + Send + Sync>;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub type DefaultFn = Arc<dyn Fn() -> Result<acacia_binary::Value, NodeError> + Send + Sync>;

#[doc(hidden)]
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub trait NodeRegistrationComponent: DeserializeOwned + Send + Sync + Serialize {}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
impl<T: DeserializeOwned + Send + Sync + Serialize> NodeRegistrationComponent for T {}

#[doc(hidden)]
#[cfg(not(any(feature = "authoring", all(test, feature = "std"))))]
pub trait NodeRegistrationComponent: DeserializeOwned + Send + Sync {}

#[cfg(not(any(feature = "authoring", all(test, feature = "std"))))]
impl<T: DeserializeOwned + Send + Sync> NodeRegistrationComponent for T {}

/// The single node registration for a component type.
///
/// Stable identity and field schema are needed to decode packed nodes and
/// collect dependencies, so `component_descriptor` is canonical in every
/// build. Saving and default construction do not exist in runtime-only builds.
pub struct NodeComponentDescriptor {
    pub name: &'static str,
    pub descriptor: DescriptorRef,
    pub component_descriptor: ComponentDescriptor,
    pub type_id: ComponentTypeId,
    pub deserialize_fn: DeserializeFn,
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    pub serialize_fn: Option<SerializeFn>,
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    pub default_fn: Option<DefaultFn>,
    pub requires: Vec<&'static str>,
    pub asset_dependency_fn: Option<AssetDependencyFn>,
}

impl NodeComponentDescriptor {
    pub fn new(
        name: &'static str,
        type_id: ComponentTypeId,
        deserialize_fn: DeserializeFn,
        requires: Vec<&'static str>,
    ) -> Self {
        Self::with_descriptor(
            name,
            default_descriptor_ref_for_component(name),
            type_id,
            deserialize_fn,
            requires,
        )
    }

    pub fn with_descriptor(
        name: &'static str,
        descriptor: DescriptorRef,
        type_id: ComponentTypeId,
        deserialize_fn: DeserializeFn,
        requires: Vec<&'static str>,
    ) -> Self {
        let component_descriptor = component_descriptor(descriptor.key.clone(), name, ComponentDimension::Any);
        Self::with_component_descriptor(name, component_descriptor, type_id, deserialize_fn, requires)
    }

    pub fn with_component_descriptor(
        name: &'static str,
        component_descriptor: ComponentDescriptor,
        type_id: ComponentTypeId,
        deserialize_fn: DeserializeFn,
        requires: Vec<&'static str>,
    ) -> Self {
        Self {
            name,
            descriptor: DescriptorRef::new(component_descriptor.key.clone()),
            component_descriptor,
            type_id,
            deserialize_fn,
            #[cfg(any(feature = "authoring", all(test, feature = "std")))]
            serialize_fn: None,
            #[cfg(any(feature = "authoring", all(test, feature = "std")))]
            default_fn: None,
            requires,
            asset_dependency_fn: None,
        }
    }

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    pub fn with_authoring(mut self, serialize_fn: SerializeFn, default_fn: Option<DefaultFn>) -> Self {
        self.serialize_fn = Some(serialize_fn);
        self.default_fn = default_fn;
        self
    }

    pub fn with_asset_dependency_collector(mut self, collector: AssetDependencyFn) -> Self {
        self.asset_dependency_fn = Some(collector);
        self
    }
}

struct Registration {
    descriptor: NodeComponentDescriptor,
    /// Made when a node file first holds the component.
    stored_fields: Once<StoredFields>,
}

pub struct NodeComponentRegistry {
    by_name: HashMap<&'static str, Registration>,
    declaration_order: Vec<&'static str>,
    by_type_id: HashMap<ComponentTypeId, &'static str>,
    by_descriptor_id: HashMap<DescriptorId, &'static str>,
    by_descriptor_key: HashMap<DescriptorKey, &'static str>,
    /// Each group's members by name, sorted; see [`ComponentDescriptor::groups`].
    group_members: HashMap<DescriptorKey, Vec<&'static str>>,
    groups_by_id: HashMap<DescriptorId, DescriptorKey>,
    /// How many registrations were made.
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    revision: u64,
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
            declaration_order: Vec::new(),
            by_type_id: HashMap::new(),
            by_descriptor_id: HashMap::new(),
            by_descriptor_key: HashMap::new(),
            group_members: HashMap::new(),
            groups_by_id: HashMap::new(),
            #[cfg(any(feature = "authoring", all(test, feature = "std")))]
            revision: 0,
        }
    }

    /// A number that every registration raises.
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub fn register_runtime<T: 'static + NodeRegistrationComponent>(&mut self, name: &'static str) {
        let descriptor = serde_descriptor::<T>(
            name,
            component_descriptor(
                default_descriptor_key_for_component(name),
                name,
                ComponentDimension::Any,
            ),
        );
        self.register_custom(descriptor);
    }

    pub fn register_with_fields<T: 'static + NodeRegistrationComponent>(
        &mut self,
        name: &'static str,
        fields: Vec<FieldDescriptor>,
    ) {
        let mut component = component_descriptor(
            default_descriptor_key_for_component(name),
            name,
            ComponentDimension::Any,
        );
        component.fields = fields;
        self.register_custom(serde_descriptor::<T>(name, component));
    }

    pub fn register_with_component_descriptor<T: 'static + NodeRegistrationComponent>(
        &mut self,
        name: &'static str,
        component_descriptor: ComponentDescriptor,
    ) {
        self.register_custom(serde_descriptor::<T>(name, component_descriptor));
    }

    pub fn register_runtime_with_default<T: 'static + NodeRegistrationComponent + Default>(
        &mut self,
        name: &'static str,
    ) {
        let component = component_descriptor(
            default_descriptor_key_for_component(name),
            name,
            ComponentDimension::Any,
        );
        self.register_custom(NodeComponentDescriptor::serde_with_default::<T>(name, component));
    }

    pub fn register_with_default_and_fields<T: 'static + NodeRegistrationComponent + Default>(
        &mut self,
        name: &'static str,
        fields: Vec<FieldDescriptor>,
    ) {
        let mut component = component_descriptor(
            default_descriptor_key_for_component(name),
            name,
            ComponentDimension::Any,
        );
        component.fields = fields;
        self.register_custom(NodeComponentDescriptor::serde_with_default::<T>(name, component));
    }

    pub fn register_with_default_component_descriptor<T: 'static + NodeRegistrationComponent + Default>(
        &mut self,
        name: &'static str,
        component_descriptor: ComponentDescriptor,
    ) {
        self.register_custom(NodeComponentDescriptor::serde_with_default::<T>(
            name,
            component_descriptor,
        ));
    }

    pub fn register_custom(&mut self, descriptor: NodeComponentDescriptor) {
        #[cfg(any(feature = "authoring", all(test, feature = "std")))]
        {
            self.revision += 1;
        }
        if self.by_name.contains_key(descriptor.name) {
            for members in self.group_members.values_mut() {
                members.retain(|member| *member != descriptor.name);
            }
        } else {
            self.declaration_order.push(descriptor.name);
        }
        for group in &descriptor.component_descriptor.groups {
            let members = self.group_members.entry(group.key.clone()).or_default();
            if let Err(index) = members.binary_search(&descriptor.name) {
                members.insert(index, descriptor.name);
            }
            self.groups_by_id.insert(group.id, group.key.clone());
        }
        self.by_descriptor_id.insert(descriptor.descriptor.id, descriptor.name);
        self.by_descriptor_key
            .insert(descriptor.descriptor.key.clone(), descriptor.name);
        self.by_type_id.insert(descriptor.type_id, descriptor.name);
        self.by_name.insert(
            descriptor.name,
            Registration {
                descriptor,
                stored_fields: Once::new(),
            },
        );
    }

    pub fn get_by_name(&self, name: &str) -> Option<&NodeComponentDescriptor> {
        self.by_name.get(name).map(|registration| &registration.descriptor)
    }

    /// The stored fields of the component registered as `name`.
    pub(crate) fn stored_fields(&self, name: &'static str) -> &StoredFields {
        let registration = &self.by_name[name];
        registration
            .stored_fields
            .get_or_init(|| StoredFields::new(&registration.descriptor.component_descriptor))
    }

    pub fn get_name_by_type_id(&self, type_id: ComponentTypeId) -> Option<&'static str> {
        self.by_type_id.get(&type_id).copied()
    }

    pub fn get_by_descriptor_id(&self, id: DescriptorId) -> Option<&NodeComponentDescriptor> {
        self.by_descriptor_id.get(&id).and_then(|name| self.get_by_name(name))
    }

    pub fn get_by_descriptor_key(&self, key: &DescriptorKey) -> Option<&NodeComponentDescriptor> {
        self.by_descriptor_key.get(key).and_then(|name| self.get_by_name(name))
    }

    /// The component a node file stores under `key`: its name, its descriptor
    /// key or its descriptor id.
    pub fn get_by_stored_key(&self, key: &str) -> Option<&NodeComponentDescriptor> {
        self.get_by_name(key)
            .or_else(|| key.parse().ok().and_then(|id| self.get_by_descriptor_id(id)))
            .or_else(|| {
                DescriptorKey::new(key)
                    .ok()
                    .and_then(|key| self.get_by_descriptor_key(&key))
            })
    }

    pub fn get_field_by_ids(&self, component_id: DescriptorId, field_id: FieldId) -> Option<NodeFieldDescriptor<'_>> {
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

    pub fn resolve_saved_component(
        &self,
        _component_name: &str,
        descriptor_id: Option<DescriptorId>,
        _descriptor_key: Option<&DescriptorKey>,
    ) -> Option<&NodeComponentDescriptor> {
        descriptor_id.and_then(|id| self.get_by_descriptor_id(id))
    }

    /// The components that stand in for the group `group`, by name and sorted;
    /// empty when no registered component is a member of `group`.
    pub fn group_members(&self, group: &DescriptorKey) -> &[&'static str] {
        self.group_members.get(group).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The group whose key derives `id`, when `id` names a group rather than a
    /// component.
    pub fn group_by_descriptor_id(&self, id: DescriptorId) -> Option<&DescriptorKey> {
        self.groups_by_id.get(&id)
    }

    /// Whether `entity` has the component `key` names or, when `key` names a
    /// group, any member of it. A group never needs a component of its own:
    /// any member satisfies it.
    pub fn has_component_or_member(&self, world: &World, entity: Entity, key: &DescriptorKey) -> bool {
        let has = |descriptor: &NodeComponentDescriptor| world.has_component_by_id(entity, descriptor.type_id);
        match self.get_by_descriptor_key(key) {
            Some(descriptor) => has(descriptor),
            None => self
                .group_members(key)
                .iter()
                .filter_map(|member| self.get_by_name(member))
                .any(has),
        }
    }

    /// The group a node file names by its short name (the last segment of its
    /// key, such as `ParticleSystem3D`).
    pub(crate) fn group_named(&self, name: &str) -> Option<&DescriptorKey> {
        self.group_members
            .keys()
            .find(|group| group.as_str().rsplit('.').next() == Some(name))
    }

    /// The error for a node file that names the group `group` as if it were a
    /// component, or `None` when `group` is not a group.
    pub(crate) fn group_error(&self, group: &DescriptorKey) -> Option<NodeError> {
        let members = self.group_members(group);
        if members.is_empty() {
            return None;
        }
        Some(NodeError::ComponentGroup {
            group: group.as_str().to_string(),
            members: members.join(" or "),
        })
    }

    pub fn requires(&self, name: &str) -> &[&'static str] {
        self.get_by_name(name)
            .map(|descriptor| descriptor.requires.as_slice())
            .unwrap_or(&[])
    }

    pub fn descriptors(&self) -> impl Iterator<Item = &NodeComponentDescriptor> {
        self.declaration_order.iter().map(|name| &self.by_name[name].descriptor)
    }
}

impl Default for NodeComponentRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for NodeComponentRegistry {}

/// Whether `entity` has the component the descriptor key `key` names or, for
/// a group, any member of it, as the world's [`NodeComponentRegistry`] knows
/// them. False without a registry, or when `key` is not a valid key.
pub fn has_component_by_key(world: &World, entity: Entity, key: &str) -> bool {
    let Ok(key) = DescriptorKey::new(key) else {
        return false;
    };
    world
        .get_resource::<NodeComponentRegistry>()
        .is_some_and(|registry| registry.has_component_or_member(world, entity, &key))
}

/// Add to `entity` the component the descriptor key `key` names, every field
/// at its default: the registration decodes an empty field table, the table a
/// node file carries when it lists the component without fields. Returns the
/// component's name. A group is refused, because nothing says which of its
/// members to add.
pub fn add_default_component(world: &mut World, entity: Entity, key: &str) -> Result<&'static str, NodeError> {
    let (name, deserialize) = {
        let unknown = || NodeError::UnknownComponent(key.to_string());
        let key = DescriptorKey::new(key).map_err(|_| unknown())?;
        let registry = world
            .get_resource::<NodeComponentRegistry>()
            .ok_or(NodeError::ComponentRegistryMissing)?;
        match registry.get_by_descriptor_key(&key) {
            Some(descriptor) => (descriptor.name, descriptor.deserialize_fn.clone()),
            None => return Err(registry.group_error(&key).unwrap_or_else(unknown)),
        }
    };
    deserialize(world, entity, &acacia_binary::Value::Table(acacia_binary::Table::new()))?;
    Ok(name)
}

fn component_descriptor(key: DescriptorKey, name: &'static str, dimension: ComponentDimension) -> ComponentDescriptor {
    let descriptor = ComponentDescriptor::new(key, name, dimension);
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    let descriptor = descriptor.with_authoring(
        name,
        ComponentCategory::Custom("node".to_owned()),
        ComponentClassification::authoring(),
    );
    descriptor
}

fn deserialize_for<T: DeserializeOwned + Send + Sync + 'static>() -> DeserializeFn {
    Arc::new(|world, entity, value| {
        let component: T =
            acacia_binary::from_value(value.clone()).map_err(|error| NodeError::ComponentDeserialize {
                component: core::any::type_name::<T>().to_string(),
                message: error.to_string(),
            })?;
        world.add_component(entity, component);
        Ok(())
    })
}

fn serde_descriptor<T: 'static + NodeRegistrationComponent>(
    name: &'static str,
    component_descriptor: ComponentDescriptor,
) -> NodeComponentDescriptor {
    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        name,
        component_descriptor,
        ComponentTypeId::of::<T>(),
        deserialize_for::<T>(),
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    let descriptor = {
        let serialize_fn: SerializeFn = Arc::new(|world, entity| {
            world
                .get_component::<T>(entity)
                .map(|component| acacia_binary::to_value(&*component))
                .transpose()
                .map_err(|error| NodeError::ComponentSerialize {
                    component: core::any::type_name::<T>().to_string(),
                    message: error.to_string(),
                })
        });
        descriptor.with_authoring(serialize_fn, None)
    };
    descriptor
}

impl NodeComponentDescriptor {
    /// Serde codecs for `T` under `component_descriptor`, with `T::default()`
    /// as the default value: the registration
    /// [`NodeComponentRegistry::register_with_default_component_descriptor`]
    /// registers. A component whose registration is wrapped before it is
    /// registered, such as by [`crate::node_component::with_entity_ref_list`],
    /// starts from it.
    pub fn serde_with_default<T: 'static + NodeRegistrationComponent + Default>(
        name: &'static str,
        component_descriptor: ComponentDescriptor,
    ) -> Self {
        let descriptor = Self::with_component_descriptor(
            name,
            component_descriptor,
            ComponentTypeId::of::<T>(),
            deserialize_for::<T>(),
            Vec::new(),
        );
        #[cfg(any(feature = "authoring", all(test, feature = "std")))]
        let descriptor = {
            let serialize_fn: SerializeFn = Arc::new(|world, entity| {
                world
                    .get_component::<T>(entity)
                    .map(|component| acacia_binary::to_value(&*component))
                    .transpose()
                    .map_err(|error| NodeError::ComponentSerialize {
                        component: core::any::type_name::<T>().to_string(),
                        message: error.to_string(),
                    })
            });
            let default_fn: DefaultFn = Arc::new(|| {
                acacia_binary::to_value(T::default()).map_err(|error| NodeError::ComponentSerialize {
                    component: core::any::type_name::<T>().to_string(),
                    message: error.to_string(),
                })
            });
            descriptor.with_authoring(serialize_fn, Some(default_fn))
        };
        descriptor
    }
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
        if let FieldType::Table { fields } = &field.ty
            && let Some(found) = find_field_path_by_id(component_key, fields, path, field_id)
        {
            return Some(found);
        }
    }
    None
}

fn get_field_descriptor<'a>(fields: &'a [FieldDescriptor], path: &[String]) -> Option<&'a FieldDescriptor> {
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

#[cfg(all(test, feature = "std"))]
#[path = "tests/registry/mod.rs"]
mod tests;
