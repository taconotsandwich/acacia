use std::collections::{HashMap, HashSet};

use acacia_core::AssetId;
use acacia_node::NodeDimension;
use acacia_scripting_core::spawn::SpawnPlacement;
use uuid::Uuid;

use super::{Cursor, EcsIrWireError, NetworkEntityId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EcsIrNodeSource {
    pub asset: AssetId,
    pub source_node: Uuid,
    pub instance_root: NetworkEntityId,
}

/// Initial authored identity, hierarchy, and local pose of one replicated node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EcsIrNode {
    pub entity: NetworkEntityId,
    pub dimension: NodeDimension,
    pub parent: Option<NetworkEntityId>,
    pub source: Option<EcsIrNodeSource>,
    pub local_pose: Option<SpawnPlacement>,
}

impl EcsIrNode {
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
                Some(SpawnPlacement::D2 { .. }) => 20,
                Some(SpawnPlacement::D3 { .. }) => 40,
            }
    }

    fn validate(&self) -> Result<(), EcsIrWireError> {
        if self.parent == Some(self.entity) {
            return Err(EcsIrWireError::InvalidNodeParent);
        }
        if self
            .source
            .is_some_and(|source| source.asset.uuid().is_nil() || source.source_node.is_nil())
        {
            return Err(EcsIrWireError::InvalidNodeSource);
        }
        let valid = match self.local_pose {
            None => true,
            Some(SpawnPlacement::D2 {
                position,
                rotation,
                scale,
            }) => {
                self.dimension == NodeDimension::D2
                    && position
                        .into_iter()
                        .chain(scale)
                        .chain([rotation])
                        .all(f32::is_finite)
            }
            Some(SpawnPlacement::D3 {
                position,
                rotation,
                scale,
            }) => {
                let length: f32 = rotation.iter().map(|value| value * value).sum();
                self.dimension == NodeDimension::D3
                    && position
                        .into_iter()
                        .chain(scale)
                        .chain(rotation)
                        .all(f32::is_finite)
                    && length.is_finite()
                    && length > 0.0
            }
        };
        if !valid {
            return Err(EcsIrWireError::InvalidNodePose);
        }
        Ok(())
    }

    pub(super) fn encode(&self, output: &mut Vec<u8>) {
        output.extend_from_slice(&self.entity.get().to_le_bytes());
        output.push(self.dimension.as_u8());
        output.extend_from_slice(&self.parent.map_or(0, NetworkEntityId::get).to_le_bytes());
        output.push(u8::from(self.source.is_some()));
        if let Some(source) = self.source {
            output.extend_from_slice(source.asset.uuid().as_bytes());
            output.extend_from_slice(source.source_node.as_bytes());
            output.extend_from_slice(&source.instance_root.get().to_le_bytes());
        }
        output.push(match self.local_pose {
            None => 0,
            Some(SpawnPlacement::D2 { .. }) => 1,
            Some(SpawnPlacement::D3 { .. }) => 2,
        });
        match self.local_pose {
            None => {}
            Some(SpawnPlacement::D2 {
                position,
                rotation,
                scale,
            }) => {
                for value in position.into_iter().chain([rotation]).chain(scale) {
                    output.extend_from_slice(&value.to_le_bytes());
                }
            }
            Some(SpawnPlacement::D3 {
                position,
                rotation,
                scale,
            }) => {
                for value in position.into_iter().chain(rotation).chain(scale) {
                    output.extend_from_slice(&value.to_le_bytes());
                }
            }
        }
    }

    pub(super) fn decode(cursor: &mut Cursor<'_>) -> Result<Self, EcsIrWireError> {
        let entity =
            NetworkEntityId::new(cursor.read_u64()?).ok_or(EcsIrWireError::InvalidHeader)?;
        let dimension = NodeDimension::from_u8(cursor.read_array::<1>()?[0])
            .ok_or(EcsIrWireError::InvalidNodeDimension)?;
        let parent = NetworkEntityId::new(cursor.read_u64()?);
        let source = match cursor.read_array::<1>()?[0] {
            0 => None,
            1 => Some(EcsIrNodeSource {
                asset: AssetId::from_uuid(Uuid::from_bytes(cursor.read_array()?)),
                source_node: Uuid::from_bytes(cursor.read_array()?),
                instance_root: NetworkEntityId::new(cursor.read_u64()?)
                    .ok_or(EcsIrWireError::InvalidNodeSource)?,
            }),
            _ => return Err(EcsIrWireError::InvalidNodeSource),
        };
        let local_pose = match cursor.read_array::<1>()?[0] {
            0 => None,
            1 => {
                let values = read_floats::<5>(cursor)?;
                Some(SpawnPlacement::D2 {
                    position: [values[0], values[1]],
                    rotation: values[2],
                    scale: [values[3], values[4]],
                })
            }
            2 => {
                let values = read_floats::<10>(cursor)?;
                Some(SpawnPlacement::D3 {
                    position: [values[0], values[1], values[2]],
                    rotation: [values[3], values[4], values[5], values[6]],
                    scale: [values[7], values[8], values[9]],
                })
            }
            _ => return Err(EcsIrWireError::InvalidNodePose),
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

fn read_floats<const N: usize>(cursor: &mut Cursor<'_>) -> Result<[f32; N], EcsIrWireError> {
    let mut values = [0.0; N];
    for value in &mut values {
        *value = f32::from_le_bytes(cursor.read_array()?);
    }
    Ok(values)
}

pub(super) fn validate_nodes(
    nodes: &[EcsIrNode],
    despawns: &[NetworkEntityId],
) -> Result<(), EcsIrWireError> {
    let by_id: HashMap<_, _> = nodes.iter().map(|node| (node.entity, node)).collect();
    let mut complete = HashSet::new();
    for node in nodes {
        let mut path = HashSet::new();
        let mut current = Some(node.entity);
        while let Some(id) = current.filter(|id| !complete.contains(id)) {
            if !path.insert(id) {
                return Err(EcsIrWireError::InvalidNodeParent);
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
            return Err(EcsIrWireError::InvalidNodeParent);
        }
        if let Some(source) = node.source {
            let root = by_id
                .get(&source.instance_root)
                .and_then(|root| root.source)
                .ok_or(EcsIrWireError::InvalidNodeSource)?;
            if root.instance_root != source.instance_root
                || root.asset != source.asset
                || !sources.insert((source.instance_root, source.source_node))
            {
                return Err(EcsIrWireError::InvalidNodeSource);
            }
        }
    }
    Ok(())
}
