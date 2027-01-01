use std::collections::{HashMap, HashSet};

use acacia_core::{AssetId, NodePose2D, NodePose3D, Quaternion, Vector2, Vector3};
use acacia_node::NodeDimension;
use acacia_scripting_core::spawn::SpawnPlacement;
use uuid::Uuid;

use super::{Cursor, NetworkEntityId, ReplicationWireError};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReplicatedNodeSource {
    pub asset: AssetId,
    pub source_node: Uuid,
    pub instance_root: NetworkEntityId,
}

/// Initial authored identity, hierarchy, and local pose of one replicated node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReplicatedNode {
    pub entity: NetworkEntityId,
    pub dimension: NodeDimension,
    pub parent: Option<NetworkEntityId>,
    pub source: Option<ReplicatedNodeSource>,
    pub local_pose: Option<SpawnPlacement>,
}

impl ReplicatedNode {
    pub const fn new(entity: NetworkEntityId, dimension: NodeDimension) -> Self {
        Self {
            entity,
            dimension,
            parent: None,
            source: None,
            local_pose: None,
        }
    }

    pub(crate) fn encoded_len(&self) -> usize {
        19 + usize::from(self.source.is_some()) * 40
            + match self.local_pose {
                None => 0,
                Some(SpawnPlacement::D2(_)) => 20,
                Some(SpawnPlacement::D3(_)) => 40,
            }
    }

    fn validate(&self) -> Result<(), ReplicationWireError> {
        if self.parent == Some(self.entity) {
            return Err(ReplicationWireError::InvalidNodeParent);
        }
        if self
            .source
            .is_some_and(|source| source.asset.value().is_nil() || source.source_node.is_nil())
        {
            return Err(ReplicationWireError::InvalidNodeSource);
        }
        let valid = match self.local_pose {
            None => true,
            Some(SpawnPlacement::D2(pose)) => {
                self.dimension == NodeDimension::D2
                    && pose.position.is_finite()
                    && pose.rotation.is_finite()
                    && pose.scale.is_finite()
            }
            Some(SpawnPlacement::D3(pose)) => {
                let length = pose.rotation.length_squared();
                self.dimension == NodeDimension::D3
                    && pose.position.is_finite()
                    && pose.scale.is_finite()
                    && pose.rotation.is_finite()
                    && length.is_finite()
                    && length > 0.0
            }
        };
        if !valid {
            return Err(ReplicationWireError::InvalidNodePose);
        }
        Ok(())
    }

    pub(super) fn encode(&self, output: &mut Vec<u8>) {
        output.extend_from_slice(&self.entity.value().to_le_bytes());
        output.push(acacia_node::engine::node_dimension_as_u8(self.dimension));
        output.extend_from_slice(&self.parent.map_or(0, NetworkEntityId::value).to_le_bytes());
        output.push(u8::from(self.source.is_some()));
        if let Some(source) = self.source {
            output.extend_from_slice(source.asset.value().as_bytes());
            output.extend_from_slice(source.source_node.as_bytes());
            output.extend_from_slice(&source.instance_root.value().to_le_bytes());
        }
        output.push(match self.local_pose {
            None => 0,
            Some(SpawnPlacement::D2(_)) => 1,
            Some(SpawnPlacement::D3(_)) => 2,
        });
        match self.local_pose {
            None => {}
            Some(SpawnPlacement::D2(pose)) => {
                for value in pose
                    .position
                    .to_array()
                    .into_iter()
                    .chain([pose.rotation])
                    .chain(pose.scale.to_array())
                {
                    output.extend_from_slice(&value.to_le_bytes());
                }
            }
            Some(SpawnPlacement::D3(pose)) => {
                for value in pose
                    .position
                    .to_array()
                    .into_iter()
                    .chain(pose.rotation.to_array())
                    .chain(pose.scale.to_array())
                {
                    output.extend_from_slice(&value.to_le_bytes());
                }
            }
        }
    }

    pub(super) fn decode(cursor: &mut Cursor<'_>) -> Result<Self, ReplicationWireError> {
        let entity = NetworkEntityId::new(cursor.read_u64()?).ok_or(ReplicationWireError::InvalidHeader)?;
        let dimension = acacia_node::engine::node_dimension_from_u8(cursor.read_array::<1>()?[0])
            .ok_or(ReplicationWireError::InvalidNodeDimension)?;
        let parent = NetworkEntityId::new(cursor.read_u64()?);
        let source = match cursor.read_array::<1>()?[0] {
            0 => None,
            1 => Some(ReplicatedNodeSource {
                asset: AssetId::from_uuid(Uuid::from_bytes(cursor.read_array()?)),
                source_node: Uuid::from_bytes(cursor.read_array()?),
                instance_root: NetworkEntityId::new(cursor.read_u64()?)
                    .ok_or(ReplicationWireError::InvalidNodeSource)?,
            }),
            _ => return Err(ReplicationWireError::InvalidNodeSource),
        };
        let local_pose = match cursor.read_array::<1>()?[0] {
            0 => None,
            1 => {
                let values = read_floats::<5>(cursor)?;
                Some(SpawnPlacement::D2(NodePose2D::new(
                    Vector2::new(values[0], values[1]),
                    values[2],
                    Vector2::new(values[3], values[4]),
                )))
            }
            2 => {
                let values = read_floats::<10>(cursor)?;
                Some(SpawnPlacement::D3(NodePose3D::new(
                    Vector3::new(values[0], values[1], values[2]),
                    Quaternion::new(values[3], values[4], values[5], values[6]),
                    Vector3::new(values[7], values[8], values[9]),
                )))
            }
            _ => return Err(ReplicationWireError::InvalidNodePose),
        };
        let node = Self {
            entity,
            dimension,
            parent,
            source,
            local_pose,
        };
        node.validate()?;
        Ok(node)
    }
}

fn read_floats<const N: usize>(cursor: &mut Cursor<'_>) -> Result<[f32; N], ReplicationWireError> {
    let mut values = [0.0; N];
    for value in &mut values {
        *value = f32::from_le_bytes(cursor.read_array()?);
    }
    Ok(values)
}

pub(super) fn validate_nodes(
    nodes: &[ReplicatedNode],
    despawns: &[NetworkEntityId],
) -> Result<(), ReplicationWireError> {
    let by_id: HashMap<_, _> = nodes.iter().map(|node| (node.entity, node)).collect();
    let mut complete = HashSet::new();
    for node in nodes {
        let mut path = HashSet::new();
        let mut current = Some(node.entity);
        while let Some(id) = current.filter(|id| !complete.contains(id)) {
            if !path.insert(id) {
                return Err(ReplicationWireError::InvalidNodeParent);
            }
            current = by_id.get(&id).and_then(|node| node.parent);
        }
        complete.extend(path);
    }
    let mut sources = HashSet::new();
    for node in nodes {
        node.validate()?;
        if node
            .parent
            .is_some_and(|parent| despawns.binary_search(&parent).is_ok())
        {
            return Err(ReplicationWireError::InvalidNodeParent);
        }
        if let Some(source) = node.source {
            let root = by_id
                .get(&source.instance_root)
                .and_then(|root| root.source)
                .ok_or(ReplicationWireError::InvalidNodeSource)?;
            if root.instance_root != source.instance_root
                || root.asset != source.asset
                || !sources.insert((source.instance_root, source.source_node))
            {
                return Err(ReplicationWireError::InvalidNodeSource);
            }
        }
    }
    Ok(())
}
