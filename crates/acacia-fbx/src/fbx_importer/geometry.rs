use std::collections::{BTreeMap, HashMap};

use acacia_asset::AssetRegistryError;
use acacia_core::AssetId;
use acacia_mesh::{generate_tangents, BoundingBox, Mesh, VertexFormat};
use fbxcel_dom::v7400::data::mesh::layer::{
    LayerElementColorHandle, LayerElementMaterialHandle, LayerElementNormalHandle,
    LayerElementUvHandle, MappingMode, ReferenceMode, TypedLayerElementHandle,
};
use fbxcel_dom::v7400::data::mesh::{TriangleVertexIndex, TriangleVertices};
use fbxcel_dom::v7400::object::geometry::TypedGeometryHandle;
use fbxcel_dom::v7400::object::model::TypedModelHandle;
use fbxcel_dom::v7400::object::{ObjectId, TypedObjectHandle};
use fbxcel_dom::v7400::Document;

use super::settings::FbxImportSettings;
use super::CoordinateConversion;

pub(super) struct ExtractedMesh {
    pub(super) geometry_id: ObjectId,
    pub(super) material_object_id: Option<ObjectId>,
    pub(super) mesh: Mesh,
    pub(super) vertex_control_points: Vec<u32>,
}

#[derive(Clone, Copy)]
pub(super) struct MeshAssetBinding {
    pub(super) asset_id: AssetId,
    pub(super) material_object_id: Option<ObjectId>,
}

struct ExtractedMeshGeometry {
    pub(super) material_object_id: Option<ObjectId>,
    pub(super) mesh: Mesh,
    pub(super) vertex_control_points: Vec<u32>,
}

#[derive(Default)]
struct ExpandedMeshBuffers {
    pub(super) positions: Vec<[f32; 3]>,
    pub(super) normals: Vec<[f32; 3]>,
    pub(super) uv_sets: Vec<Vec<[f32; 2]>>,
    pub(super) colors: Vec<[f32; 4]>,
    pub(super) control_points: Vec<u32>,
}

pub(super) struct DeduplicatedMeshBuffers {
    pub(super) positions: Vec<[f32; 3]>,
    pub(super) normals: Vec<[f32; 3]>,
    pub(super) uvs: Vec<[f32; 2]>,
    pub(super) uv_sets: Vec<Vec<[f32; 2]>>,
    pub(super) colors: Vec<[f32; 4]>,
    pub(super) indices: Vec<u32>,
    pub(super) control_points: Vec<u32>,
}

struct ColorLayerSamples<'a> {
    pub(super) colors: &'a [f64],
    pub(super) indices: Option<&'a [i32]>,
    mapping_mode: MappingMode,
}

impl<'a> ColorLayerSamples<'a> {
    fn from_layer(layer: LayerElementColorHandle<'a>) -> Result<Self, AssetRegistryError> {
        let colors = layer
            .children_by_name("Colors")
            .next()
            .ok_or_else(|| {
                AssetRegistryError::Import("FBX color layer error: missing Colors".into())
            })?
            .attributes()
            .get(0)
            .ok_or_else(|| {
                AssetRegistryError::Import("FBX color layer error: Colors has no data".into())
            })?
            .get_arr_f64_or_type()
            .map_err(|ty| {
                AssetRegistryError::Import(format!(
                    "FBX color layer error: expected f64 Colors, got {ty:?}"
                ))
            })?;

        if colors.len() % 4 != 0 {
            return Err(AssetRegistryError::Import(format!(
                "FBX color layer error: Colors length must be a multiple of 4, got {}",
                colors.len()
            )));
        }

        let mapping_mode = layer.mapping_mode().map_err(|err| {
            AssetRegistryError::Import(format!("FBX color layer mapping error: {err}"))
        })?;

        let indices = match layer.reference_mode().map_err(|err| {
            AssetRegistryError::Import(format!("FBX color layer reference error: {err}"))
        })? {
            ReferenceMode::Direct => None,
            ReferenceMode::IndexToDirect => Some(color_index_slice(layer)?),
        };

        Ok(Self {
            colors,
            indices,
            mapping_mode,
        })
    }

