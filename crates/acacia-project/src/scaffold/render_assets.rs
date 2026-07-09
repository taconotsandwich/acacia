use std::path::Path;

use uuid::Uuid;

use super::{templates::*, ProjectError};

pub(super) struct RenderAssetIds {
    pub(super) default_renderer: Uuid,
    forward_plus_renderer: Uuid,
    deferred_renderer: Uuid,
    shadow_feature: Uuid,
    opaque_feature: Uuid,
    forward_plus_feature: Uuid,
    skybox_feature: Uuid,
    tonemap_feature: Uuid,
    ui_overlay_feature: Uuid,
    composite_feature: Uuid,
    gbuffer_feature: Uuid,
    depth_copy_feature: Uuid,
    decal_feature: Uuid,
    ssao_feature: Uuid,
    deferred_lighting_feature: Uuid,
    deferred_skybox_feature: Uuid,
    bloom_feature: Uuid,
    color_grading_feature: Uuid,
    deferred_tonemap_feature: Uuid,
    anti_aliasing_feature: Uuid,
    deferred_composite_feature: Uuid,
}

impl RenderAssetIds {
    pub(super) fn new() -> Self {
        Self {
            default_renderer: Uuid::new_v4(),
            forward_plus_renderer: Uuid::new_v4(),
            deferred_renderer: Uuid::new_v4(),
            shadow_feature: Uuid::new_v4(),
            opaque_feature: Uuid::new_v4(),
            forward_plus_feature: Uuid::new_v4(),
            skybox_feature: Uuid::new_v4(),
            tonemap_feature: Uuid::new_v4(),
            ui_overlay_feature: Uuid::new_v4(),
            composite_feature: Uuid::new_v4(),
            gbuffer_feature: Uuid::new_v4(),
            depth_copy_feature: Uuid::new_v4(),
            decal_feature: Uuid::new_v4(),
            ssao_feature: Uuid::new_v4(),
            deferred_lighting_feature: Uuid::new_v4(),
            deferred_skybox_feature: Uuid::new_v4(),
            bloom_feature: Uuid::new_v4(),
            color_grading_feature: Uuid::new_v4(),
            deferred_tonemap_feature: Uuid::new_v4(),
            anti_aliasing_feature: Uuid::new_v4(),
            deferred_composite_feature: Uuid::new_v4(),
        }
    }

    fn registry_entries(&self) -> Vec<(&'static str, Uuid)> {
        vec![
            (
                "rendering/default_renderer.acaciadata",
                self.default_renderer,
            ),
            (
                "rendering/presets/forward_plus_renderer.acaciadata",
                self.forward_plus_renderer,
            ),
            (
                "rendering/presets/deferred_renderer.acaciadata",
                self.deferred_renderer,
            ),
            (
                "rendering/features/shadow_csm.acaciadata",
                self.shadow_feature,
            ),
            ("rendering/features/opaque.acaciadata", self.opaque_feature),
            (
                "rendering/features/forward_plus_lighting.acaciadata",
                self.forward_plus_feature,
            ),
            ("rendering/features/skybox.acaciadata", self.skybox_feature),
            (
                "rendering/features/tonemap.acaciadata",
                self.tonemap_feature,
            ),
            (
                "rendering/features/ui_overlay.acaciadata",
                self.ui_overlay_feature,
            ),
            (
                "rendering/features/composite.acaciadata",
                self.composite_feature,
            ),
            (
                "rendering/features/deferred_gbuffer.acaciadata",
                self.gbuffer_feature,
            ),
            (
                "rendering/features/deferred_depth_copy.acaciadata",
                self.depth_copy_feature,
            ),
            (
                "rendering/features/deferred_decals.acaciadata",
                self.decal_feature,
            ),
            (
                "rendering/features/deferred_ssao.acaciadata",
                self.ssao_feature,
            ),
            (
                "rendering/features/deferred_lighting.acaciadata",
                self.deferred_lighting_feature,
            ),
            (
                "rendering/features/deferred_skybox.acaciadata",
                self.deferred_skybox_feature,
            ),
            (
                "rendering/features/deferred_bloom.acaciadata",
                self.bloom_feature,
            ),
            (
                "rendering/features/deferred_color_grading.acaciadata",
                self.color_grading_feature,
            ),
            (
                "rendering/features/deferred_tonemap.acaciadata",
                self.deferred_tonemap_feature,
            ),
            (
                "rendering/features/deferred_anti_aliasing.acaciadata",
                self.anti_aliasing_feature,
            ),
            (
                "rendering/features/deferred_composite.acaciadata",
                self.deferred_composite_feature,
            ),
        ]
    }
}

