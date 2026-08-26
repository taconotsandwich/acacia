use acacia_node::NodeFile;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimeNodeFileProjection {
    canonical_public_bytes: Vec<u8>,
}

impl RuntimeNodeFileProjection {
    #[must_use]
    pub fn canonical_public_bytes(&self) -> &[u8] {
        &self.canonical_public_bytes
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimeTransform3dProjection {
    position_bits: [u32; 3],
    rotation_bits: [u32; 4],
    scale_bits: [u32; 3],
}

impl RuntimeTransform3dProjection {
    #[must_use]
    pub fn position_bits(&self) -> [u32; 3] {
        self.position_bits
    }

    #[must_use]
    pub fn rotation_bits(&self) -> [u32; 4] {
        self.rotation_bits
    }

    #[must_use]
    pub fn scale_bits(&self) -> [u32; 3] {
        self.scale_bits
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimeNode3dProjection {
    name: String,
    dimension: String,
    transform: RuntimeTransform3dProjection,
}

impl RuntimeNode3dProjection {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn dimension(&self) -> &str {
        &self.dimension
    }

    #[must_use]
    pub fn transform(&self) -> &RuntimeTransform3dProjection {
        &self.transform
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimeRootNodeProjection {
    source_index: usize,
    name: String,
    dimension: String,
}

impl RuntimeRootNodeProjection {
    #[must_use]
    pub fn source_index(&self) -> usize {
        self.source_index
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn dimension(&self) -> &str {
        &self.dimension
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimeWorldRootsProjection {
    world_name: String,
    roots: Vec<RuntimeRootNodeProjection>,
}

impl RuntimeWorldRootsProjection {
    #[must_use]
    pub fn world_name(&self) -> &str {
        &self.world_name
    }

    #[must_use]
    pub fn roots(&self) -> &[RuntimeRootNodeProjection] {
        &self.roots
    }
}

pub fn project_named_3d_node(
    world: &NodeFile,
    expected_name: &str,
) -> Result<RuntimeNode3dProjection, String> {
    let mut matching = world.nodes.iter().filter(|node| &*node.name == expected_name);
    let node = matching
        .next()
        .ok_or_else(|| format!("runtime snapshot has no node named `{expected_name}`"))?;
    if matching.next().is_some() {
        return Err(format!(
            "runtime snapshot has more than one node named `{expected_name}`"
        ));
    }
    let dimension = node
        .dimension
        .as_deref()
        .ok_or_else(|| format!("runtime node `{expected_name}` has no dimension"))?;
    if dimension != "3d" {
        return Err(format!(
            "runtime node `{expected_name}` has dimension `{dimension}`; expected `3d`"
        ));
    }
    let transform = node
        .transform_3d
        .as_ref()
        .ok_or_else(|| format!("runtime node `{expected_name}` has no 3D transform"))?;
    Ok(RuntimeNode3dProjection {
        name: node.name.to_string(),
        dimension: dimension.to_owned(),
        transform: RuntimeTransform3dProjection {
            position_bits: transform.position.map(f32::to_bits),
            rotation_bits: transform.rotation.map(f32::to_bits),
            scale_bits: transform.scale.map(f32::to_bits),
        },
    })
}

pub fn project_complete_node_file(world: &NodeFile) -> Result<RuntimeNodeFileProjection, String> {
    let canonical_public_bytes = serde_json::to_vec(world)
        .map_err(|error| format!("serialize complete runtime NodeFile projection: {error}"))?;
    Ok(RuntimeNodeFileProjection {
        canonical_public_bytes,
    })
}

#[must_use]
pub fn project_world_roots(world: &NodeFile) -> RuntimeWorldRootsProjection {
    let roots = world
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.parent.is_none())
        .map(|(source_index, node)| RuntimeRootNodeProjection {
            source_index,
            name: node.name.to_string(),
            dimension: node
                .dimension
                .as_deref()
                .unwrap_or("general")
                .to_owned(),
        })
        .collect();
    RuntimeWorldRootsProjection {
        world_name: world.header.name.clone(),
        roots,
    }
}

#[cfg(test)]
#[path = "../../tests/scenario/oracles/runtime/mod.rs"]
mod tests;
