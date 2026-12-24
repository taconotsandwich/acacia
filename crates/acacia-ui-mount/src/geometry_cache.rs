use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ui_api::UIImageSampler;
use acacia_ui_paint::{
    NineSliceSource, UIColorMatrix, UIEffect, UIGradientQuad, UIImageInstance, UIRectBorder, UIRectInstance,
    UIShadowInstance, UITextInstance,
};
use acacia_ui_style::BackgroundBox;

/// One painted background layer together with the CSS box (`background-clip`)
/// it clips to on replay.
#[derive(Debug, Clone)]
pub struct BackgroundLayerGeometry {
    pub clip: BackgroundBox,
    pub kind: BackgroundLayerKind,
}

/// Payload for a single CSS background image or gradient layer, stored in
/// back-to-front paint order.
#[derive(Debug, Clone)]
pub enum BackgroundLayerKind {
    Gradient(UIGradientQuad),
    Image(UIImageInstance),
}

/// A nine-slice (`border-image`) draw: nine destination quads in row-major order
/// sharing one source image `key`, plus the source-space slice descriptor. The
/// destination rects are final; the source UV sub-rects are finalized at GPU
/// upload from `source` and the resolved atlas rect.
#[derive(Debug, Clone)]
pub struct NineSliceGeometry {
    pub key: String,
    pub source: NineSliceSource,
    /// How the source's texels are filtered, cached alongside the quads so a
    /// replayed border image is sampled the way its element asked for.
    pub sampler: UIImageSampler,
    pub quads: [UITextInstance; 9],
}

/// The glyphs a blurred `text-shadow` is cast by, and how it is drawn.
///
/// The glyphs replay inside a layer of their own composited through `effect`,
/// so the shadow is of those glyphs alone and not of the rest of the node's
/// text, such as what a script drew into a `<canvas>`.
#[derive(Debug, Clone)]
pub struct TextEffect {
    /// Where the casting glyphs sit in [`NodeGeometry::text`].
    pub glyphs: std::ops::Range<usize>,
    /// How far past the glyphs the effect reads.
    pub reach: f32,
    pub effects: Vec<UIEffect>,
    /// True when the layer draws opaque shadow casters rather than foreground
    /// glyphs, keeping caster alpha at 1.0 before the blur and carrying shadow
    /// opacity in `effects`.
    pub shadow_only: bool,
}

impl TextEffect {
    pub fn effects_for_opacity(&self, opacity: f32, apply: bool) -> Vec<UIEffect> {
        if !apply {
            return self.effects.clone();
        }
        self.with_opacity(opacity).effects
    }

    pub fn with_opacity(&self, opacity: f32) -> Self {
        let mut effects = self.effects.clone();
        if self.shadow_only {
            let mut scaled = false;
            for effect in &mut effects {
                if let UIEffect::ColorMatrix(matrix) = effect {
                    matrix.alpha = (matrix.alpha * opacity).clamp(0.0, 1.0);
                    scaled = true;
                }
            }
            if !scaled {
                effects.push(UIEffect::ColorMatrix(UIColorMatrix::opacity(opacity)));
            }
        } else {
            for effect in &mut effects {
                if let UIEffect::DropShadow { color, .. } = effect {
                    color[3] *= opacity;
                }
            }
        }
        Self {
            glyphs: self.glyphs.clone(),
            reach: self.reach,
            effects,
            shadow_only: self.shadow_only,
        }
    }
}

/// Cached full-box geometry of one part a control draws (a slider's groove,
/// fill or thumb, a progress bar's fill, `::checkmark`), emitted and replayed
/// in part order after the owner's own box.
#[derive(Debug, Clone)]
pub struct ControlPartGeometry {
    pub style: Box<acacia_ui_style::ComputedStyle>,
    pub layout: acacia_core::Rect,
    pub geometry: Box<NodeGeometry>,
}

