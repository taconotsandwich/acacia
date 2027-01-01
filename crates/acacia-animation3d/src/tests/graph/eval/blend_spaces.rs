//! Blend spaces weigh the entries around their parameters.

use super::playback_channel::{clip_server, ramp};
use super::*;
use crate::clip_source::ClipSamplingContext;
use crate::graph::node::{BlendEntry1D, BlendEntry2D};
use acacia_animation_core::LoopMode;
use acacia_animation_core::SyncGroupConfig;
use acacia_loader::AssetServer;

/// A looping one-second clip that holds its bone at `height` on Y.
fn holding(server: &mut AssetServer, height: f32) -> AssetId {
    ramp(server, AssetId::NIL, 1.0, LoopMode::Loop, height)
}

/// The height `node` shows on its first update with float parameters
/// `values`, in order.
fn height(server: &AssetServer, node: GraphNode, values: &[f32]) -> f32 {
    height_after(server, node, values, &mut [0; 16])
}

/// The height `node` shows with float parameters `values` on an update that
/// starts from `state`.
fn height_after(server: &AssetServer, node: GraphNode, values: &[f32], state: &mut [u8]) -> f32 {
    let skeleton = make_skeleton(1);
    let mut ctx = make_ctx(&skeleton);
    ctx.asset_server = Some(server);
    ctx.sampling = ClipSamplingContext::new(AssetId::NIL, Default::default());
    let mut layout = ParameterLayout::default();
    for index in 0..values.len() {
        acacia_animation_core::engine::parameter_layout_float_names_mut(&mut layout)
            .insert(format!("p{index}"), index as u16);
    }
    let mut params = AnimationParameters::new(&layout);
    for (index, value) in values.iter().enumerate() {
        assert!(params.set_float(&layout, &format!("p{index}"), *value));
    }
    let mut arena = PoseArena::new(1, 1);
    let nodes = [node, GraphNode::Output { input: 0 }];
    let out = evaluate(&nodes, state, &params, &mut arena, &ctx).unwrap();
    arena.slot(out).transforms[0].translation.y
}

#[test]
fn a_synced_1d_blend_space_blends_the_two_entries_either_side_of_its_parameter() {
    let mut server = clip_server();
    let entries = [1.0, 2.0, 4.0]
        .into_iter()
        .zip([0, 4, 8])
        .enumerate()
        .map(|(index, (height, cursor_offset))| BlendEntry1D {
            position: index as f32,
            clip: holding(&mut server, height).into(),
            cursor_offset,
        })
        .collect();
    let node = GraphNode::BlendSpace1D {
        entries,
        param: 0,
        sync: Some(SyncGroupConfig {
            group_name: "locomotion".into(),
            marker_based: false,
        }),
        out: 0,
    };
    for (value, expected) in [(0.5, 1.5), (1.5, 3.0)] {
        let shown = height(&server, node.clone(), &[value]);
        assert!((shown - expected).abs() < 1e-4, "at {value}: {shown}, not {expected}");
    }
}

#[test]
fn a_synced_follower_shorter_than_its_cursors_precision_still_evaluates() {
    const CURSOR: f32 = 20_000.0;
    let mut server = clip_server();
    let leader = holding(&mut server, 1.0);
    let follower = ramp(&mut server, AssetId::NIL, 0.0005, LoopMode::Loop, 3.0);
    let sync = Some(SyncGroupConfig {
        group_name: "locomotion".into(),
        marker_based: false,
    });
    let one = GraphNode::BlendSpace1D {
        entries: vec![
            BlendEntry1D {
                position: 0.0,
                clip: leader.into(),
                cursor_offset: 0,
            },
            BlendEntry1D {
                position: 1.0,
                clip: follower.into(),
                cursor_offset: 4,
            },
        ],
        param: 0,
        sync: sync.clone(),
        out: 0,
    };
    let two = GraphNode::BlendSpace2D {
        entries: vec![
            BlendEntry2D {
                position: [0.0, 0.0],
                clip: leader.into(),
                cursor_offset: 0,
            },
            BlendEntry2D {
                position: [1.0, 0.0],
                clip: follower.into(),
                cursor_offset: 4,
            },
        ],
        param_x: 0,
        param_y: 1,
        sync,
        out: 0,
    };
    for (node, values, expected) in [(one, &[0.25][..], 1.5), (two, &[0.25, 0.0][..], 1.2)] {
        let mut state = [0; 16];
        write_f32(&mut state, 4, CURSOR);
        let shown = height_after(&server, node, values, &mut state);
        assert!((shown - expected).abs() < 1e-4, "{shown}, not {expected}");
        assert!(read_f32(&state, 4) >= CURSOR);
    }
}

#[test]
fn a_2d_blend_space_weighs_its_entries_by_inverse_squared_distance() {
    let mut server = clip_server();
    let mut entry = |position, height, cursor_offset| BlendEntry2D {
        position,
        clip: holding(&mut server, height).into(),
        cursor_offset,
    };
    let node = GraphNode::BlendSpace2D {
        entries: vec![entry([0.0, 0.0], 1.0, 0), entry([1.0, 0.0], 11.0, 4)],
        param_x: 0,
        param_y: 1,
        sync: None,
        out: 0,
    };
    // A quarter of the way along, the far entry is three times as far, so it
    // weighs a ninth of the near one: a tenth of the blend.
    let shown = height(&server, node, &[0.25, 0.0]);
    assert!((shown - 2.0).abs() < 1e-4, "{shown}");
}