    fn color(
        &self,
        triangles: &TriangleVertices<'_>,
        triangle_vertex: TriangleVertexIndex,
    ) -> Result<[f64; 4], AssetRegistryError> {
        let direct_index = self.direct_index(triangles, triangle_vertex)?;
        let color_count = self.colors.len() / 4;
        if direct_index >= color_count {
            return Err(AssetRegistryError::Import(format!(
                "FBX color sample error: color index {direct_index} out of range {color_count}"
            )));
        }
        let offset = direct_index * 4;
        Ok([
            self.colors[offset],
            self.colors[offset + 1],
            self.colors[offset + 2],
            self.colors[offset + 3],
        ])
    }

    fn direct_index(
        &self,
        triangles: &TriangleVertices<'_>,
        triangle_vertex: TriangleVertexIndex,
    ) -> Result<usize, AssetRegistryError> {
        let source_index = match self.mapping_mode {
            MappingMode::None | MappingMode::ByEdge => {
                return Err(AssetRegistryError::Import(format!(
                    "FBX color sample error: unsupported mapping mode {:?}",
                    self.mapping_mode
                )));
            }
            MappingMode::ByControlPoint => triangles
                .control_point_index(triangle_vertex)
                .ok_or_else(|| {
                    AssetRegistryError::Import(format!(
                        "FBX color sample error: missing control point for triangle vertex {}",
                        triangle_vertex.to_usize()
                    ))
                })?
                .to_u32() as usize,
            MappingMode::ByPolygonVertex => triangle_vertex.to_usize(),
            MappingMode::ByPolygon => triangles
                .polygon_index(triangle_vertex.triangle_index())
                .ok_or_else(|| {
                    AssetRegistryError::Import(format!(
                        "FBX color sample error: missing polygon for triangle vertex {}",
                        triangle_vertex.to_usize()
                    ))
                })?
                .to_usize(),
            MappingMode::AllSame => 0,
        };

        if let Some(indices) = self.indices {
            let index = match indices.get(source_index).copied() {
                Some(index) => index,
                None if self.colors.len() == 4 => return Ok(0),
                None => {
                    return Err(AssetRegistryError::Import(format!(
                        "FBX color sample error: ColorIndex source index {source_index} out of range {}",
                        indices.len()
                    )));
                }
            };
            Ok(if index < 0 {
                !index as usize
            } else {
                index as usize
            })
        } else {
            Ok(source_index)
        }
    }
}

fn color_index_slice(layer: LayerElementColorHandle<'_>) -> Result<&[i32], AssetRegistryError> {
    let index_node = layer
        .children_by_name("ColorsIndex")
        .next()
        .or_else(|| layer.children_by_name("ColorIndex").next())
        .ok_or_else(|| {
            AssetRegistryError::Import(
                "FBX color layer error: missing ColorsIndex/ColorIndex".into(),
            )
        })?;
    index_node
        .attributes()
        .get(0)
        .ok_or_else(|| AssetRegistryError::Import("FBX color layer index has no data".into()))?
        .get_arr_i32_or_type()
        .map_err(|ty| {
            AssetRegistryError::Import(format!(
                "FBX color layer error: expected i32 color indices, got {ty:?}"
            ))
        })
}

