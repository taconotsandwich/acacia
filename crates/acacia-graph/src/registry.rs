use std::collections::HashMap;
use std::sync::Arc;

use acacia_api_desc::{DescriptorError, DescriptorId, DescriptorKey, DescriptorRef};

use crate::descriptor::validate_descriptor_ref;
use crate::{EdgeKindDescriptor, GraphSchemaProvider, GraphTypeDescriptor, NodeKindDescriptor};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterOutcome {
    Registered,
    AlreadyRegistered,
}

#[derive(Debug, thiserror::Error)]
pub enum GraphRegistryError {
    #[error(transparent)]
    Descriptor(#[from] DescriptorError),
    #[error("graph descriptor conflict for key '{0}'")]
    KeyConflict(DescriptorKey),
    #[error("graph descriptor conflict for id '{0}'")]
    IdConflict(DescriptorId),
    #[error("graph schema provider conflict for domain '{0}'")]
    SchemaConflict(DescriptorKey),
    #[error("graph template '{template}' is invalid: {message}")]
    Template { template: DescriptorKey, message: String },
    #[error("point surface of node kind '{node_kind}' is invalid: {message}")]
    PointSurface { node_kind: DescriptorKey, message: String },
    #[error("node preview of node kind '{node_kind}' is invalid: {message}")]
    NodePreview { node_kind: DescriptorKey, message: String },
    #[error("subgraph spec of node kind '{node_kind}' is invalid: {message}")]
    Subgraph { node_kind: DescriptorKey, message: String },
    #[error("edge kind '{edge_kind}' references undeclared port type '{data_type}'")]
    EdgePortType {
        edge_kind: DescriptorKey,
        data_type: DescriptorKey,
    },
    #[error("port '{port}' of node kind '{node_kind}' references undeclared data type '{data_type}'")]
    NodePortType {
        node_kind: DescriptorKey,
        port: DescriptorKey,
        data_type: DescriptorKey,
    },
}

trait RegisteredDescriptor: Clone + PartialEq {
    fn reference(&self) -> &DescriptorRef;
}

impl RegisteredDescriptor for GraphTypeDescriptor {
    fn reference(&self) -> &DescriptorRef {
        &self.reference
    }
}

impl RegisteredDescriptor for EdgeKindDescriptor {
    fn reference(&self) -> &DescriptorRef {
        &self.reference
    }
}

impl RegisteredDescriptor for NodeKindDescriptor {
    fn reference(&self) -> &DescriptorRef {
        &self.reference
    }
}

struct DescriptorStore<T> {
    values: Vec<T>,
    by_key: HashMap<DescriptorKey, usize>,
    by_id: HashMap<DescriptorId, usize>,
}

impl<T> Default for DescriptorStore<T> {
    fn default() -> Self {
        Self {
            values: Vec::new(),
            by_key: HashMap::new(),
            by_id: HashMap::new(),
        }
    }
}

impl<T: RegisteredDescriptor> DescriptorStore<T> {
    fn register(&mut self, descriptor: T) -> Result<RegisterOutcome, GraphRegistryError> {
        validate_descriptor_ref(descriptor.reference())?;
        let reference = descriptor.reference();
        if let Some(index) = self.by_key.get(&reference.key).copied() {
            return if self.values[index] == descriptor {
                Ok(RegisterOutcome::AlreadyRegistered)
            } else {
                Err(GraphRegistryError::KeyConflict(reference.key.clone()))
            };
        }
        if self.by_id.contains_key(&reference.id) {
            return Err(GraphRegistryError::IdConflict(reference.id));
        }
        let index = self.values.len();
        self.by_key.insert(reference.key.clone(), index);
        self.by_id.insert(reference.id, index);
        self.values.push(descriptor);
        Ok(RegisterOutcome::Registered)
    }

    fn get_by_key(&self, key: &DescriptorKey) -> Option<&T> {
        self.by_key.get(key).map(|index| &self.values[*index])
    }

    fn get(&self, id: DescriptorId) -> Option<&T> {
        self.by_id.get(&id).map(|index| &self.values[*index])
    }

    fn values(&self) -> &[T] {
        &self.values
    }
}

#[derive(Default)]
pub struct GraphTypeRegistry(DescriptorStore<GraphTypeDescriptor>);

impl GraphTypeRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, descriptor: GraphTypeDescriptor) -> Result<RegisterOutcome, GraphRegistryError> {
        self.0.register(descriptor)
    }

    pub fn get_by_key(&self, key: &DescriptorKey) -> Option<&GraphTypeDescriptor> {
        self.0.get_by_key(key)
    }

    pub fn get(&self, id: DescriptorId) -> Option<&GraphTypeDescriptor> {
        self.0.get(id)
    }

    pub fn values(&self) -> &[GraphTypeDescriptor] {
        self.0.values()
    }
}

#[derive(Default)]
pub struct EdgeKindRegistry(DescriptorStore<EdgeKindDescriptor>);

impl EdgeKindRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, descriptor: EdgeKindDescriptor) -> Result<RegisterOutcome, GraphRegistryError> {
        self.0.register(descriptor)
    }

    pub fn get_by_key(&self, key: &DescriptorKey) -> Option<&EdgeKindDescriptor> {
        self.0.get_by_key(key)
    }

    pub fn get(&self, id: DescriptorId) -> Option<&EdgeKindDescriptor> {
        self.0.get(id)
    }

    pub fn values(&self) -> &[EdgeKindDescriptor] {
        self.0.values()
    }
}

#[derive(Default)]
pub struct NodeKindRegistry(DescriptorStore<NodeKindDescriptor>);

impl NodeKindRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, descriptor: NodeKindDescriptor) -> Result<RegisterOutcome, GraphRegistryError> {
        self.0.register(descriptor)
    }

    pub fn get_by_key(&self, key: &DescriptorKey) -> Option<&NodeKindDescriptor> {
        self.0.get_by_key(key)
    }

    pub fn get(&self, id: DescriptorId) -> Option<&NodeKindDescriptor> {
        self.0.get(id)
    }

    pub fn values(&self) -> &[NodeKindDescriptor] {
        self.0.values()
    }
}

#[derive(Default)]
pub struct GraphSchemaRegistry {
    providers: HashMap<DescriptorKey, Arc<dyn GraphSchemaProvider>>,
}

impl GraphSchemaRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, provider: Arc<dyn GraphSchemaProvider>) -> Result<(), GraphRegistryError> {
        let domain = provider.schema().domain;
        validate_descriptor_ref(&domain)?;
        if self.providers.contains_key(&domain.key) {
            return Err(GraphRegistryError::SchemaConflict(domain.key));
        }
        self.providers.insert(domain.key, provider);
        Ok(())
    }

    pub fn get(&self, domain: &DescriptorKey) -> Option<&Arc<dyn GraphSchemaProvider>> {
        self.providers.get(domain)
    }

    pub fn len(&self) -> usize {
        self.providers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.providers.is_empty()
    }
}
