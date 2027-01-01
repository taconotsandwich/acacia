use acacia_app::{SortLayer, SortOrder};
#[cfg(feature = "dimension-3d")]
use acacia_core::engine::ToGlam;
use acacia_core::{AssetId, Entity};
use acacia_ecs::{Active, Resource, World};
use acacia_loader::AssetServer;
use acacia_text::{Font, FontSystem, GlyphAtlas, GlyphKey};
#[cfg(feature = "immediate")]
use acacia_text::{PreparedText, ShapedText, TextShaper};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3, Vec4};

use crate::{CurrentRenderView, RenderViewSpace, ScreenSize};

use super::TextRenderer;
use super::shapes::{ShapeSource, WorldTextShapes};

#[cfg(feature = "immediate")]
const MAX_GIZMO_LABEL_FONT_PX: f32 = 512.0;

/// GPU instance for one glyph quad in a world-space [`TextRenderer`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct WorldTextGpuInstance {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    pub color: [f32; 4],
    pub sdf_params: [f32; 4],
}

/// One prepared [`TextRenderer`] entry in [`WorldTextDrawList`].
#[derive(Clone, Debug, PartialEq)]
pub struct WorldTextDrawEntry {
    pub entity: Entity,
    pub sort_layer: SortLayer,
    pub sort_order: SortOrder,
    pub pixels_per_unit: f32,
    pub layout_size: [f32; 2],
    pub world_size: [f32; 2],
    pub instance_start: u32,
    pub instance_count: u32,
    pub view_slot: usize,
    pub raster_mode: acacia_text::GlyphRasterMode,
}

/// One prepared [`acacia_gizmos::GizmoTextLabel`] in [`WorldTextDrawList`].
#[cfg(feature = "immediate")]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GizmoLabelDrawEntry {
    pub position: Vec3,
    pub layout_size: [f32; 2],
    pub depth_mode: acacia_gizmos::GizmoDepthMode,
    pub layer_mask: u32,
    pub is_2d: bool,
    pub instance_start: u32,
    pub instance_count: u32,
    pub view_slot: usize,
    pub raster_mode: acacia_text::GlyphRasterMode,
}

/// Prepared world-space text draws for the current frame, sorted by `(sort_layer, sort_order)`.
#[derive(Clone, Debug, Default)]
pub struct WorldTextDrawList {
    pub entries: Vec<WorldTextDrawEntry>,
    pub instances: Vec<WorldTextGpuInstance>,
    pub(crate) glyph_keys: Vec<GlyphKey>,
    pub(crate) atlas_revision: u64,
    #[cfg(feature = "immediate")]
    pub(crate) gizmo_labels: Vec<GizmoLabelDrawEntry>,
}

impl WorldTextDrawList {
    pub(crate) fn has_draws(&self) -> bool {
        #[cfg(feature = "immediate")]
        if !self.gizmo_labels.is_empty() {
            return true;
        }
        !self.entries.is_empty()
    }

    pub(crate) fn view_slot_count(&self) -> usize {
        #[cfg(feature = "immediate")]
        {
            self.entries.len() + self.gizmo_labels.len()
        }
        #[cfg(not(feature = "immediate"))]
        {
            self.entries.len()
        }
    }

    /// Recomputes instance UVs from `atlas` if the shared glyph atlas grew or
    /// repacked after [`world_text_prepare_system`] ran.
    pub(crate) fn refresh_uvs(&mut self, atlas: &GlyphAtlas) {
        let revision = atlas.data_revision();
        if self.atlas_revision == revision {
            return;
        }
        let atlas_width = atlas.width().max(1) as f32;
        let atlas_height = atlas.height().max(1) as f32;
        for (instance, key) in self.instances.iter_mut().zip(&self.glyph_keys) {
            if let Some(region) = atlas.lookup(key).filter(|region| region.width > 0 && region.height > 0) {
                instance.uv_min = [region.x as f32 / atlas_width, region.y as f32 / atlas_height];
                instance.uv_max = [
                    (region.x as f32 + region.width as f32) / atlas_width,
                    (region.y as f32 + region.height as f32) / atlas_height,
                ];
            }
        }
        self.atlas_revision = revision;
    }
}

