//! Compiled flat pose-slot graph representation for [`AnimationGraph2D`].

use acacia_animation_core::engine::{
    animation_bool_named, animation_float_named, animation_int_named, animation_trigger_named,
    parameter_layout_bool_index, parameter_layout_float_index, parameter_layout_int_index,
    parameter_layout_trigger_index,
};
use acacia_animation_core::{
    AnimationBool, AnimationFloat, AnimationInt, AnimationTrigger, BoneMask, LoopMode, ParameterLayout, SyncGroupConfig,
};
use acacia_core::{Asset, AssetId, Resource};
use serde::{Deserialize, Serialize};

/// Byte footprint of one `PlaybackChannel` node in the packed graph state blob:
/// `current: u16`, `previous: u16`, `target: u16`, `elapsed: f32`, `duration: f32`.
pub const PLAYBACK_CHANNEL_STATE_BYTES_2D: u32 = 14;
/// Sentinel stored in the channel's `target` field when no fade is running.
pub const PLAYBACK_CHANNEL_NO_TARGET_2D: u16 = u16::MAX;

/// A single compiled node in an [`AnimationGraph2D`].
#[derive(Debug, Clone, Serialize)]
pub enum GraphNode2D {
    RestPose {
        out: u8,
    },
    Clip {
        clip_id: AssetId,
        loop_mode: LoopMode,
        speed: f32,
        speed_param: Option<u16>,
        cursor_offset: u32,
        out: u8,
    },
    Blend2 {
        a: u8,
        b: u8,
        alpha: f32,
        alpha_param: Option<u16>,
        mask: Option<BoneMask>,
        out: u8,
    },
    Additive {
        base: u8,
        additive: u8,
        alpha: f32,
        alpha_param: Option<u16>,
        mask: Option<BoneMask>,
        out: u8,
    },
    BlendSpace1D {
        entries: Vec<BlendEntry1D2D>,
        param: u16,
        sync: Option<SyncGroupConfig>,
        out: u8,
    },
    BlendSpace2D {
        entries: Vec<BlendEntry2D2D>,
        param_x: u16,
        param_y: u16,
        sync: Option<SyncGroupConfig>,
        out: u8,
    },
    PlaybackChannel {
        id: u32,
        states: Vec<State2D>,
        state_offset: u32,
        out: u8,
    },
    MontageSlot {
        slot_name: String,
        source: u8,
        mask: Option<BoneMask>,
        out: u8,
    },
    Output {
        input: u8,
    },
}

/// Compiled 2D skeletal animation graph asset (`acacia.animation2d.animationgraph`).
#[derive(Debug, Clone, Serialize)]
pub struct AnimationGraph2D {
    pub(crate) skeleton_id: AssetId,
    pub(crate) nodes: Vec<GraphNode2D>,
    pub(crate) parameter_layout: ParameterLayout,
    pub(crate) clip_references: Vec<AssetId>,
    pub(crate) max_concurrent_poses: u8,
    pub(crate) state_size: u32,
    pub(crate) state_metadata: Vec<StateDebugInfo2D>,
}

impl Resource for AnimationGraph2D {}

impl Asset for AnimationGraph2D {
    const TYPE_NAME: &'static str = "acacia.animation2d.animationgraph";
}

impl AnimationGraph2D {
    /// The float parameter named `name`, if the graph declares one.
    pub fn float(&self, name: &str) -> Option<AnimationFloat> {
        parameter_layout_float_index(&self.parameter_layout, name).map(|_| animation_float_named(name))
    }

    /// The bool parameter named `name`, if the graph declares one.
    pub fn bool(&self, name: &str) -> Option<AnimationBool> {
        parameter_layout_bool_index(&self.parameter_layout, name).map(|_| animation_bool_named(name))
    }

    /// The int parameter named `name`, if the graph declares one.
    pub fn int(&self, name: &str) -> Option<AnimationInt> {
        parameter_layout_int_index(&self.parameter_layout, name).map(|_| animation_int_named(name))
    }

    /// The trigger parameter named `name`, if the graph declares one.
    pub fn trigger(&self, name: &str) -> Option<AnimationTrigger> {
        parameter_layout_trigger_index(&self.parameter_layout, name).map(|_| animation_trigger_named(name))
    }

    #[cfg(feature = "render")]
    pub(crate) fn nodes(&self) -> &[GraphNode2D] {
        &self.nodes
    }

    #[cfg(feature = "render")]
    pub(crate) fn max_concurrent_poses(&self) -> u8 {
        self.max_concurrent_poses
    }

    /// Deterministic fingerprint of everything evaluation reads from this graph
    /// (`state_metadata` editor positions excluded), so two compiles of the same
    /// authored revision agree and any evaluation change differs.
    pub(crate) fn revision(&self) -> Option<u64> {
        let identity_tuple = (
            &self.skeleton_id,
            &self.nodes,
            &self.parameter_layout,
            &self.clip_references,
            self.max_concurrent_poses,
            self.state_size,
        );
        let bytes = acacia_binary::typed_payload::encode("acacia.animation2d.graph.identity", &identity_tuple).ok()?;
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for &byte in &bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        Some(hash)
    }
}

/// Debug and hot-reload metadata for one compiled node in [`AnimationGraph2D`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateDebugInfo2D {
    pub node_name: String,
    pub editor_position: [f32; 2],
    pub node_type: String,
    pub source_node: Option<uuid::Uuid>,
    pub source_id: u32,
}

/// One state inside a compiled [`GraphNode2D::PlaybackChannel`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct State2D {
    pub name: String,
    pub pose: Option<u16>,
    pub nodes: std::ops::Range<u16>,
    pub tags: Vec<String>,
}

/// One sample point in a compiled [`GraphNode2D::BlendSpace1D`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlendEntry1D2D {
    pub position: f32,
    pub clip_id: AssetId,
    pub loop_mode: LoopMode,
    pub cursor_offset: u32,
}

/// One sample point in a compiled [`GraphNode2D::BlendSpace2D`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlendEntry2D2D {
    pub position: [f32; 2],
    pub clip_id: AssetId,
    pub loop_mode: LoopMode,
    pub cursor_offset: u32,
}
