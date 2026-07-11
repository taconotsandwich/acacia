use std::collections::HashMap;

use acacia_ui_paint::{
    NineSliceSource, UiImageInstance, UiRectInstance, UiShadowInstance, UiTextInstance,
};

/// A nine-slice (`border-image`) draw: nine destination quads in row-major order
/// sharing one source image `key`, plus the source-space slice descriptor. The
/// destination rects are final; the source UV sub-rects are finalized at GPU
/// upload from `source` and the resolved atlas rect.
#[derive(Debug, Clone)]
pub struct NineSliceGeometry {
    pub key: String,
    pub source: NineSliceSource,
    pub quads: [UiTextInstance; 9],
}

/// Cached rendered geometry for a single DOM node.
///
/// Stores the instances emitted by `paint_node` so that unchanged nodes can
/// replay their geometry without recomputing it from style + layout.
#[derive(Debug, Clone, Default)]
pub struct NodeGeometry {
    pub shadows: Vec<UiShadowInstance>,
    pub rects: Vec<UiRectInstance>,
    pub images: Vec<UiImageInstance>,
    pub nine_slices: Vec<NineSliceGeometry>,
    /// Native control chrome painted after image-backed box art but before
    /// text, so toggles/sliders/carets stay visible over backgrounds.
    pub control_rects: Vec<UiRectInstance>,
    pub text: Vec<UiTextInstance>,
}