impl Resource for WorldTextDrawList {}

struct PreparedWorldText {
    entity: Entity,
    sort_layer: SortLayer,
    sort_order: SortOrder,
    pixels_per_unit: f32,
    layout_size: [f32; 2],
    world_size: [f32; 2],
    raster_mode: acacia_text::GlyphRasterMode,
    scale: f32,
    color: [f32; 4],
}

#[cfg(feature = "immediate")]
struct PreparedGizmoLabel {
    position: Vec3,
    layout_size: [f32; 2],
    depth_mode: acacia_gizmos::GizmoDepthMode,
    layer_mask: u32,
    is_2d: bool,
    shaped: ShapedText,
    color: [f32; 4],
}

#[cfg(feature = "immediate")]
pub(crate) fn gizmo_label_matrix(
    position: Vec3,
    layout_size: [f32; 2],
    view_projection: Mat4,
    viewport: crate::CameraViewportPixels,
) -> Option<Mat4> {
    if viewport.width == 0 || viewport.height == 0 || !position.is_finite() {
        return None;
    }
    let clip = view_projection * position.extend(1.0);
    if !clip.is_finite() || clip.w <= 1e-5 || clip.z < 0.0 || clip.z > clip.w {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    if !ndc.x.is_finite() || !ndc.y.is_finite() {
        return None;
    }
    let width = viewport.width as f32;
    let height = viewport.height as f32;
    let anchor_x = (ndc.x + 1.0) * 0.5 * width;
    let anchor_y = (1.0 - ndc.y) * 0.5 * height;
    let origin_x = (anchor_x - layout_size[0] * 0.5).round();
    let origin_y = (anchor_y - layout_size[1] * 0.5).round();
    let sx = 2.0 / width;
    let sy = -2.0 / height;
    let tx = origin_x * sx - 1.0;
    let ty = 1.0 + origin_y * sy;
    Some(Mat4::from_cols_array(&[
        sx, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tx, ty, 0.0, 1.0,
    ]))
}

#[cfg(feature = "dimension-3d")]
fn placement_3d(world: &World, entity: Entity) -> Option<(Vec3, Quat, Vec3)> {
    let transform = world.get_component::<acacia_ecs::WorldTransform3D>(entity)?;
    Some((
        transform.scale().to_glam(),
        transform.rotation().to_glam(),
        transform.position().to_glam(),
    ))
}

#[cfg(not(feature = "dimension-3d"))]
fn placement_3d(_world: &World, _entity: Entity) -> Option<(Vec3, Quat, Vec3)> {
    None
}

#[cfg(feature = "dimension-2d")]
fn placement_2d(world: &World, entity: Entity) -> Option<(Vec3, Quat, Vec3)> {
    let transform = world.get_component::<acacia_ecs::WorldTransform2D>(entity)?;
    Some((
        Vec3::new(transform.scale().x, transform.scale().y, 1.0),
        Quat::from_rotation_z(transform.rotation()),
        Vec3::new(transform.position().x, transform.position().y, 0.0),
    ))
}

#[cfg(not(feature = "dimension-2d"))]
fn placement_2d(_world: &World, _entity: Entity) -> Option<(Vec3, Quat, Vec3)> {
    None
}

fn world_plane_transform(world: &World, entity: Entity, space: RenderViewSpace) -> Option<Mat4> {
    let placed_3d = (space == RenderViewSpace::World3D)
        .then(|| placement_3d(world, entity))
        .flatten();
    let (scale, rotation, position) = placed_3d.or_else(|| placement_2d(world, entity))?;
    Some(Mat4::from_scale_rotation_translation(scale, rotation, position))
}

fn local_from_text_pixels_with_translation(ppu: f32, translation: [f32; 2]) -> Mat4 {
    Mat4::from_cols_array(&[
        1.0 / ppu,
        0.0,
        0.0,
        0.0,
        0.0,
        -1.0 / ppu,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        translation[0],
        translation[1],
        0.0,
        1.0,
    ])
}

fn local_from_text_pixels(pixels_per_unit: f32, world_size: [f32; 2]) -> Mat4 {
    let ppu = pixels_per_unit.max(0.0001);
    let world_width = world_size[0].max(0.0001);
    let world_height = world_size[1].max(0.0001);
    local_from_text_pixels_with_translation(ppu, [-world_width * 0.5, world_height * 0.5])
}

/// View-projection matrix mapping `entry`'s logical glyph pixel coordinates to clip space.
pub fn world_text_matrix(entry: &WorldTextDrawEntry, world: &World, view: &CurrentRenderView) -> Option<Mat4> {
    let model = world_plane_transform(world, entry.entity, view.space)?;
    let local = if entry.raster_mode == acacia_text::GlyphRasterMode::Pixel {
        let ppu = entry.pixels_per_unit.max(0.0001);
        let origin_px = acacia_text::centered_origin_pixels(entry.layout_size, entry.raster_mode);
        local_from_text_pixels_with_translation(ppu, [origin_px[0] / ppu, origin_px[1] / ppu])
    } else {
        local_from_text_pixels(entry.pixels_per_unit, entry.world_size)
    };
    Some(view.view_projection * model * local)
}

/// Whether all four corners of `entry` project cleanly in front of a 3D camera.
pub fn projected_text_is_stable(entry: &WorldTextDrawEntry, matrix: Mat4, view: &CurrentRenderView) -> bool {
    if view.space != RenderViewSpace::World3D {
        return true;
    }
    let width = entry.layout_size[0].max(1.0);
    let height = entry.layout_size[1].max(1.0);
    let corners = [
        Vec4::new(0.0, 0.0, 0.0, 1.0),
        Vec4::new(width, 0.0, 0.0, 1.0),
        Vec4::new(width, height, 0.0, 1.0),
        Vec4::new(0.0, height, 0.0, 1.0),
    ];
    corners.iter().all(|corner| {
        let clip = matrix * *corner;
        clip.is_finite() && clip.w > 0.0001
    })
}

fn world_text_raster_scale(world: &World, entity: Entity, ppu: f32, world_size: [f32; 2]) -> Option<f32> {
    let view = world.get_resource::<CurrentRenderView>()?;
    let model = world_plane_transform(world, entity, view.space)?;
    let matrix = view.view_projection * model * local_from_text_pixels(ppu, world_size);
    let (width, height) = match view.target_texture {
        Some(bits) => {
            let targets = world.get_resource::<acacia_gpu::RuntimeRenderTextureRegistry>()?;
            let handle: acacia_rhi::Handle<acacia_gpu::RuntimeRenderTextureEntry> =
                acacia_rhi::Handle::from_bits(bits)?;
            let target = targets.get(handle)?;
            (target.width, target.height)
        }
        None => {
            let screen = world.get_resource::<ScreenSize>()?;
            (screen.width, screen.height)
        }
    };
    if width == 0 || height == 0 {
        return None;
    }
    let viewport = Mat4::from_cols_array(&[
        width as f32 * 0.5,
        0.0,
        0.0,
        0.0,
        0.0,
        -(height as f32) * 0.5,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        width as f32 * 0.5,
        height as f32 * 0.5,
        0.0,
        1.0,
    ]);
    let pixel_matrix = viewport * matrix;
    let origin = pixel_matrix.project_point3(Vec3::ZERO);
    let scale = (pixel_matrix.project_point3(Vec3::X) - origin)
        .truncate()
        .length()
        .max((pixel_matrix.project_point3(Vec3::Y) - origin).truncate().length());
    (scale.is_finite() && scale > 0.0).then_some(scale.max(0.0001))
}

/// Shapes active [`TextRenderer`] components and gizmo text labels, populates
/// [`GlyphAtlas`], and writes [`WorldTextDrawList`]. A `TextRenderer` whose text, font,
/// font size and wrap width are those of the frame before is not shaped again.
pub fn world_text_prepare_system(world: &mut World) {
    if world.get_resource::<WorldTextShapes>().is_none() {
        world.insert_resource(WorldTextShapes::default());
    }
    let mut list = WorldTextDrawList::default();
    let mut prepared = Vec::new();
    #[cfg(feature = "immediate")]
    let mut prepared_labels = Vec::new();
    {
        let resources = world.resources();
        let (Some(mut fonts), Some(mut atlas)) = (
            resources.borrow_mut::<FontSystem>(),
            resources.borrow_mut::<GlyphAtlas>(),
        ) else {
            return;
        };
        let Some(mut shapes) = resources.borrow_mut::<WorldTextShapes>() else {
            return;
        };
        let server = resources.borrow::<AssetServer>();
        shapes.begin_frame();
        world.query_each::<(Entity, &TextRenderer), Active, ()>(|(entity, renderer)| {
            if !renderer.visible || renderer.text.is_empty() || renderer.validate_internal().is_err() {
                return;
            }
            let font = if renderer.font == AssetId::NIL {
                None
            } else {
                let Some(asset) = server
                    .as_ref()
                    .and_then(|server| server.load::<Font>(renderer.font).get())
                else {
                    return;
                };
                Some(asset)
            };
            let width = if renderer.max_width == 0.0 {
                f32::INFINITY
            } else {
                renderer.max_width * renderer.pixels_per_unit
            };
            let source = ShapeSource {
                text: &renderer.text,
                font: font.as_ref(),
                font_size: renderer.font_size,
                width,
            };
            let shaped = shapes.shape(entity, &source, &mut fonts);
            shaped.raster_mode = renderer.raster_mode;
            let layout_size = [shaped.width.max(1.0), shaped.height.max(1.0)];
            let world_size = [
                layout_size[0] / renderer.pixels_per_unit,
                layout_size[1] / renderer.pixels_per_unit,
            ];
            let scale = match shaped.raster_mode {
                acacia_text::GlyphRasterMode::Smooth => {
                    let max_scale = (512.0 / renderer.font_size.max(1.0)).max(1.0);
                    world_text_raster_scale(world, entity, renderer.pixels_per_unit, world_size)
                        .unwrap_or(1.0)
                        .clamp(0.01, max_scale)
                }
                acacia_text::GlyphRasterMode::Sdf | acacia_text::GlyphRasterMode::Pixel => 1.0,
            };
            acacia_text::populate_glyph_atlas(shaped, &mut fonts, &mut atlas, scale);
            prepared.push(PreparedWorldText {
                entity,
                sort_layer: renderer.sort_layer,
                sort_order: renderer.sort_order,
                pixels_per_unit: renderer.pixels_per_unit,
                layout_size,
                world_size,
                raster_mode: renderer.raster_mode,
                scale,
                color: [
                    renderer.color.r(),
                    renderer.color.g(),
                    renderer.color.b(),
                    renderer.color.a(),
                ],
            });
        });
        shapes.end_frame();
        #[cfg(feature = "immediate")]
        if let Some(frame) = resources.borrow::<acacia_gizmos::GizmoRenderFrame>() {
            for label in frame.batch_2d.labels.iter().chain(&frame.batch_3d.labels) {
                if label.text.is_empty()
                    || !label.position.is_finite()
                    || !label.font_size_px.is_finite()
                    || label.font_size_px <= 0.0
                    || !label.color.r().is_finite()
                    || !label.color.g().is_finite()
                    || !label.color.b().is_finite()
                    || !label.color.a().is_finite()
                    || label.color.a() <= 0.0
                {
                    continue;
                }
                let font_size_px = label.font_size_px.clamp(6.0, MAX_GIZMO_LABEL_FONT_PX);
                let mut shaper = TextShaper::new(&mut fonts, font_size_px, font_size_px * 1.2);
                let mut shaped = shaper.shape(
                    &mut fonts,
                    &PreparedText::verbatim(&label.text),
                    Default::default(),
                    f32::INFINITY,
                );
                shaped.raster_mode = acacia_text::GlyphRasterMode::Smooth;
                let layout_size = [shaped.width.max(1.0), shaped.height.max(1.0)];
                acacia_text::populate_glyph_atlas(&shaped, &mut fonts, &mut atlas, 1.0);
                prepared_labels.push(PreparedGizmoLabel {
                    position: label.position,
                    layout_size,
                    depth_mode: label.depth_mode,
                    layer_mask: label.layer_mask,
                    is_2d: label.is_2d,
                    shaped,
                    color: [label.color.r(), label.color.g(), label.color.b(), label.color.a()],
                });
            }
        }
        list.atlas_revision = atlas.data_revision();
        prepared.sort_by_key(|entry| (entry.sort_layer, entry.sort_order));
        for text in prepared {
            let Some(shaped) = shapes.shaped_mut(text.entity) else {
                continue;
            };
            acacia_text::refresh_glyph_uvs(shaped, &atlas, text.scale);
            let raster_mode = text.raster_mode;
            let instance_start = list.instances.len() as u32;
            for line in &shaped.lines {
                for glyph in &line.glyphs {
                    if glyph.width <= 0.0 || glyph.height <= 0.0 {
                        continue;
                    }
                    let (glyph_key, _) = glyph.raster_keys_with_mode(text.scale, raster_mode);
                    list.glyph_keys.push(glyph_key);
                    list.instances.push(WorldTextGpuInstance {
                        position: line.glyph_quad_position(glyph, raster_mode),
                        size: [glyph.width, glyph.height],
                        uv_min: glyph.uv_min,
                        uv_max: glyph.uv_max,
                        color: text.color,
                        sdf_params: [glyph.sdf_px_range, 0.0, 0.0, 0.0],
                    });
                }
            }
            let instance_count = list.instances.len() as u32 - instance_start;
            if instance_count == 0 {
                continue;
            }
            let view_slot = list.entries.len();
            list.entries.push(WorldTextDrawEntry {
                entity: text.entity,
                sort_layer: text.sort_layer,
                sort_order: text.sort_order,
                pixels_per_unit: text.pixels_per_unit,
                layout_size: text.layout_size,
                world_size: text.world_size,
                instance_start,
                instance_count,
                view_slot,
                raster_mode,
            });
        }
        #[cfg(feature = "immediate")]
        for label in &mut prepared_labels {
            acacia_text::refresh_glyph_uvs(&mut label.shaped, &atlas, 1.0);
        }
    }

    #[cfg(feature = "immediate")]
    for label in prepared_labels {
        let raster_mode = label.shaped.raster_mode;
        let instance_start = list.instances.len() as u32;
        for line in &label.shaped.lines {
            for glyph in &line.glyphs {
                if glyph.width <= 0.0 || glyph.height <= 0.0 {
                    continue;
                }
                let (glyph_key, _) = glyph.raster_keys_with_mode(1.0, raster_mode);
                list.glyph_keys.push(glyph_key);
                list.instances.push(WorldTextGpuInstance {
                    position: line.glyph_quad_position(glyph, raster_mode),
                    size: [glyph.width, glyph.height],
                    uv_min: glyph.uv_min,
                    uv_max: glyph.uv_max,
                    color: label.color,
                    sdf_params: [glyph.sdf_px_range, 0.0, 0.0, 0.0],
                });
            }
        }
        let instance_count = list.instances.len() as u32 - instance_start;
        if instance_count == 0 {
            continue;
        }
        let view_slot = list.view_slot_count();
        list.gizmo_labels.push(GizmoLabelDrawEntry {
            position: label.position,
            layout_size: label.layout_size,
            depth_mode: label.depth_mode,
            layer_mask: label.layer_mask,
            is_2d: label.is_2d,
            instance_start,
            instance_count,
            view_slot,
            raster_mode,
        });
    }

    world.insert_resource(list);
}
