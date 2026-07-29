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
    let mut matching = world.nodes.iter().filter(|node| node.name == expected_name);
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
        name: node.name.clone(),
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
            name: node.name.clone(),
            dimension: node
                .dimension
                .clone()
                .unwrap_or_else(|| "general".to_owned()),
        })
        .collect();
    RuntimeWorldRootsProjection {
        world_name: world.header.name.clone(),
        roots,
    }
}

#[cfg(test)]
mod tests {
    use acacia_node::parse_node_file;

    use super::{project_complete_node_file, project_named_3d_node, project_world_roots};

    #[test]
    fn transform_projection_distinguishes_positive_and_negative_zero() {
        let positive_world = world_with_position("0.0");
        let negative_world = world_with_position("-0.0");

        let positive = project_named_3d_node(&positive_world, "Root").unwrap();
        let negative = project_named_3d_node(&negative_world, "Root").unwrap();

        assert_ne!(positive, negative);
        assert_eq!(positive.transform().position_bits()[0], 0.0_f32.to_bits());
        assert_eq!(
            negative.transform().position_bits()[0],
            (-0.0_f32).to_bits()
        );
        assert_ne!(
            project_complete_node_file(&positive_world).unwrap(),
            project_complete_node_file(&negative_world).unwrap()
        );
    }

    #[test]
    fn roots_are_fixture_specific_and_preserve_source_order() {
        let world = parse_node_file(
            r#"
[node_file]
id = "3eab85aa-baf0-48e5-95ad-65d7f8816ed7"
name = "main"
format_version = 1

[[node]]
id = "0c1ce500-786f-49e8-b572-728ac98b2c3f"
name = "First"
dimension = "3d"

[[node]]
id = "730b7d2e-7476-470a-87f5-525f75d12bcf"
name = "Second"
dimension = "3d"
"#,
        )
        .unwrap();

        let projection = project_world_roots(&world);

        assert_eq!(projection.world_name(), "main");
        assert_eq!(projection.roots().len(), 2);
        assert_eq!(projection.roots()[0].source_index(), 0);
        assert_eq!(projection.roots()[0].name(), "First");
        assert_eq!(projection.roots()[1].source_index(), 1);
        assert_eq!(projection.roots()[1].name(), "Second");
    }

    #[test]
    fn named_projection_rejects_missing_duplicate_and_non_3d_nodes() {
        let single = world_with_position("0.0");
        let missing = project_named_3d_node(&single, "Missing").unwrap_err();
        assert!(missing.contains("no node named `Missing`"), "{missing}");

        let duplicate = parse_node_file(
            r#"
[node_file]
id = "3eab85aa-baf0-48e5-95ad-65d7f8816ed7"
name = "main"
format_version = 1

[[node]]
id = "0c1ce500-786f-49e8-b572-728ac98b2c3f"
name = "Root"
dimension = "3d"

[[node]]
id = "730b7d2e-7476-470a-87f5-525f75d12bcf"
name = "Root"
dimension = "3d"
"#,
        )
        .unwrap();
        let duplicate = project_named_3d_node(&duplicate, "Root").unwrap_err();
        assert!(
            duplicate.contains("more than one node named `Root`"),
            "{duplicate}"
        );

        let non_3d = parse_node_file(
            r#"
[node_file]
id = "3eab85aa-baf0-48e5-95ad-65d7f8816ed7"
name = "main"
format_version = 1

[[node]]
id = "0c1ce500-786f-49e8-b572-728ac98b2c3f"
name = "Root"
dimension = "general"
"#,
        )
        .unwrap();
        let non_3d = project_named_3d_node(&non_3d, "Root").unwrap_err();
        assert!(non_3d.contains("dimension `general`"), "{non_3d}");
    }

    fn world_with_position(position_x: &str) -> acacia_node::NodeFile {
        parse_node_file(&format!(
            r#"
[node_file]
id = "3eab85aa-baf0-48e5-95ad-65d7f8816ed7"
name = "main"
format_version = 1

[[node]]
id = "0c1ce500-786f-49e8-b572-728ac98b2c3f"
name = "Root"
dimension = "3d"

[node.transform_3d]
position = [{position_x}, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
        ))
        .unwrap()
    }
}
