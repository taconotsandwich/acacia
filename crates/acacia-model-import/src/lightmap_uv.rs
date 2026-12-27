use std::borrow::Cow;
use std::fmt;

use acacia_asset::AssetRegistryError;

use crate::{ModelDocument, ModelImportSettings};

#[derive(Debug, Clone, PartialEq)]
struct Atlas {
    uvs: Vec<[f32; 2]>,
    vertex_sources: Vec<u32>,
    indices: Vec<u32>,
    width: u32,
    height: u32,
}

#[derive(Debug, PartialEq, Eq)]
enum GenerateError {
    InvalidMesh,
    InvalidOptions,
    Parameterization,
    InvalidOutput,
}

impl fmt::Display for GenerateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMesh => f.write_str("lightmap UV generation needs finite, nondegenerate indexed triangles"),
            Self::InvalidOptions => {
                f.write_str("lightmap UV resolution must be 16..=4096 and padding less than half the resolution")
            }
            Self::Parameterization => f.write_str("brigalow could not parameterize and pack the mesh"),
            Self::InvalidOutput => f.write_str("brigalow returned invalid UVs or vertex references"),
        }
    }
}

impl std::error::Error for GenerateError {}

pub(crate) fn prepare<'a>(
    document: &'a ModelDocument,
    settings: &ModelImportSettings,
) -> Result<Cow<'a, ModelDocument>, AssetRegistryError> {
    if !settings.lightmap_uvs.generate_lightmap_uvs
        || document
            .meshes
            .iter()
            .all(|mesh| mesh.uv_sets.len() >= 2 || mesh.positions.is_empty())
    {
        return Ok(Cow::Borrowed(document));
    }
    let mut prepared = document.clone();
    for mesh in &mut prepared.meshes {
        if mesh.uv_sets.len() >= 2 || mesh.positions.is_empty() {
            continue;
        }
        let atlas = generate(
            &mesh.positions,
            &mesh.indices,
            settings.lightmap_uvs.padding_texels,
            settings.lightmap_uvs.resolution,
        )
        .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
        let count = mesh.positions.len();
        let remap = &atlas.vertex_sources;
        let tangents = crate::emit::mesh::tangents(mesh);
        mesh.positions = remap_attribute(&mesh.positions, count, remap, "positions")?;
        mesh.normals = remap_attribute(&mesh.normals, count, remap, "normals")?;
        mesh.tangents = remap_attribute(&tangents, count, remap, "tangents")?;
        mesh.colors = remap_attribute(&mesh.colors, count, remap, "colors")?;
        for uv in &mut mesh.uv_sets {
            *uv = remap_attribute(uv, count, remap, "UV set")?;
        }
        mesh.uv_sets.resize_with(2, Vec::new);
        mesh.uv_sets[1] = atlas.uvs;
        mesh.indices = atlas.indices;
        // Skins and morphs can be shared by several meshes. Each remapped mesh
        // gets its own copy, based on the original document's vertex order.
        if let Some(index) = mesh.skin {
            let mut skin = document
                .skins
                .get(index)
                .cloned()
                .ok_or_else(|| invalid("skin index"))?;
            skin.influences = remap_attribute(&skin.influences, count, remap, "skin influences")?;
            mesh.skin = Some(prepared.skins.len());
            prepared.skins.push(skin);
        }
        for index in &mut mesh.morph_targets {
            let mut morph = document
                .morphs
                .get(*index)
                .cloned()
                .ok_or_else(|| invalid("morph index"))?;
            morph.position_deltas = remap_attribute(&morph.position_deltas, count, remap, "morph positions")?;
            morph.normal_deltas = remap_attribute(&morph.normal_deltas, count, remap, "morph normals")?;
            *index = prepared.morphs.len();
            prepared.morphs.push(morph);
        }
    }
    Ok(Cow::Owned(prepared))
}

fn generate(
    positions: &[[f32; 3]],
    indices: &[u32],
    padding_texels: u32,
    resolution: u32,
) -> Result<Atlas, GenerateError> {
    if !(16..=4096).contains(&resolution) || padding_texels >= resolution / 2 {
        return Err(GenerateError::InvalidOptions);
    }
    let vertex_count = u32::try_from(positions.len()).map_err(|_| GenerateError::InvalidMesh)?;
    let index_count = u32::try_from(indices.len()).map_err(|_| GenerateError::InvalidMesh)?;
    if positions.is_empty()
        || indices.is_empty()
        || !indices.len().is_multiple_of(3)
        || positions.iter().flatten().any(|value| !value.is_finite())
        || indices.iter().any(|&index| index >= vertex_count)
    {
        return Err(GenerateError::InvalidMesh);
    }
    let normalized = normalize_positions(positions, indices)?;
    let raw = pack_single_atlas(&normalized, indices, padding_texels, resolution)?;
    extract_validated_atlas(&raw, vertex_count, index_count, indices)
}