pub(super) fn extract_meshes(
    doc: &Document,
    conversion: CoordinateConversion,
    settings: &FbxImportSettings,
) -> Result<Vec<ExtractedMesh>, AssetRegistryError> {
    let material_slots = material_slots_by_geometry(doc);
    let mut handles = doc
        .objects()
        .filter_map(|obj| match obj.get_typed() {
            TypedObjectHandle::Geometry(TypedGeometryHandle::Mesh(mesh)) => {
                Some((obj.object_id(), mesh))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    handles.sort_by_key(|(id, _)| *id);

    let mut meshes = Vec::with_capacity(handles.len());
    for (id, mesh) in handles {
        let slots = material_slots.get(&id).map(Vec::as_slice).unwrap_or(&[]);
        for geometry in extract_mesh_geometry(mesh, conversion, slots, settings)? {
            meshes.push(ExtractedMesh {
                geometry_id: id,
                material_object_id: geometry.material_object_id,
                mesh: geometry.mesh,
                vertex_control_points: geometry.vertex_control_points,
            });
        }
    }
    Ok(meshes)
}

fn extract_mesh_geometry(
    mesh: fbxcel_dom::v7400::object::geometry::MeshHandle<'_>,
    conversion: CoordinateConversion,
    material_slots: &[ObjectId],
    settings: &FbxImportSettings,
) -> Result<Vec<ExtractedMeshGeometry>, AssetRegistryError> {
    let poly_verts = mesh
        .polygon_vertices()
        .map_err(|e| AssetRegistryError::Import(format!("FBX polygon vertices error: {e}")))?;

    let triangle_vertices = poly_verts
        .triangulate_each(|_poly_verts, polygon, triangles| {
            if polygon.len() >= 3 {
                for i in 1..polygon.len() - 1 {
                    triangles.push([polygon[0], polygon[i], polygon[i + 1]]);
                }
            }
            Ok(())
        })
        .map_err(|e| AssetRegistryError::Import(format!("FBX triangulation error: {e}")))?;

    if triangle_vertices.is_empty() {
        return Err(AssetRegistryError::Import("mesh has no vertices".into()));
    }

    let normal_layer = first_normal_layer(mesh)?;
    let normal_data = normal_layer
        .as_ref()
        .map(|layer| {
            layer
                .normals()
                .map_err(|e| AssetRegistryError::Import(format!("FBX normal layer error: {e}")))
        })
        .transpose()?;
    let uv_layers = all_uv_layers(mesh)?;
    let uv_data = uv_layers
        .iter()
        .map(|layer| {
            layer
                .uv()
                .map_err(|e| AssetRegistryError::Import(format!("FBX UV layer error: {e}")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let color_layer = first_color_layer(mesh)?;
    let color_data = color_layer.map(ColorLayerSamples::from_layer).transpose()?;
    let material_layer = first_material_layer(mesh)?;
    let material_data = material_layer
        .as_ref()
        .map(|layer| {
            layer
                .materials()
                .map_err(|e| AssetRegistryError::Import(format!("FBX material layer error: {e}")))
        })
        .transpose()?;

    let triangle_indices = triangle_vertices
        .triangle_vertex_indices()
        .collect::<Vec<_>>();
    let mut groups: BTreeMap<Option<u32>, ExpandedMeshBuffers> = BTreeMap::new();

    for triangle in triangle_indices.chunks(3) {
        if triangle.len() != 3 {
            continue;
        }
        let material_index = material_data.as_ref().and_then(|materials| {
            materials
                .material_index(&triangle_vertices, triangle[0])
                .ok()
                .map(|index| index.to_u32())
        });
        let group = groups.entry(material_index).or_default();
        for &tri_vi in triangle {
            let control_point_index = triangle_vertices
                .control_point_index(tri_vi)
                .ok_or_else(|| {
                    AssetRegistryError::Import(format!(
                        "FBX triangle vertex {} references a missing control point index",
                        tri_vi.to_usize()
                    ))
                })?
                .to_u32();
            let point = triangle_vertices.control_point(tri_vi).ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "FBX triangle vertex {} references a missing control point",
                    tri_vi.to_usize()
                ))
            })?;
            group.control_points.push(control_point_index);
            group.positions.push(conversion.position([
                point.x as f32,
                point.y as f32,
                point.z as f32,
            ]));

            if let Some(normal_data) = &normal_data {
                let normal = normal_data
                    .normal(&triangle_vertices, tri_vi)
                    .map_err(|e| {
                        AssetRegistryError::Import(format!("FBX normal sample error: {e}"))
                    })?;
                group.normals.push(conversion.normal([
                    normal.x as f32,
                    normal.y as f32,
                    normal.z as f32,
                ]));
            }

            if !uv_data.is_empty() && group.uv_sets.len() != uv_data.len() {
                group.uv_sets.resize_with(uv_data.len(), Vec::new);
            }
            for (set_index, uv_data) in uv_data.iter().enumerate() {
                let uv = uv_data
                    .uv(&triangle_vertices, tri_vi)
                    .map_err(|e| AssetRegistryError::Import(format!("FBX UV sample error: {e}")))?;
                group.uv_sets[set_index]
                    .push(apply_uv_settings([uv.x as f32, uv.y as f32], settings));
            }

            if let Some(color_data) = &color_data {
                let color = color_data.color(&triangle_vertices, tri_vi)?;
                group.colors.push([
                    color[0] as f32,
                    color[1] as f32,
                    color[2] as f32,
                    color[3] as f32,
                ]);
            }
        }
    }

    let mut outputs = Vec::with_capacity(groups.len());
    for (material_index, mut group) in groups {
        let group_vertex_count = group.positions.len();
        if group.normals.len() != group_vertex_count {
            group.normals = generate_flat_normals(&group.positions);
        }
        if group.uv_sets.is_empty() {
            group.uv_sets.push(vec![[0.0, 0.0]; group_vertex_count]);
        }
        for uv_set in &mut group.uv_sets {
            if uv_set.len() != group_vertex_count {
                *uv_set = vec![[0.0, 0.0]; group_vertex_count];
            }
        }
        if group.colors.len() != group_vertex_count {
            group.colors.clear();
        }

        let deduped = deduplicate_vertices(
            group.positions,
            group.normals,
            group.uv_sets,
            group.colors,
            group.control_points,
        );
        let (min, max) = compute_bounds(&deduped.positions);
        let tangents = generate_tangents(
            &deduped.positions,
            &deduped.normals,
            &deduped.uvs,
            &deduped.indices,
        );
        let vertex_format = if !deduped.uvs.is_empty() {
            VertexFormat::PositionNormalUv
        } else if !deduped.normals.is_empty() {
            VertexFormat::PositionNormal
        } else {
            VertexFormat::Position
        };
        let material_object_id = material_index
            .and_then(|index| material_slots.get(index as usize).copied())
            .or_else(|| material_slots.first().copied());
        outputs.push(ExtractedMeshGeometry {
            material_object_id,
            mesh: Mesh {
                positions: deduped.positions,
                normals: deduped.normals,
                uvs: deduped.uvs,
                uv_sets: deduped.uv_sets,
                colors: deduped.colors,
                tangents,
                indices: deduped.indices,
                bounds: BoundingBox { min, max },
                vertex_format,
                lods: Vec::new(),
            },
            vertex_control_points: deduped.control_points,
        });
    }

    if outputs.is_empty() {
        return Err(AssetRegistryError::Import(
            "mesh has no triangulated output".into(),
        ));
    }

    Ok(outputs)
}

fn material_slots_by_geometry(doc: &Document) -> HashMap<ObjectId, Vec<ObjectId>> {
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

fn first_normal_layer(
    mesh: fbxcel_dom::v7400::object::geometry::MeshHandle<'_>,
) -> Result<Option<LayerElementNormalHandle<'_>>, AssetRegistryError> {
    for layer in mesh.layers() {
        for entry in layer.layer_element_entries() {
            let typed = entry
                .typed_layer_element()
                .map_err(|e| AssetRegistryError::Import(format!("FBX layer element error: {e}")))?;
            if let TypedLayerElementHandle::Normal(normal) = typed {
                return Ok(Some(normal));
            }
        }
    }
    Ok(None)
}

fn all_uv_layers(
    mesh: fbxcel_dom::v7400::object::geometry::MeshHandle<'_>,
) -> Result<Vec<LayerElementUvHandle<'_>>, AssetRegistryError> {
    let mut layers = Vec::new();
    for layer in mesh.layers() {
        for entry in layer.layer_element_entries() {
            let typed = entry
                .typed_layer_element()
                .map_err(|e| AssetRegistryError::Import(format!("FBX layer element error: {e}")))?;
            if let TypedLayerElementHandle::Uv(uv) = typed {
                layers.push(uv);
            }
        }
    }
    Ok(layers)
}

fn apply_uv_settings(mut uv: [f32; 2], settings: &FbxImportSettings) -> [f32; 2] {
    if settings.flip_uv_v {
        uv[1] = 1.0 - uv[1];
    }
    uv
}

fn first_color_layer(
    mesh: fbxcel_dom::v7400::object::geometry::MeshHandle<'_>,
) -> Result<Option<LayerElementColorHandle<'_>>, AssetRegistryError> {
    for layer in mesh.layers() {
        for entry in layer.layer_element_entries() {
            let typed = entry
                .typed_layer_element()
                .map_err(|e| AssetRegistryError::Import(format!("FBX layer element error: {e}")))?;
            if let TypedLayerElementHandle::Color(color) = typed {
                return Ok(Some(color));
            }
        }
    }
    Ok(None)
}

fn first_material_layer(
    mesh: fbxcel_dom::v7400::object::geometry::MeshHandle<'_>,
) -> Result<Option<LayerElementMaterialHandle<'_>>, AssetRegistryError> {
    for layer in mesh.layers() {
        for entry in layer.layer_element_entries() {
            let typed = entry
                .typed_layer_element()
                .map_err(|e| AssetRegistryError::Import(format!("FBX layer element error: {e}")))?;
            if let TypedLayerElementHandle::Material(material) = typed {
                return Ok(Some(material));
            }
        }
    }
    Ok(None)
}