pub(super) fn write_rendering_assets(
    project_dir: &Path,
    ids: &RenderAssetIds,
) -> Result<Vec<(&'static str, Uuid)>, ProjectError> {
    let feature_assets = quoted_ids(&[ids.shadow_feature, ids.ui_overlay_feature]);
    std::fs::write(
        project_dir.join("assets/rendering/default_renderer.acaciadata"),
        DEFAULT_RENDERER.replace("{feature_assets}", &feature_assets),
    )?;

    let forward_plus_feature_assets = quoted_ids(&[
        ids.shadow_feature,
        ids.forward_plus_feature,
        ids.opaque_feature,
        ids.skybox_feature,
        ids.tonemap_feature,
        ids.composite_feature,
    ]);
    std::fs::write(
        project_dir.join("assets/rendering/presets/forward_plus_renderer.acaciadata"),
        SAMPLE_FORWARD_PLUS_RENDERER.replace("{feature_assets}", &forward_plus_feature_assets),
    )?;

    let deferred_feature_assets = quoted_ids(&[
        ids.shadow_feature,
        ids.gbuffer_feature,
        ids.depth_copy_feature,
        ids.decal_feature,
        ids.ssao_feature,
        ids.deferred_lighting_feature,
        ids.deferred_skybox_feature,
        ids.bloom_feature,
        ids.color_grading_feature,
        ids.deferred_tonemap_feature,
        ids.anti_aliasing_feature,
        ids.deferred_composite_feature,
    ]);
    std::fs::write(
        project_dir.join("assets/rendering/presets/deferred_renderer.acaciadata"),
        SAMPLE_DEFERRED_RENDERER.replace("{feature_assets}", &deferred_feature_assets),
    )?;

    for (relative_path, body) in [
        (
            "assets/rendering/features/shadow_csm.acaciadata",
            DEFAULT_SHADOW_FEATURE,
        ),
        (
            "assets/rendering/features/opaque.acaciadata",
            DEFAULT_OPAQUE_FEATURE,
        ),
        (
            "assets/rendering/features/forward_plus_lighting.acaciadata",
            SAMPLE_FORWARD_PLUS_FEATURE,
        ),
        (
            "assets/rendering/features/skybox.acaciadata",
            DEFAULT_SKYBOX_FEATURE,
        ),
        (
            "assets/rendering/features/tonemap.acaciadata",
            DEFAULT_TONEMAP_FEATURE,
        ),
        (
            "assets/rendering/features/ui_overlay.acaciadata",
            DEFAULT_UI_OVERLAY_FEATURE,
        ),
        (
            "assets/rendering/features/composite.acaciadata",
            DEFAULT_COMPOSITE_FEATURE,
        ),
        (
            "assets/rendering/features/deferred_gbuffer.acaciadata",
            SAMPLE_GBUFFER_FEATURE,
        ),
        (
            "assets/rendering/features/deferred_depth_copy.acaciadata",
            SAMPLE_DEPTH_COPY_FEATURE,
        ),
        (
            "assets/rendering/features/deferred_decals.acaciadata",
            SAMPLE_DECAL_FEATURE,
        ),
        (
            "assets/rendering/features/deferred_ssao.acaciadata",
            SAMPLE_SSAO_FEATURE,
        ),
        (
            "assets/rendering/features/deferred_lighting.acaciadata",
            SAMPLE_DEFERRED_LIGHTING_FEATURE,
        ),
        (
            "assets/rendering/features/deferred_skybox.acaciadata",
            SAMPLE_SKYBOX_DEFERRED_FEATURE,
        ),
        (
            "assets/rendering/features/deferred_bloom.acaciadata",
            SAMPLE_BLOOM_FEATURE,
        ),
        (
            "assets/rendering/features/deferred_color_grading.acaciadata",
            SAMPLE_COLOR_GRADING_FEATURE,
        ),
        (
            "assets/rendering/features/deferred_tonemap.acaciadata",
            SAMPLE_TONEMAP_DEFERRED_FEATURE,
        ),
        (
            "assets/rendering/features/deferred_anti_aliasing.acaciadata",
            SAMPLE_ANTI_ALIASING_FEATURE,
        ),
        (
            "assets/rendering/features/deferred_composite.acaciadata",
            SAMPLE_COMPOSITE_DEFERRED_FEATURE,
        ),
    ] {
        std::fs::write(project_dir.join(relative_path), body)?;
    }

    Ok(ids.registry_entries())
}

fn quoted_ids(ids: &[Uuid]) -> String {
    ids.iter()
        .map(|id| format!("\"{id}\""))
        .collect::<Vec<_>>()
        .join(", ")
}
