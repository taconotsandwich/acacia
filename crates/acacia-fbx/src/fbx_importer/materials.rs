use std::collections::HashMap;
use std::path::Path;

use acacia_asset::{AssetRegistryError, ImportContext};
use acacia_core::AssetId;
use fbxcel_dom::v7400::data::mesh::layer::TypedLayerElementHandle;
use fbxcel_dom::v7400::object::geometry::TypedGeometryHandle;
use fbxcel_dom::v7400::object::material::MaterialHandle;
use fbxcel_dom::v7400::object::model::TypedModelHandle;
use fbxcel_dom::v7400::object::texture::TextureHandle;
use fbxcel_dom::v7400::object::{ObjectId, TypedObjectHandle};
use fbxcel_dom::v7400::Document;

use super::clean_object_name;
use super::settings::{normalize_texture_reference, FbxImportSettings, FbxMaterialPipeline};

pub(super) struct ExtractedMaterial {
    pub(super) object_id: ObjectId,
    pub(super) extension: &'static str,
    pub(super) type_name: &'static str,
    pub(super) toml: String,
    pub(super) dependencies: Vec<AssetId>,
}

/// Binds a generated `Mesh` asset back to the FBX geometry and material it
/// came from. Independent of the `mesh` feature: node generation still needs
/// to resolve per-geometry material assignments even when mesh output itself
/// is disabled (see `first_material_by_geometry` below).
#[derive(Clone, Copy)]
pub(super) struct MeshAssetBinding {
    pub(super) asset_id: AssetId,
    pub(super) material_object_id: Option<ObjectId>,
}

pub(super) fn material_slots_by_geometry(doc: &Document) -> HashMap<ObjectId, Vec<ObjectId>> {
    let mut out = HashMap::new();
    for obj in doc.objects() {
        let TypedObjectHandle::Model(TypedModelHandle::Mesh(mesh)) = obj.get_typed() else {
            continue;
        };
        let Some(geometry_id) = mesh.geometry().ok().map(|geometry| geometry.object_id()) else {
            continue;
        };
        let materials = mesh
            .materials()
            .map(|material| material.object_id())
            .collect::<Vec<_>>();
        if !materials.is_empty() {
            out.entry(geometry_id).or_insert(materials);
        }
    }
    out
}

pub(super) fn first_material_by_geometry(doc: &Document) -> HashMap<ObjectId, ObjectId> {
    material_slots_by_geometry(doc)
        .into_iter()
        .filter_map(|(geometry, materials)| {
            materials
                .first()
                .copied()
                .map(|material| (geometry, material))
        })
        .collect()
}

pub(super) struct EmbeddedTextureOutput {
    pub(super) asset_id: AssetId,
    pub(super) fragment: String,
    pub(super) bytes: Vec<u8>,
}

pub(super) fn extract_materials(
    ctx: &ImportContext,
    doc: &Document,
    settings: &FbxImportSettings,
) -> (Vec<ExtractedMaterial>, Vec<EmbeddedTextureOutput>) {
    let mut materials = doc
        .objects()
        .filter_map(|obj| match obj.get_typed() {
            TypedObjectHandle::Material(material) => Some((obj.object_id().raw(), material)),
            _ => None,
        })
        .collect::<Vec<_>>();
    materials.sort_by_key(|(id, _)| *id);
    let mut embedded_textures = Vec::new();
    let mut embedded_by_clip = HashMap::new();
    let materials = materials
        .into_iter()
        .map(|(_, material)| {
            material_to_output(
                ctx,
                material,
                settings,
                &mut embedded_by_clip,
                &mut embedded_textures,
            )
        })
        .collect();
    (materials, embedded_textures)
}

pub(super) fn extract_referenced_texture_files(doc: &Document) -> Vec<String> {
    let mut references = Vec::new();
    for obj in doc.objects() {
        let TypedObjectHandle::Material(material) = obj.get_typed() else {
            continue;
        };
        for texture in material_texture_handles(material) {
            if let Some(reference) = texture
                .video_clip()
                .and_then(|clip| clip.relative_filename().ok())
                .map(normalize_texture_reference)
                .filter(|path| !path.trim().is_empty())
            {
                references.push(reference);
            }
        }
    }
    references.sort();
    references.dedup();
    references
}

