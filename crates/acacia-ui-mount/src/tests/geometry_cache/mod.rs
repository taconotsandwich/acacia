use super::*;
use acacia_core::engine::EntityBits;
#[test]
fn insert_and_get() {
    let mut cache = GeometryCache::new();
    let entity = Entity::new(0, 1);
    assert!(cache.get(entity).is_none());

    let geo = NodeGeometry {
        rects: vec![UIRectInstance {
            position: [10.0, 20.0],
            size: [100.0, 50.0],
            color: [1.0, 0.0, 0.0, 1.0],
            corner_radii: [4.0; 4],
            border_widths: [0.0; 4],
        }],
        ..Default::default()
    };
    cache.insert(entity, geo);

    let retrieved = cache.get(entity).expect("should exist after insert");
    assert_eq!(retrieved.rects.len(), 1);
    assert_eq!(retrieved.rects[0].position, [10.0, 20.0]);
    assert!(retrieved.shadows.is_empty());
    assert!(retrieved.images.is_empty());
    assert!(retrieved.text.is_empty());
}

#[test]
fn remove_entry() {
    let mut cache = GeometryCache::new();
    let entity = Entity::new(5, 1);
    cache.insert(entity, NodeGeometry::default());
    assert!(cache.get(entity).is_some());
    cache.remove(entity);
    assert!(cache.get(entity).is_none());
}

#[test]
fn clear_all() {
    let mut cache = GeometryCache::new();
    let e0 = Entity::new(0, 1);
    let e1 = Entity::new(1, 1);
    let e2 = Entity::new(2, 1);
    cache.insert(e0, NodeGeometry::default());
    cache.insert(e1, NodeGeometry::default());
    cache.insert(e2, NodeGeometry::default());
    cache.clear();
    assert!(cache.get(e0).is_none());
    assert!(cache.get(e1).is_none());
    assert!(cache.get(e2).is_none());
}