/// Cached rendered geometry for a single DOM node.
///
/// Stores the instances emitted by `paint_node` so that unchanged nodes can
/// replay their geometry without recomputing it from style + layout.
#[derive(Debug, Clone, Default)]
pub struct NodeGeometry {
    pub cb_width: f32,
    pub replaced_vector: bool,
    pub shadows: Vec<UIShadowInstance>,
    pub rects: Vec<UIRectInstance>,
    pub rect_borders: HashMap<usize, UIRectBorder>,
    pub path_vertices: Vec<acacia_ui_paint::UIPathVertex>,
    /// Authored gradient backgrounds, drawn after the background colour and
    /// before any image, which is the order CSS paints an element's background
    /// layers in.
    pub gradients: Vec<UIGradientQuad>,
    pub images: Vec<UIImageInstance>,
    /// Multi-layer CSS backgrounds in back-to-front paint order, each carrying
    /// its own resolved `background-clip` box.
    pub background_layers: Vec<BackgroundLayerGeometry>,
    pub nine_slices: Vec<NineSliceGeometry>,
    /// Native control chrome painted after image-backed box art but before
    /// text, so toggles/sliders/carets stay visible over backgrounds.
    pub control_rects: Vec<UIRectInstance>,
    /// Full-box parts of a control (a slider's groove, fill and thumb, a
    /// progress bar's fill, `::checkmark`) painted in part order after the
    /// owner's own box.
    pub control_parts: Vec<ControlPartGeometry>,
    pub text: Vec<UITextInstance>,
    pub text_effects: Vec<TextEffect>,
    pub text_baselines: HashMap<usize, f32>,
    pub text_sdf_ranges: HashMap<usize, f32>,
    pub text_samplers: HashMap<usize, UIImageSampler>,
    pub rect_baselines: HashMap<usize, f32>,
    pub control_rect_baselines: HashMap<usize, f32>,
    pub over_text_rect_baselines: HashMap<usize, f32>,
    /// Rules drawn over the glyphs. CSS paints `line-through` after the text it
    /// strikes, while `underline` and `overline` go behind it with the other
    /// rects, so this is the one bucket that replays last.
    pub over_text_rects: Vec<UIRectInstance>,
    /// The outline, which is the one part of a box drawn outside the box. It
    /// replays before the box pushes its own overflow clip, so a box that clips
    /// its content still shows the ring around it.
    pub outline_rects: Vec<UIRectInstance>,
}

impl NodeGeometry {
    pub fn append(&mut self, mut other: NodeGeometry) {
        let first_text = self.text.len();
        let rect_offset = self.rects.len();
        if self.cb_width == 0.0 {
            self.cb_width = other.cb_width;
        }
        self.replaced_vector |= other.replaced_vector;
        self.rect_borders.extend(
            other
                .rect_borders
                .drain()
                .map(|(index, border)| (index + rect_offset, border)),
        );
        self.text_samplers.extend(
            other
                .text_samplers
                .drain()
                .map(|(index, sampler)| (index + first_text, sampler)),
        );
        for (target, source, offset) in [
            (&mut self.text_baselines, &other.text_baselines, self.text.len()),
            (&mut self.text_sdf_ranges, &other.text_sdf_ranges, self.text.len()),
            (&mut self.rect_baselines, &other.rect_baselines, rect_offset),
            (
                &mut self.control_rect_baselines,
                &other.control_rect_baselines,
                self.control_rects.len(),
            ),
            (
                &mut self.over_text_rect_baselines,
                &other.over_text_rect_baselines,
                self.over_text_rects.len(),
            ),
        ] {
            target.extend(source.iter().map(|(&index, &baseline)| (index + offset, baseline)));
        }
        self.shadows.append(&mut other.shadows);
        self.rects.append(&mut other.rects);
        self.path_vertices.append(&mut other.path_vertices);
        self.gradients.append(&mut other.gradients);
        self.images.append(&mut other.images);
        self.background_layers.append(&mut other.background_layers);
        self.nine_slices.append(&mut other.nine_slices);
        self.control_rects.append(&mut other.control_rects);
        self.control_parts.append(&mut other.control_parts);
        self.text.append(&mut other.text);
        self.text_effects
            .extend(other.text_effects.into_iter().map(|cast| TextEffect {
                glyphs: cast.glyphs.start + first_text..cast.glyphs.end + first_text,
                ..cast
            }));
        self.over_text_rects.append(&mut other.over_text_rects);
        self.outline_rects.append(&mut other.outline_rects);
    }

