#[cfg(test)]
mod geometry_tests {
    use super::*;

    fn effect_with_mode(mode: RenderMode) -> ParticleEffect {
        ParticleEffect {
            render_mode: mode,
            ..Default::default()
        }
    }

    #[test]
    fn billboard_modes_draw_billboards() {
        assert_eq!(
            emitter_draw_for_mode(RenderMode::Billboard, None),
            EmitterDraw::Billboard
        );
        assert_eq!(
            emitter_draw_for_mode(RenderMode::StretchedBillboard, None),
            EmitterDraw::Billboard
        );
    }

    #[test]
    fn trail_mode_draws_a_ribbon_not_a_billboard() {
        assert_eq!(
            emitter_draw_for_mode(RenderMode::Trail, None),
            EmitterDraw::Trail,
            "Trail must build ribbon geometry, not fall back to billboards"
        );
    }

    #[test]
    fn mesh_mode_instances_the_authored_mesh() {
        let mesh = AssetId::new();
        assert_eq!(
            emitter_draw_for_mode(RenderMode::Mesh, Some(mesh)),
            EmitterDraw::Mesh(mesh),
            "Mesh must instance the authored mesh, not fall back to billboards"
        );
    }

    #[test]
    fn mesh_mode_without_an_authored_mesh_stays_visible() {
        // Nothing to instance: the emitter keeps drawing (billboards) and the
        // prep warns once, rather than silently dropping the authored data.
        assert_eq!(
            emitter_draw_for_mode(RenderMode::Mesh, None),
            EmitterDraw::Billboard
        );
    }

    #[test]
    fn effect_mesh_reads_the_authored_reference() {
        let effect = effect_with_mode(RenderMode::Mesh);
        assert_eq!(
            effect_mesh(&effect),
            None,
            "an effect that authored no mesh must resolve to none"
        );
    }

    #[cfg(feature = "particles3d")]
    #[test]
    fn effect_mesh_ignores_a_nil_reference() {
        let mut effect = effect_with_mode(RenderMode::Mesh);
        let id = AssetId::new();
        effect.mesh = AssetRef::new(id);
        assert_eq!(effect_mesh(&effect), Some(id));
        effect.mesh = AssetRef::nil();
        assert_eq!(effect_mesh(&effect), None);
    }
}