pub(super) fn collect_fbx_diagnostics(
    doc: &Document,
    settings: &FbxImportSettings,
) -> Result<Vec<String>, AssetRegistryError> {
    let mut diagnostics = Vec::new();
    for obj in doc.objects() {
        let TypedObjectHandle::Geometry(TypedGeometryHandle::Mesh(mesh)) = obj.get_typed() else {
            continue;
        };
        let name = mesh
            .name()
            .map(clean_object_name)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| format!("Geometry{}", mesh.object_id().raw()));
        let uv_layers = count_layer_elements(mesh, LayerElementKind::Uv)?;
        if uv_layers > 1 {
            diagnostics.push(format!(
                "mesh '{name}' has {uv_layers} UV sets; Acacia preserves all sets in the mesh asset and the default material pipeline samples UV0"
            ));
        }
        if count_layer_elements(mesh, LayerElementKind::Color)? > 0 {
            diagnostics.push(format!(
                "mesh '{name}' has vertex colors; Acacia preserves them in the mesh asset and default material shaders multiply them into the surface color"
            ));
        }
        if !settings.import_morphs && mesh.blendshapes().next().is_some() {
            diagnostics.push(format!(
                "mesh '{name}' has blend shapes but import_morphs is disabled"
            ));
        }
    }

    for reference in extract_referenced_texture_files(doc) {
        if !is_supported_texture_reference(&reference) {
            diagnostics.push(format!(
                "texture reference '{reference}' uses an extension outside the built-in image importer set"
            ));
        }
    }
    diagnostics.sort();
    diagnostics.dedup();
    Ok(diagnostics)
}

#[derive(Clone, Copy)]
enum LayerElementKind {
    Uv,
    Color,
}

fn count_layer_elements(
    mesh: fbxcel_dom::v7400::object::geometry::MeshHandle<'_>,
    kind: LayerElementKind,
) -> Result<usize, AssetRegistryError> {
    let mut count = 0;
    for layer in mesh.layers() {
        for entry in layer.layer_element_entries() {
            let typed = entry
                .typed_layer_element()
                .map_err(|e| AssetRegistryError::Import(format!("FBX layer element error: {e}")))?;
            match (kind, typed) {
                (LayerElementKind::Uv, TypedLayerElementHandle::Uv(_)) => count += 1,
                (LayerElementKind::Color, TypedLayerElementHandle::Color(_)) => count += 1,
                _ => {}
            }
        }
    }
    Ok(count)
}

fn is_supported_texture_reference(reference: &str) -> bool {
    matches!(
        Path::new(reference)
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref(),
        Some(
            "png"
                | "jpg"
                | "jpeg"
                | "tga"
                | "bmp"
                | "hdr"
                | "exr"
                | "webp"
                | "gif"
                | "tif"
                | "tiff"
        )
    )
}

