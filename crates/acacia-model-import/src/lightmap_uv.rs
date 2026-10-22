use std::borrow::Cow;

use acacia_asset::AssetRegistryError;

use crate::{ModelDocument, ModelImportSettings};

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
        let atlas = acacia_xatlas::generate(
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
            morph.position_deltas =
                remap_attribute(&morph.position_deltas, count, remap, "morph positions")?;
            morph.normal_deltas =
                remap_attribute(&morph.normal_deltas, count, remap, "morph normals")?;
            *index = prepared.morphs.len();
            prepared.morphs.push(morph);
        }
    }
    Ok(Cow::Owned(prepared))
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
    Ok(sources
        .iter()
        .map(|&index| values[index as usize].clone())
        .collect())
}

fn invalid(label: &str) -> AssetRegistryError {
    AssetRegistryError::Import(format!("cannot generate lightmap UVs: invalid {label}"))
}

#[cfg(test)]
#[path = "tests/lightmap_uv/mod.rs"]
mod tests;