    /// Return a clone of this geometry with every instance's colour alpha
    /// multiplied by `opacity`. Used by compositor layer promotion so that
    /// opacity transitions can replay cached geometry without re-emitting it.
    pub fn replay_with_opacity(&self, opacity: f32) -> NodeGeometry {
        let shadows = self
            .shadows
            .iter()
            .map(|s| {
                let mut s = *s;
                s.color[3] *= opacity;
                s
            })
            .collect();
        let rects = self
            .rects
            .iter()
            .map(|r| {
                let mut r = *r;
                r.color[3] *= opacity;
                r
            })
            .collect();
        let gradients = self
            .gradients
            .iter()
            .map(|g| {
                let mut g = g.clone();
                g.color[3] *= opacity;
                g
            })
            .collect();
        let images = self
            .images
            .iter()
            .map(|i| {
                let mut i = i.clone();
                i.instance.color[3] *= opacity;
                i
            })
            .collect();
        let background_layers = self
            .background_layers
            .iter()
            .map(|layer| BackgroundLayerGeometry {
                clip: layer.clip,
                kind: match &layer.kind {
                    BackgroundLayerKind::Gradient(g) => {
                        let mut g = g.clone();
                        g.color[3] *= opacity;
                        BackgroundLayerKind::Gradient(g)
                    }
                    BackgroundLayerKind::Image(i) => {
                        let mut i = i.clone();
                        i.instance.color[3] *= opacity;
                        BackgroundLayerKind::Image(i)
                    }
                },
            })
            .collect();
        let nine_slices = self
            .nine_slices
            .iter()
            .map(|ns| {
                let mut ns = ns.clone();
                for q in &mut ns.quads {
                    q.color[3] *= opacity;
                }
                ns
            })
            .collect();
        let control_rects = self
            .control_rects
            .iter()
            .map(|r| {
                let mut r = *r;
                r.color[3] *= opacity;
                r
            })
            .collect();
        let control_parts = self
            .control_parts
            .iter()
            .map(|part| ControlPartGeometry {
                style: part.style.clone(),
                layout: part.layout,
                geometry: Box::new(part.geometry.replay_with_opacity(opacity)),
            })
            .collect();
        let text = self
            .text
            .iter()
            .enumerate()
            .map(|(index, t)| {
                let mut t = *t;
                let shadow_caster = self
                    .text_effects
                    .iter()
                    .any(|effect| effect.shadow_only && effect.glyphs.contains(&index));
                if !shadow_caster {
                    t.color[3] *= opacity;
                }
                t
            })
            .collect();
        let over_text_rects = self
            .over_text_rects
            .iter()
            .map(|r| {
                let mut r = *r;
                r.color[3] *= opacity;
                r
            })
            .collect();
        let outline_rects = self
            .outline_rects
            .iter()
            .map(|r| {
                let mut r = *r;
                r.color[3] *= opacity;
                r
            })
            .collect();
        let rect_borders = self
            .rect_borders
            .iter()
            .map(|(&index, border)| {
                let mut border = *border;
                for color in &mut border.colors {
                    color[3] *= opacity;
                }
                (index, border)
            })
            .collect();
        NodeGeometry {
            cb_width: self.cb_width,
            replaced_vector: self.replaced_vector,
            rect_borders,
            text_baselines: self.text_baselines.clone(),
            text_sdf_ranges: self.text_sdf_ranges.clone(),
            text_samplers: self.text_samplers.clone(),
            rect_baselines: self.rect_baselines.clone(),
            control_rect_baselines: self.control_rect_baselines.clone(),
            over_text_rect_baselines: self.over_text_rect_baselines.clone(),
            shadows,
            rects,
            path_vertices: self
                .path_vertices
                .iter()
                .map(|vertex| {
                    let mut vertex = *vertex;
                    vertex.color[3] *= opacity;
                    vertex
                })
                .collect(),
            gradients,
            images,
            background_layers,
            nine_slices,
            control_rects,
            control_parts,
            text,
            text_effects: self
                .text_effects
                .iter()
                .map(|effect| effect.with_opacity(opacity))
                .collect(),
            over_text_rects,
            outline_rects,
        }
    }
}

/// Per-canvas geometry cache, keyed by DOM node index.
///
/// On each paint pass the tree is walked depth-first. Dirty nodes re-emit
/// their instances into fresh [`NodeGeometry`] entries; clean nodes replay
/// their cached instances directly into the draw-list builder.
#[derive(Debug, Default)]
pub struct GeometryCache {
    nodes: HashMap<Entity, NodeGeometry>,
}

impl GeometryCache {
    pub fn new() -> Self {
        Self { nodes: HashMap::new() }
    }

    pub fn get(&self, entity: Entity) -> Option<&NodeGeometry> {
        self.nodes.get(&entity)
    }

    pub fn insert(&mut self, entity: Entity, geo: NodeGeometry) {
        self.nodes.insert(entity, geo);
    }

    pub fn remove(&mut self, entity: Entity) {
        self.nodes.remove(&entity);
    }

    pub fn clear(&mut self) {
        self.nodes.clear();
    }
}

#[cfg(test)]
#[path = "tests/geometry_cache/mod.rs"]
mod tests;