fn material_to_output(
    ctx: &ImportContext,
    material: MaterialHandle<'_>,
    settings: &FbxImportSettings,
    embedded_by_clip: &mut HashMap<ObjectId, AssetId>,
    embedded_textures: &mut Vec<EmbeddedTextureOutput>,
) -> ExtractedMaterial {
    let material_name = material.name().map(clean_object_name).unwrap_or_default();
    let material_settings = settings.material_settings(&material_name);
    let props = material.properties();
    let mut base_color = props
        .diffuse_color_or_default()
        .map(|color| [color.r as f32, color.g as f32, color.b as f32, 1.0])
        .unwrap_or([0.8, 0.8, 0.8, 1.0]);
    base_color[3] =
        (1.0 - props.transparency_factor_or_default().unwrap_or(0.0)).clamp(0.0, 1.0) as f32;
    if let Some(override_color) = material_settings.and_then(|value| value.base_color) {
        base_color = override_color;
    }
    let default_alpha_mode = if base_color[3] < 0.999 {
        "blend"
    } else {
        "opaque"
    };
    let alpha_mode = material_settings
        .and_then(|value| value.alpha_mode.as_deref())
        .unwrap_or(default_alpha_mode);
    let tiling = material_settings
        .and_then(|value| value.tiling)
        .unwrap_or([1.0, 1.0]);
    let offset = material_settings
        .and_then(|value| value.offset)
        .unwrap_or([0.0, 0.0]);
    let mut out = match settings.material_pipeline {
        FbxMaterialPipeline::Pbr => {
            let emissive = props
                .emissive_color_or_default()
                .map(|color| [color.r as f32, color.g as f32, color.b as f32])
                .unwrap_or([0.0, 0.0, 0.0]);
            let emissive_color = material_settings
                .and_then(|value| value.emissive_color)
                .unwrap_or(emissive);
            let emissive_strength = material_settings
                .and_then(|value| value.emissive_strength)
                .unwrap_or_else(|| {
                    props.emissive_factor_or_default().unwrap_or(1.0).max(0.0) as f32
                });
            let reflection_factor = material_settings
                .and_then(|value| value.metallic)
                .unwrap_or_else(|| {
                    props
                        .reflection_factor_or_default()
                        .unwrap_or(0.0)
                        .clamp(0.0, 1.0) as f32
                });
            let shininess = props.shininess_or_default().unwrap_or(20.0).max(0.0) as f32;
            let roughness = material_settings
                .and_then(|value| value.roughness)
                .unwrap_or_else(|| (2.0 / (shininess + 2.0)).sqrt().clamp(0.04, 1.0));
            format!(
                concat!(
                    "base_color = [{:.6}, {:.6}, {:.6}, {:.6}]\n",
                    "metallic = {:.6}\n",
                    "roughness = {:.6}\n",
                    "emissive_color = [{:.6}, {:.6}, {:.6}]\n",
                    "emissive_strength = {:.6}\n",
                    "alpha_mode = \"{}\"\n",
                    "tiling = [{:.6}, {:.6}]\n",
                    "offset = [{:.6}, {:.6}]\n"
                ),
                base_color[0],
                base_color[1],
                base_color[2],
                base_color[3],
                reflection_factor,
                roughness,
                emissive_color[0],
                emissive_color[1],
                emissive_color[2],
                emissive_strength,
                alpha_mode,
                tiling[0],
                tiling[1],
                offset[0],
                offset[1]
            )
        }
        FbxMaterialPipeline::Unlit => format!(
            concat!(
                "base_color = [{:.6}, {:.6}, {:.6}, {:.6}]\n",
                "alpha_mode = \"{}\"\n",
                "tiling = [{:.6}, {:.6}]\n",
                "offset = [{:.6}, {:.6}]\n"
            ),
            base_color[0],
            base_color[1],
            base_color[2],
            base_color[3],
            alpha_mode,
            tiling[0],
            tiling[1],
            offset[0],
            offset[1]
        ),
        FbxMaterialPipeline::Stylized => {
            let shade_color = material_settings
                .and_then(|value| value.shade_color)
                .unwrap_or([0.72, 0.68, 0.82, 1.0]);
            let rim_color = material_settings
                .and_then(|value| value.rim_color)
                .unwrap_or([0.85, 0.78, 1.0, 1.0]);
            let outline_color = material_settings
                .and_then(|value| value.outline_color)
                .unwrap_or([0.025, 0.023, 0.032, 1.0]);
            let shadow_strength = material_settings
                .and_then(|value| value.shadow_strength)
                .unwrap_or(0.45);
            let shadow_threshold = material_settings
                .and_then(|value| value.shadow_threshold)
                .unwrap_or(0.55);
            let shadow_softness = material_settings
                .and_then(|value| value.shadow_softness)
                .unwrap_or(0.08);
            let matcap_strength = material_settings
                .and_then(|value| value.matcap_strength)
                .unwrap_or(0.0);
            let rim_strength = material_settings
                .and_then(|value| value.rim_strength)
                .unwrap_or(0.08);
            let rim_width = material_settings
                .and_then(|value| value.rim_width)
                .unwrap_or(1.8);
            let outline_width = material_settings
                .and_then(|value| value.outline_width)
                .unwrap_or(0.0);
            let double_sided = material_settings
                .and_then(|value| value.double_sided)
                .unwrap_or(true);
            format!(
                concat!(
                    "base_color = [{:.6}, {:.6}, {:.6}, {:.6}]\n",
                    "shade_color = [{:.6}, {:.6}, {:.6}, {:.6}]\n",
                    "rim_color = [{:.6}, {:.6}, {:.6}, {:.6}]\n",
                    "outline_color = [{:.6}, {:.6}, {:.6}, {:.6}]\n",
                    "alpha_mode = \"{}\"\n",
                    "tiling = [{:.6}, {:.6}]\n",
                    "offset = [{:.6}, {:.6}]\n",
                    "shadow_strength = {:.6}\n",
                    "shadow_threshold = {:.6}\n",
                    "shadow_softness = {:.6}\n",
                    "matcap_strength = {:.6}\n",
                    "rim_strength = {:.6}\n",
                    "rim_width = {:.6}\n",
                    "outline_width = {:.6}\n",
                    "double_sided = {}\n"
                ),
                base_color[0],
                base_color[1],
                base_color[2],
                base_color[3],
                shade_color[0],
                shade_color[1],
                shade_color[2],
                shade_color[3],
                rim_color[0],
                rim_color[1],
                rim_color[2],
                rim_color[3],
                outline_color[0],
                outline_color[1],
                outline_color[2],
                outline_color[3],
                alpha_mode,
                tiling[0],
                tiling[1],
                offset[0],
                offset[1],
                shadow_strength,
                shadow_threshold,
                shadow_softness,
                matcap_strength,
                rim_strength,
                rim_width,
                outline_width,
                double_sided
            )
        }
    };
    let mut dependencies = Vec::new();
    let mut bound = BoundMaterialTextureFields::default();
    if let Some(sidecar) = material_settings {
        push_configured_material_texture(
            &mut out,
            &mut dependencies,
            &mut bound.albedo,
            "albedo_texture",
            sidecar.albedo_texture,
        );
        if settings.material_pipeline == FbxMaterialPipeline::Pbr {
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.normal,
                "normal_texture",
                sidecar.normal_texture,
            );
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.metallic_roughness,
                "metallic_roughness_texture",
                sidecar.metallic_roughness_texture,
            );
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.occlusion,
                "occlusion_texture",
                sidecar.occlusion_texture,
            );
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.emissive,
                "emissive_texture",
                sidecar.emissive_texture,
            );
        }
        if settings.material_pipeline == FbxMaterialPipeline::Stylized {
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.normal,
                "normal_texture",
                sidecar.normal_texture,
            );
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.shade,
                "shade_texture",
                sidecar.shade_texture,
            );
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.shade_mask,
                "shade_mask_texture",
                sidecar.shade_mask_texture,
            );
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.matcap,
                "matcap_texture",
                sidecar.matcap_texture,
            );
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.matcap_mask,
                "matcap_mask_texture",
                sidecar.matcap_mask_texture,
            );
        }
        if settings.material_pipeline == FbxMaterialPipeline::Pbr {
            push_configured_material_texture(
                &mut out,
                &mut dependencies,
                &mut bound.alpha,
                "alpha_texture",
                sidecar.alpha_texture,
            );
        }
    }
    if !bound.albedo {
        push_material_texture_binding(
            ctx,
            settings,
            &mut out,
            &mut dependencies,
            embedded_by_clip,
            embedded_textures,
            material.diffuse_texture(),
            "albedo_texture",
            "albedo_source",
        );
    }
    if settings.material_pipeline == FbxMaterialPipeline::Pbr && !bound.alpha {
        push_material_texture_binding(
            ctx,
            settings,
            &mut out,
            &mut dependencies,
            embedded_by_clip,
            embedded_textures,
            material.transparent_texture(),
            "alpha_texture",
            "alpha_source",
        );
    }
    if settings.material_pipeline == FbxMaterialPipeline::Pbr && !bound.normal {
        push_material_texture_binding(
            ctx,
            settings,
            &mut out,
            &mut dependencies,
            embedded_by_clip,
            embedded_textures,
            material.normal_map_texture(),
            "normal_texture",
            "normal_source",
        );
    }
    if settings.material_pipeline == FbxMaterialPipeline::Stylized && !bound.normal {
        push_material_texture_binding(
            ctx,
            settings,
            &mut out,
            &mut dependencies,
            embedded_by_clip,
            embedded_textures,
            material.normal_map_texture(),
            "normal_texture",
            "normal_source",
        );
    }
    if settings.material_pipeline == FbxMaterialPipeline::Pbr && !bound.emissive {
        push_material_texture_binding(
            ctx,
            settings,
            &mut out,
            &mut dependencies,
            embedded_by_clip,
            embedded_textures,
            material.emissive_texture(),
            "emissive_texture",
            "emissive_source",
        );
    }
    dependencies.sort_by_key(|asset_id| asset_id.to_string());
    dependencies.dedup();
    // Material files use the unified `.acaciadata` envelope; the variant
    // is encoded in a `type = "..."` header so JSImportGenerator-style
    // type dispatch can pick the right loader (see
    // acacia_loader::server::catalog_type_aliases).
    let (header_type, type_name) = match settings.material_pipeline {
        FbxMaterialPipeline::Pbr => ("acacia.material.pbr", "PbrMaterial"),
        FbxMaterialPipeline::Unlit => ("acacia.material.unlit", "Material"),
        FbxMaterialPipeline::Stylized => ("acacia.material.stylized", "StylizedMaterial"),
    };
    let mut envelope = String::with_capacity(out.len() + 32);
    envelope.push_str("type = \"");
    envelope.push_str(header_type);
    envelope.push_str("\"\n\n");
    envelope.push_str(&out);
    ExtractedMaterial {
        object_id: material.object_id(),
        extension: "acaciadata",
        type_name,
        toml: envelope,
        dependencies,
    }
}