impl NodeGeometry {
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
        let images = self
            .images
            .iter()
            .map(|i| {
                let mut i = i.clone();
                i.instance.color[3] *= opacity;
                i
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
        let text = self
            .text
            .iter()
            .map(|t| {
                let mut t = *t;
                t.color[3] *= opacity;
                t
            })
            .collect();
        NodeGeometry {
            shadows,
            rects,
            images,
            nine_slices,
            control_rects,
            text,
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
    nodes: HashMap<u32, NodeGeometry>,
}

impl GeometryCache {
    pub fn new() -> Self {
        Self {
            nodes: HashMap::new(),
        }
    }

    pub fn get(&self, idx: u32) -> Option<&NodeGeometry> {
        self.nodes.get(&idx)
    }

    pub fn insert(&mut self, idx: u32, geo: NodeGeometry) {
        self.nodes.insert(idx, geo);
    }

    pub fn remove(&mut self, idx: u32) {
        self.nodes.remove(&idx);
    }

    pub fn clear(&mut self) {
        self.nodes.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_and_get() {
        let mut cache = GeometryCache::new();
        assert!(cache.get(0).is_none());

        let geo = NodeGeometry {
            rects: vec![UiRectInstance {
                position: [10.0, 20.0],
                size: [100.0, 50.0],
                color: [1.0, 0.0, 0.0, 1.0],
                corner_radii: [4.0; 4],
                border_widths: [0.0; 4],
            }],
            ..Default::default()
        };
        cache.insert(0, geo);

        let retrieved = cache.get(0).expect("should exist after insert");
        assert_eq!(retrieved.rects.len(), 1);
        assert_eq!(retrieved.rects[0].position, [10.0, 20.0]);
        assert!(retrieved.shadows.is_empty());
        assert!(retrieved.images.is_empty());
        assert!(retrieved.text.is_empty());
    }

    #[test]
    fn remove_entry() {
        let mut cache = GeometryCache::new();
        cache.insert(5, NodeGeometry::default());
        assert!(cache.get(5).is_some());
        cache.remove(5);
        assert!(cache.get(5).is_none());
    }

    #[test]
    fn clear_all() {
        let mut cache = GeometryCache::new();
        cache.insert(0, NodeGeometry::default());
        cache.insert(1, NodeGeometry::default());
        cache.insert(2, NodeGeometry::default());
        cache.clear();
        assert!(cache.get(0).is_none());
        assert!(cache.get(1).is_none());
        assert!(cache.get(2).is_none());
    }

    #[test]
    fn replay_with_opacity_scales_alpha() {
        let geo = NodeGeometry {
            rects: vec![UiRectInstance {
                position: [0.0, 0.0],
                size: [100.0, 50.0],
                color: [1.0, 0.0, 0.0, 1.0],
                corner_radii: [0.0; 4],
                border_widths: [0.0; 4],
            }],
            shadows: vec![UiShadowInstance {
                position: [0.0, 0.0],
                size: [100.0, 50.0],
                color: [0.0, 0.0, 0.0, 0.8],
                corner_radius: 4.0,
                blur_radius: 8.0,
                inset: 0.0,
                _padding: 0.0,
            }],
            images: vec![UiImageInstance {
                key: "textures/icon.png".to_string(),
                instance: UiTextInstance {
                    position: [0.0, 0.0],
                    size: [64.0, 64.0],
                    uv_min: [0.0, 0.0],
                    uv_max: [1.0, 1.0],
                    color: [1.0, 1.0, 1.0, 1.0],
                },
            }],
            nine_slices: Vec::new(),
            control_rects: Vec::new(),
            text: vec![UiTextInstance {
                position: [10.0, 10.0],
                size: [8.0, 12.0],
                uv_min: [0.0, 0.0],
                uv_max: [0.5, 0.5],
                color: [0.0, 0.0, 0.0, 0.9],
            }],
        };

        let adjusted = geo.replay_with_opacity(0.5);

        // RGB channels unchanged, alpha multiplied by 0.5
        assert_eq!(adjusted.rects[0].color, [1.0, 0.0, 0.0, 0.5]);
        assert!((adjusted.shadows[0].color[3] - 0.4).abs() < 1e-6);
        assert_eq!(adjusted.images[0].instance.color, [1.0, 1.0, 1.0, 0.5]);
        // The image's source key is carried through unchanged.
        assert_eq!(adjusted.images[0].key, "textures/icon.png");
        assert!((adjusted.text[0].color[3] - 0.45).abs() < 1e-6);

        // Position/size/other fields unchanged
        assert_eq!(adjusted.rects[0].position, [0.0, 0.0]);
        assert_eq!(adjusted.rects[0].size, [100.0, 50.0]);
        assert_eq!(adjusted.shadows[0].blur_radius, 8.0);
    }

    #[test]
    fn replay_with_opacity_preserves_original() {
        let geo = NodeGeometry {
            rects: vec![UiRectInstance {
                position: [0.0, 0.0],
                size: [10.0, 10.0],
                color: [1.0, 1.0, 1.0, 1.0],
                corner_radii: [0.0; 4],
                border_widths: [0.0; 4],
            }],
            ..Default::default()
        };

        let _adjusted = geo.replay_with_opacity(0.3);

        // Original geometry is unchanged.
        assert_eq!(geo.rects[0].color[3], 1.0);
    }

    #[test]
    fn replay_with_opacity_zero() {
        let geo = NodeGeometry {
            rects: vec![UiRectInstance {
                position: [0.0, 0.0],
                size: [10.0, 10.0],
                color: [1.0, 0.0, 0.0, 0.8],
                corner_radii: [0.0; 4],
                border_widths: [0.0; 4],
            }],
            ..Default::default()
        };

        let adjusted = geo.replay_with_opacity(0.0);
        assert_eq!(adjusted.rects[0].color[3], 0.0);
    }

    #[test]
    fn replay_with_opacity_one_is_identity() {
        let geo = NodeGeometry {
            rects: vec![UiRectInstance {
                position: [5.0, 10.0],
                size: [20.0, 30.0],
                color: [0.5, 0.6, 0.7, 0.8],
                corner_radii: [2.0; 4],
                border_widths: [0.0; 4],
            }],
            ..Default::default()
        };

        let adjusted = geo.replay_with_opacity(1.0);
        assert_eq!(adjusted.rects[0].color, geo.rects[0].color);
    }

    #[test]
    fn overwrite_existing() {
        let mut cache = GeometryCache::new();
        let geo1 = NodeGeometry {
            rects: vec![UiRectInstance {
                position: [0.0; 2],
                size: [10.0; 2],
                color: [1.0; 4],
                corner_radii: [0.0; 4],
                border_widths: [0.0; 4],
            }],
            ..Default::default()
        };
        cache.insert(3, geo1);
        assert_eq!(cache.get(3).unwrap().rects.len(), 1);

        let geo2 = NodeGeometry {
            rects: vec![
                UiRectInstance {
                    position: [0.0; 2],
                    size: [20.0; 2],
                    color: [0.5; 4],
                    corner_radii: [0.0; 4],
                    border_widths: [0.0; 4],
                },
                UiRectInstance {
                    position: [5.0; 2],
                    size: [15.0; 2],
                    color: [0.0; 4],
                    corner_radii: [2.0; 4],
                    border_widths: [0.0; 4],
                },
            ],
            ..Default::default()
        };
        cache.insert(3, geo2);
        assert_eq!(cache.get(3).unwrap().rects.len(), 2);
    }
}
