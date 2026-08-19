use acacia_core::AssetId;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// 64-bit bitmask for up to 64 annotation categories.
pub type TagMask = u64;

/// Compact representation of current pose (key joint positions and velocities).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoseFeature {
    pub joint_positions: [Vec3; 6],
    pub joint_velocities: [Vec3; 6],
}

impl Default for PoseFeature {
    fn default() -> Self {
        Self {
            joint_positions: [Vec3::ZERO; 6],
            joint_velocities: [Vec3::ZERO; 6],
        }
    }
}

/// Desired future trajectory (positions and facing directions at fixed time offsets).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrajectoryFeature {
    pub future_positions: [Vec2; 4],
    pub future_facings: [Vec2; 4],
}

impl Default for TrajectoryFeature {
    fn default() -> Self {
        Self {
            future_positions: [Vec2::ZERO; 4],
            future_facings: [Vec2::X; 4], // default facing forward
        }
    }
}

/// Pre-processed motion matching database. Asset type.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionDatabase {
    pub skeleton_id: AssetId,
    pub clip_ids: Vec<AssetId>,
    pub pose_features: Vec<PoseFeature>,
    pub trajectory_features: Vec<TrajectoryFeature>,
    pub clip_indices: Vec<u16>,
    pub clip_times: Vec<f32>,
    pub tags: Vec<TagMask>,
    pub tag_names: Vec<String>,
    pub sample_rate: f32,
    pub frame_count: u32,
}

impl acacia_core::Resource for MotionDatabase {}
impl acacia_core::Asset for MotionDatabase {
    const TYPE_NAME: &'static str = "acacia.animation3d.motiondatabase";
}

pub struct MotionDatabaseLoader;

impl AssetLoader for MotionDatabaseLoader {
    type Asset = MotionDatabase;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<MotionDatabase, AssetError> {
        let database: MotionDatabase = crate::asset_codec::decode(bytes)
            .map_err(|err| AssetError::Deserialize(err.to_string()))?;
        if database.skeleton_id != AssetId::NIL {
            ctx.add_dependency(database.skeleton_id);
        }
        for clip_id in &database.clip_ids {
            if *clip_id != AssetId::NIL {
                ctx.add_dependency(*clip_id);
            }
        }
        Ok(database)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

impl MotionDatabase {
    pub fn new(skeleton_id: AssetId, sample_rate: f32) -> Self {
        Self {
            skeleton_id,
            clip_ids: Vec::new(),
            pose_features: Vec::new(),
            trajectory_features: Vec::new(),
            clip_indices: Vec::new(),
            clip_times: Vec::new(),
            tags: Vec::new(),
            tag_names: Vec::new(),
            sample_rate,
            frame_count: 0,
        }
    }

    /// Get the tag mask bit for a named tag. Returns None if not found.
    pub fn tag_bit(&self, name: &str) -> Option<u32> {
        self.tag_names
            .iter()
            .position(|n| n == name)
            .map(|i| i as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_database() {
        let db = MotionDatabase::new(AssetId::default(), 30.0);
        assert_eq!(db.frame_count, 0);
        assert!(db.clip_ids.is_empty());
        assert!(db.pose_features.is_empty());
        assert!(db.trajectory_features.is_empty());
        assert_eq!(db.sample_rate, 30.0);
    }

    #[test]
    fn test_tag_bit_lookup() {
        let mut db = MotionDatabase::new(AssetId::default(), 30.0);
        db.tag_names.push("idle".to_string());
        db.tag_names.push("walk".to_string());
        db.tag_names.push("run".to_string());

        assert_eq!(db.tag_bit("idle"), Some(0));
        assert_eq!(db.tag_bit("walk"), Some(1));
        assert_eq!(db.tag_bit("run"), Some(2));
        assert_eq!(db.tag_bit("jump"), None);
    }
}