#[derive(Default)]
struct BoundMaterialTextureFields {
    albedo: bool,
    normal: bool,
    shade: bool,
    shade_mask: bool,
    matcap: bool,
    matcap_mask: bool,
    metallic_roughness: bool,
    occlusion: bool,
    emissive: bool,
    alpha: bool,
}

fn push_configured_material_texture(
    out: &mut String,
    dependencies: &mut Vec<AssetId>,
    bound: &mut bool,
    field: &str,
    asset_id: Option<AssetId>,
) {
    let Some(asset_id) = asset_id else {
        return;
    };
    dependencies.push(asset_id);
    out.push_str(&format!("{field} = \"{asset_id}\"\n"));
    *bound = true;
}

fn material_texture_handles(material: MaterialHandle<'_>) -> Vec<TextureHandle<'_>> {
    [
        material.diffuse_texture(),
        material.transparent_texture(),
        material.normal_map_texture(),
        material.specular_texture(),
        material.emissive_texture(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[allow(clippy::too_many_arguments)]
fn push_material_texture_binding(
    ctx: &ImportContext,
    settings: &FbxImportSettings,
    out: &mut String,
    dependencies: &mut Vec<AssetId>,
    embedded_by_clip: &mut HashMap<ObjectId, AssetId>,
    embedded_textures: &mut Vec<EmbeddedTextureOutput>,
    texture: Option<TextureHandle<'_>>,
    field: &str,
    source_field: &str,
) {
    let Some(texture) = texture else {
        return;
    };
    let Some(clip) = texture.video_clip() else {
        return;
    };

    let reference = clip
        .relative_filename()
        .ok()
        .map(normalize_texture_reference)
        .unwrap_or_default();
    if let Some(asset_id) = settings.texture_asset_id(&reference) {
        dependencies.push(asset_id);
        out.push_str(&format!("{field} = \"{asset_id}\"\n"));
    } else if let Some(bytes) = clip.content() {
        let asset_id = *embedded_by_clip.entry(clip.object_id()).or_insert_with(|| {
            let index = embedded_textures.len();
            let extension = embedded_texture_extension(&reference, bytes);
            let fragment = format!("texture/{index}.{extension}");
            let asset_id = ctx.subasset_id(&fragment);
            embedded_textures.push(EmbeddedTextureOutput {
                asset_id,
                fragment,
                bytes: bytes.to_vec(),
            });
            asset_id
        });
        dependencies.push(asset_id);
        out.push_str(&format!("{field} = \"{asset_id}\"\n"));
    } else if !reference.is_empty() {
        out.push_str(&format!("{source_field} = \"{reference}\"\n"));
    }
}

fn embedded_texture_extension(reference: &str, bytes: &[u8]) -> &'static str {
    match Path::new(reference)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => return "png",
        Some("jpg" | "jpeg") => return "jpg",
        Some("tga") => return "tga",
        Some("bmp") => return "bmp",
        Some("gif") => return "gif",
        Some("webp") => return "webp",
        Some("tif" | "tiff") => return "tiff",
        _ => {}
    }

    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "jpg"
    } else if bytes.starts_with(b"BM") {
        "bmp"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "webp"
    } else {
        "png"
    }
}