fn normalize_positions(positions: &[[f32; 3]], indices: &[u32]) -> Result<Vec<[f32; 3]>, GenerateError> {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for point in positions {
        for axis in 0..3 {
            min[axis] = min[axis].min(f64::from(point[axis]));
            max[axis] = max[axis].max(f64::from(point[axis]));
        }
    }
    let scale = (0..3).map(|axis| max[axis] - min[axis]).fold(0.0, f64::max);
    if scale == 0.0 {
        return Err(GenerateError::InvalidMesh);
    }
    let normalized: Vec<[f32; 3]> = positions
        .iter()
        .map(|point| std::array::from_fn(|axis| ((f64::from(point[axis]) - min[axis]) / scale) as f32))
        .collect();
    for triangle in indices.as_chunks::<3>().0 {
        let [a, b, c] = [triangle[0], triangle[1], triangle[2]].map(|i| normalized[i as usize]);
        let ab: [f64; 3] = std::array::from_fn(|i| f64::from(b[i]) - f64::from(a[i]));
        let ac: [f64; 3] = std::array::from_fn(|i| f64::from(c[i]) - f64::from(a[i]));
        if (0..3).all(|i| ab[(i + 1) % 3] * ac[(i + 2) % 3] == ab[(i + 2) % 3] * ac[(i + 1) % 3]) {
            return Err(GenerateError::InvalidMesh);
        }
    }
    Ok(normalized)
}

fn pack_single_atlas(
    normalized: &[[f32; 3]],
    indices: &[u32],
    padding_texels: u32,
    resolution: u32,
) -> Result<brigalow::Atlas, GenerateError> {
    let mut raw = brigalow::Atlas::new();
    raw.add_mesh(&brigalow::MeshDecl::from_positions_and_indices(
        normalized.as_flattened(),
        indices,
    ))
    .map_err(|_| GenerateError::Parameterization)?;
    let charts = brigalow::ChartOptions::default();
    let mut pack = brigalow::PackOptions {
        padding: padding_texels,
        resolution,
        brute_force: true,
        ..Default::default()
    };
    raw.generate(&charts, &pack);
    // Estimate density once, then pack at the requested texel resolution.
    // Reduce density in a bounded, fixed order until one atlas holds all charts.
    pack.texels_per_unit = raw.texels_per_unit();
    for _ in 0..32 {
        raw.pack_charts(&pack);
        if raw.atlas_count() == 1 {
            break;
        }
        pack.texels_per_unit *= 0.5;
    }
    if raw.mesh_count() != 1 || raw.atlas_count() != 1 || raw.width() == 0 || raw.height() == 0 {
        return Err(GenerateError::Parameterization);
    }
    Ok(raw)
}

fn extract_validated_atlas(
    raw: &brigalow::Atlas,
    vertex_count: u32,
    index_count: u32,
    indices: &[u32],
) -> Result<Atlas, GenerateError> {
    let output = &raw.meshes()[0];
    let out_vertex_count = u32::try_from(output.vertices.len()).map_err(|_| GenerateError::InvalidOutput)?;
    let out_index_count = u32::try_from(output.indices.len()).map_err(|_| GenerateError::InvalidOutput)?;
    let width = raw.width();
    let height = raw.height();
    if out_index_count != index_count || out_vertex_count == 0 || width == 0 || height == 0 {
        return Err(GenerateError::InvalidOutput);
    }
    let mut atlas = Atlas {
        uvs: output
            .vertices
            .iter()
            .map(|vertex| if vertex.atlas_index < 0 { [0.0, 0.0] } else { vertex.uv })
            .collect(),
        vertex_sources: output.vertices.iter().map(|vertex| vertex.xref).collect(),
        indices: output.indices.clone(),
        width,
        height,
    };
    for uv in &mut atlas.uvs {
        uv[0] /= atlas.width as f32;
        uv[1] /= atlas.height as f32;
    }
    if atlas
        .uvs
        .iter()
        .flatten()
        .any(|uv| !uv.is_finite() || !(0.0..=1.0).contains(uv))
        || atlas.vertex_sources.iter().any(|&source| source >= vertex_count)
        || atlas.indices.iter().any(|&index| index >= out_vertex_count)
    {
        return Err(GenerateError::InvalidOutput);
    }
    for (triangle, original) in atlas.indices.as_chunks::<3>().0.iter().zip(indices.as_chunks::<3>().0) {
        if triangle
            .iter()
            .zip(original)
            .any(|(&index, &source)| atlas.vertex_sources[index as usize] != source)
        {
            return Err(GenerateError::InvalidOutput);
        }
        let [a, b, c] = [triangle[0], triangle[1], triangle[2]].map(|i| atlas.uvs[i as usize].map(f64::from));
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area == 0.0 {
            return Err(GenerateError::InvalidOutput);
        }
    }
    Ok(atlas)
}

fn remap_attribute<T: Clone>(
    values: &[T],
    count: usize,
    sources: &[u32],
    label: &str,
) -> Result<Vec<T>, AssetRegistryError> {
    if values.is_empty() {
        return Ok(Vec::new());
    }
    if values.len() != count {
        return Err(invalid(label));
    }
    Ok(sources.iter().map(|&index| values[index as usize].clone()).collect())
}

fn invalid(label: &str) -> AssetRegistryError {
    AssetRegistryError::Import(format!("cannot generate lightmap UVs: invalid {label}"))
}

#[cfg(test)]
#[path = "tests/lightmap_uv/mod.rs"]
mod tests;
