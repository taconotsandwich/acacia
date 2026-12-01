use std::collections::HashMap;
use std::hash::Hash;

use acacia_core::{AssetId, NodePose3D};
use glam::Mat4;

use crate::document::{
    CameraProjection, ColorSpace, MaterialTextures, ModelCamera, ModelDocument, ModelNode, ModelTexture,
    NodeAttachment, TextureBinding, TextureSampler, TextureSource,
};
use crate::settings::TextureColorSpacePolicy;
use crate::settings_resolve::{ResolvedMaterialOverride, ResolvedModelImportSettings};

/// Resolve the effective texture color space for a material slot under import settings.
#[must_use]
pub fn effective_color_space(settings: &ResolvedModelImportSettings, default: ColorSpace) -> ColorSpace {
    match settings.texture_color_space {
        TextureColorSpacePolicy::Auto => default,
        TextureColorSpacePolicy::Srgb => ColorSpace::Srgb,
        TextureColorSpacePolicy::Linear => ColorSpace::Linear,
    }
}

/// Compute per-bone bind correction transforms (`skeleton_ibm.inverse() * mesh_ibm`)
/// relative to the skeleton reference palette.
#[must_use]
pub fn compute_bind_correction(skeleton_bind: &[Mat4], mesh_binds: impl IntoIterator<Item = (u16, Mat4)>) -> Vec<Mat4> {
    let mut correction = vec![Mat4::IDENTITY; skeleton_bind.len()];
    for (bone_idx, mesh_ibm) in mesh_binds {
        if let Some(skeleton_ibm) = skeleton_bind.get(bone_idx as usize) {
            correction[bone_idx as usize] = skeleton_ibm.inverse() * mesh_ibm;
        }
    }
    correction
}

/// Clamp a camera aspect ratio to a positive finite value, defaulting to 16:9.
#[must_use]
pub fn clamp_camera_aspect(aspect: Option<f32>) -> f32 {
    aspect
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(16.0 / 9.0)
}

/// Clamp a perspective camera field of view in degrees to `[1, 179]`, defaulting to `60.0`.
#[must_use]
pub fn clamp_camera_fov_deg(fov_deg: f32) -> f32 {
    if fov_deg.is_finite() && fov_deg > 0.0 {
        fov_deg.clamp(1.0, 179.0)
    } else {
        60.0
    }
}

/// Clamp a camera far clip plane beyond `near`, defaulting to `1000.0`.
#[must_use]
pub fn clamp_camera_far(far: Option<f32>, near: f32) -> f32 {
    far.filter(|value| value.is_finite() && *value > near)
        .map(|value| value.max(near + 0.001))
        .unwrap_or_else(|| 1000.0_f32.max(near + 0.001))
}

/// Clamp spot light `(inner, outer)` cone angles in degrees and convert to radians.
#[must_use]
pub fn clamp_spot_cone_deg(inner_deg: f32, outer_deg: f32) -> (f32, f32) {
    let outer = outer_deg.clamp(0.1, 179.0);
    let inner = inner_deg.clamp(0.0, outer);
    (inner.to_radians(), outer.to_radians())
}

impl ModelCamera {
    /// Construct a perspective camera with canonical orthographic fallback defaults.
    #[must_use]
    pub fn perspective(fov: f32, aspect: f32, near: f32, far: f32) -> Self {
        Self {
            projection: CameraProjection::Perspective,
            fov,
            aspect,
            orthographic_size: 20.0,
            near,
            far,
        }
    }

    /// Construct an orthographic camera with canonical perspective fallback defaults.
    #[must_use]
    pub fn orthographic(aspect: f32, orthographic_size: f32, near: f32, far: f32) -> Self {
        Self {
            projection: CameraProjection::Orthographic,
            fov: 60.0,
            aspect,
            orthographic_size,
            near,
            far,
        }
    }
}

impl ModelDocument {
    pub fn bind_resolved(&mut self, texture_by_asset: &mut HashMap<AssetId, usize>, id: AssetId) -> TextureBinding {
        TextureBinding::Texture(self.intern_resolved(texture_by_asset, id))
    }

    /// Bind an explicit material-override texture slot if set, returning `None` to fall back to source texture.
    pub fn bind_override_slot(
        &mut self,
        texture_by_asset: &mut HashMap<AssetId, usize>,
        override_id: Option<AssetId>,
    ) -> Option<(Option<TextureBinding>, Option<TextureSampler>)> {
        override_id.map(|id| (Some(self.bind_resolved(texture_by_asset, id)), None))
    }

    /// Bind the stylized texture slots declared by `over` onto `textures`.
    pub fn apply_stylized_overrides(
        &mut self,
        texture_by_asset: &mut HashMap<AssetId, usize>,
        textures: &mut MaterialTextures,
        over: &ResolvedMaterialOverride,
    ) {
        textures.shade = over.shade_texture.map(|id| self.bind_resolved(texture_by_asset, id));
        textures.shade_mask = over
            .shade_mask_texture
            .map(|id| self.bind_resolved(texture_by_asset, id));
        textures.matcap = over.matcap_texture.map(|id| self.bind_resolved(texture_by_asset, id));
        textures.matcap_mask = over
            .matcap_mask_texture
            .map(|id| self.bind_resolved(texture_by_asset, id));
        textures.rim_mask = over.rim_mask_texture.map(|id| self.bind_resolved(texture_by_asset, id));
        textures.outline_mask = over
            .outline_mask_texture
            .map(|id| self.bind_resolved(texture_by_asset, id));
    }

    /// Map each skeleton bone onto its emitted model node index.
    pub fn bind_skeleton_nodes<K: Eq + Hash>(&mut self, bone_index: &HashMap<K, u16>, node_index: &HashMap<K, usize>) {
        let Some(skeleton) = self.skeleton.as_mut() else {
            return;
        };
        skeleton.model_node_indices.resize(skeleton.bone_names.len(), None);
        skeleton.model_node_import_scales.resize(skeleton.bone_names.len(), 1.0);
        for (source_node, &bone) in bone_index {
            let Some(&model_node) = node_index.get(source_node) else {
                continue;
            };
            if let Some(slot) = skeleton.model_node_indices.get_mut(bone as usize) {
                *slot = Some(model_node);
            }
        }
    }

    pub fn intern_resolved(&mut self, texture_by_asset: &mut HashMap<AssetId, usize>, id: AssetId) -> usize {
        if let Some(&index) = texture_by_asset.get(&id) {
            return index;
        }
        let index = self.textures.len();
        self.textures.push(ModelTexture {
            source: TextureSource::Asset { asset_id: id },
            sampler: None,
            color_space: ColorSpace::Srgb,
        });
        texture_by_asset.insert(id, index);
        index
    }

    pub fn push_node(
        &mut self,
        name: String,
        stable_key: String,
        transform: NodePose3D,
        parent: Option<usize>,
        attachment: NodeAttachment,
    ) -> usize {
        let index = self.nodes.len();
        self.nodes.push(ModelNode {
            name,
            stable_key,
            transform,
            parent,
            attachment,
        });
        index
    }
}

#[cfg(test)]
#[path = "tests/frontend_helpers/mod.rs"]
mod tests;