#[test]
fn replay_with_opacity_scales_alpha() {
    let geo = NodeGeometry {
        path_vertices: vec![acacia_ui_paint::UIPathVertex {
            position: [10.0, 20.0],
            center: [10.0, 19.0],
            color: [0.2, 0.4, 0.6, 0.8],
            radius: 1.0,
            padding: [0.0; 3],
        }],
        rects: vec![UIRectInstance {
            position: [0.0, 0.0],
            size: [100.0, 50.0],
            color: [1.0, 0.0, 0.0, 1.0],
            corner_radii: [0.0; 4],
            border_widths: [0.0; 4],
        }],
        shadows: vec![UIShadowInstance {
            position: [0.0, 0.0],
            size: [100.0, 50.0],
            color: [0.0, 0.0, 0.0, 0.8],
            corner_radius: 4.0,
            blur_radius: 8.0,
            inset: 0.0,
            _padding: 0.0,
        }],
        gradients: vec![acacia_ui_paint::UIGradientQuad {
            position: [0.0, 0.0],
            size: [100.0, 50.0],
            corner_radii: [0.0; 4],
            color: [1.0, 1.0, 1.0, 0.6],
            gradient: acacia_ui_paint::NormalizedGradient::normalize(
                acacia_ui_paint::GradientGeometry::Linear {
                    angle: acacia_ui_api::UIAngle::ZERO,
                },
                &[
                    acacia_ui_paint::GradientStop {
                        color: [1.0, 0.0, 0.0, 1.0],
                        position: Some(0.0),
                    },
                    acacia_ui_paint::GradientStop {
                        color: [0.0, 0.0, 1.0, 1.0],
                        position: Some(1.0),
                    },
                ],
            )
            .expect("two placed stops normalize"),
        }],
        images: vec![UIImageInstance {
            source: acacia_ui_paint::UIImageSource::Key("textures/icon.png".to_string()),
            instance: UITextInstance {
                position: [0.0, 0.0],
                size: [64.0, 64.0],
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                color: [1.0, 1.0, 1.0, 1.0],
            },
            placement: acacia_ui_paint::UIImagePlacement::Authored,
            sampler: acacia_ui_api::UIImageSampler::default(),
        }],
        nine_slices: Vec::new(),
        control_rects: Vec::new(),
        text: vec![UITextInstance {
            position: [10.0, 10.0],
            size: [8.0, 12.0],
            uv_min: [0.0, 0.0],
            uv_max: [0.5, 0.5],
            color: [0.0, 0.0, 0.0, 0.9],
        }],
        over_text_rects: Vec::new(),
        outline_rects: vec![UIRectInstance {
            position: [-2.0, -2.0],
            size: [104.0, 54.0],
            color: [0.0, 0.0, 1.0, 1.0],
            corner_radii: [0.0; 4],
            border_widths: [2.0; 4],
        }],
        text_baselines: HashMap::from([(0, 22.4)]),
        ..Default::default()
    };

    let adjusted = geo.replay_with_opacity(0.5);
    assert_eq!(adjusted.text_baselines, geo.text_baselines);
    assert_eq!(adjusted.path_vertices[0].color, [0.2, 0.4, 0.6, 0.4]);
    assert_eq!(adjusted.path_vertices[0].position, geo.path_vertices[0].position);
    assert_eq!(geo.path_vertices[0].color[3], 0.8);

    // RGB channels unchanged, alpha multiplied by 0.5
    assert_eq!(adjusted.rects[0].color, [1.0, 0.0, 0.0, 0.5]);
    assert!((adjusted.shadows[0].color[3] - 0.4).abs() < 1e-6);
    assert_eq!(adjusted.images[0].instance.color, [1.0, 1.0, 1.0, 0.5]);
    // A gradient dims by the same multiply, and keeps the stops it samples.
    assert!((adjusted.gradients[0].color[3] - 0.3).abs() < 1e-6);
    assert_eq!(adjusted.gradients[0].gradient, geo.gradients[0].gradient);
    // The image's source key is carried through unchanged.
    assert_eq!(adjusted.images[0].source.asset_key(), Some("textures/icon.png"));
    assert!((adjusted.text[0].color[3] - 0.45).abs() < 1e-6);
    assert_eq!(adjusted.outline_rects[0].color, [0.0, 0.0, 1.0, 0.5]);
    assert!(adjusted.background_layers.is_empty());

    let mut layered = geo.clone();
    layered.background_layers = vec![
        crate::geometry_cache::BackgroundLayerGeometry {
            clip: acacia_ui_style::BackgroundBox::PaddingBox,
            kind: crate::geometry_cache::BackgroundLayerKind::Gradient(geo.gradients[0].clone()),
        },
        crate::geometry_cache::BackgroundLayerGeometry {
            clip: acacia_ui_style::BackgroundBox::ContentBox,
            kind: crate::geometry_cache::BackgroundLayerKind::Image(geo.images[0].clone()),
        },
    ];
    let layered_adjusted = layered.replay_with_opacity(0.5);
    assert_eq!(layered_adjusted.background_layers.len(), 2);
    match &layered_adjusted.background_layers[0].kind {
        crate::geometry_cache::BackgroundLayerKind::Gradient(g) => {
            assert!((g.color[3] - 0.3).abs() < 1e-6);
        }
        other => panic!("expected gradient layer, got {other:?}"),
    }
    match &layered_adjusted.background_layers[1].kind {
        crate::geometry_cache::BackgroundLayerKind::Image(i) => {
            assert_eq!(i.instance.color, [1.0, 1.0, 1.0, 0.5]);
        }
        other => panic!("expected image layer, got {other:?}"),
    }

    // Position/size/other fields unchanged
    assert_eq!(adjusted.rects[0].position, [0.0, 0.0]);
    assert_eq!(adjusted.rects[0].size, [100.0, 50.0]);
    assert_eq!(adjusted.shadows[0].blur_radius, 8.0);
}

#[test]
fn replay_with_opacity_preserves_original() {
    let geo = NodeGeometry {
        rects: vec![UIRectInstance {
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
        rects: vec![UIRectInstance {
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
        rects: vec![UIRectInstance {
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
    let entity = Entity::new(3, 1);
    let geo1 = NodeGeometry {
        rects: vec![UIRectInstance {
            position: [0.0; 2],
            size: [10.0; 2],
            color: [1.0; 4],
            corner_radii: [0.0; 4],
            border_widths: [0.0; 4],
        }],
        ..Default::default()
    };
    cache.insert(entity, geo1);
    assert_eq!(cache.get(entity).unwrap().rects.len(), 1);

    let geo2 = NodeGeometry {
        rects: vec![
            UIRectInstance {
                position: [0.0; 2],
                size: [20.0; 2],
                color: [0.5; 4],
                corner_radii: [0.0; 4],
                border_widths: [0.0; 4],
            },
            UIRectInstance {
                position: [5.0; 2],
                size: [15.0; 2],
                color: [0.0; 4],
                corner_radii: [2.0; 4],
                border_widths: [0.0; 4],
            },
        ],
        ..Default::default()
    };
    cache.insert(entity, geo2);
    assert_eq!(cache.get(entity).unwrap().rects.len(), 2);
}