fn generate_flat_normals(positions: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let mut normals = vec![[0.0, 0.0, 1.0]; positions.len()];
    for tri in (0..positions.len()).step_by(3) {
        if tri + 2 >= positions.len() {
            break;
        }
        let a = glam::Vec3::from_array(positions[tri]);
        let b = glam::Vec3::from_array(positions[tri + 1]);
        let c = glam::Vec3::from_array(positions[tri + 2]);
        let normal = (b - a).cross(c - a).normalize_or_zero();
        let normal = if normal.length_squared() > 1e-8 {
            normal.to_array()
        } else {
            [0.0, 0.0, 1.0]
        };
        normals[tri] = normal;
        normals[tri + 1] = normal;
        normals[tri + 2] = normal;
    }
    normals
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct VertexKey {
    position: [u32; 3],
    normal: [u32; 3],
    pub(super) uv_sets: Vec<[u32; 2]>,
    color: [u32; 4],
    control_point: u32,
}

pub(super) fn deduplicate_vertices(
    expanded_positions: Vec<[f32; 3]>,
    expanded_normals: Vec<[f32; 3]>,
    expanded_uv_sets: Vec<Vec<[f32; 2]>>,
    expanded_colors: Vec<[f32; 4]>,
    expanded_control_points: Vec<u32>,
) -> DeduplicatedMeshBuffers {
    let has_normals = !expanded_normals.is_empty();
    let has_uvs = expanded_uv_sets
        .first()
        .map(|uvs| !uvs.is_empty())
        .unwrap_or(false);
    let has_colors = !expanded_colors.is_empty();
    let mut remap = HashMap::new();
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut uv_sets = vec![Vec::new(); expanded_uv_sets.len()];
    let mut colors = Vec::new();
    let mut control_points = Vec::new();
    let mut indices = Vec::with_capacity(expanded_positions.len());

    for (i, position) in expanded_positions.iter().copied().enumerate() {
        let normal = if has_normals {
            expanded_normals[i]
        } else {
            [0.0; 3]
        };
        let vertex_uv_sets = expanded_uv_sets
            .iter()
            .map(|set| set.get(i).copied().unwrap_or([0.0; 2]))
            .collect::<Vec<_>>();
        let uv = vertex_uv_sets.first().copied().unwrap_or([0.0; 2]);
        let color = if has_colors {
            expanded_colors[i]
        } else {
            [0.0; 4]
        };
        let key = VertexKey {
            position: f32x3_bits(position),
            normal: f32x3_bits(normal),
            uv_sets: vertex_uv_sets.iter().copied().map(f32x2_bits).collect(),
            color: f32x4_bits(color),
            control_point: expanded_control_points[i],
        };
        let index = match remap.get(&key) {
            Some(index) => *index,
            None => {
                let index = positions.len() as u32;
                positions.push(position);
                if has_normals {
                    normals.push(normal);
                }
                if has_uvs {
                    uvs.push(uv);
                }
                for (set_index, set) in expanded_uv_sets.iter().enumerate() {
                    if !set.is_empty() {
                        uv_sets[set_index].push(set.get(i).copied().unwrap_or([0.0; 2]));
                    }
                }
                if has_colors {
                    colors.push(color);
                }
                control_points.push(expanded_control_points[i]);
                remap.insert(key, index);
                index
            }
        };
        indices.push(index);
    }

    DeduplicatedMeshBuffers {
        positions,
        normals,
        uvs,
        uv_sets,
        colors,
        indices,
        control_points,
    }
}

fn f32x3_bits(value: [f32; 3]) -> [u32; 3] {
    [value[0].to_bits(), value[1].to_bits(), value[2].to_bits()]
}

fn f32x2_bits(value: [f32; 2]) -> [u32; 2] {
    [value[0].to_bits(), value[1].to_bits()]
}

fn f32x4_bits(value: [f32; 4]) -> [u32; 4] {
    [
        value[0].to_bits(),
        value[1].to_bits(),
        value[2].to_bits(),
        value[3].to_bits(),
    ]
}

pub(super) fn compute_bounds(positions: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    if positions.is_empty() {
        return ([0.0; 3], [0.0; 3]);
    }
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for pos in positions {
        for i in 0..3 {
            min[i] = min[i].min(pos[i]);
            max[i] = max[i].max(pos[i]);
        }
    }
    (min, max)
}
