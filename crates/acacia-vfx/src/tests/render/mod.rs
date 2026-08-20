#[cfg(test)]
mod tests {
    use super::*;
    use acacia_render3d::Projection;
    use glam::Quat;

    fn test_camera() -> Camera3D {
        Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: 1.0,
                near: 0.1,
                far: 100.0,
            },
            ..Default::default()
        }
    }

    #[test]
    fn view_uniform_layout_matches_shader() {
        // 4x4 mat (64) + right (16) + up (16) + params (16).
        assert_eq!(std::mem::size_of::<VfxViewUniform>(), 112);
        assert_eq!(std::mem::align_of::<VfxViewUniform>() % 4, 0);
    }

    #[test]
    fn build_view_uniform_identity_camera_basis() {
        // Identity transform: right = +X, up = +Y.
        let cam = test_camera();
        let xf = GlobalTransform3D::identity();
        let u = build_view_uniform(&cam, &xf, 0.0);
        assert!((u.camera_right[0] - 1.0).abs() < 1e-5);
        assert!(u.camera_right[1].abs() < 1e-5);
        assert!(u.camera_up[1] - 1.0 < 1e-5);
        assert!(u.camera_up[0].abs() < 1e-5);
    }

    #[test]
    fn build_view_uniform_rotated_camera_basis() {
        // Rotate the camera 90 deg about +Y: world right (+X) maps to -Z.
        let cam = test_camera();
        let xf = GlobalTransform3D {
            position: Vec3::ZERO,
            rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            scale: Vec3::ONE,
        };
        let u = build_view_uniform(&cam, &xf, 0.0);
        // right = rot * X = (0, 0, -1).
        assert!(u.camera_right[0].abs() < 1e-5, "right.x");
        assert!((u.camera_right[2] + 1.0).abs() < 1e-5, "right.z");
        // up unchanged (still +Y).
        assert!((u.camera_up[1] - 1.0).abs() < 1e-5, "up.y");
    }

    #[test]
    fn build_view_uniform_passes_stretch_param() {
        let cam = test_camera();
        let xf = GlobalTransform3D::identity();
        let u = build_view_uniform(&cam, &xf, 2.5);
        assert_eq!(u.params[0], 2.5);
        // Negative clamps to 0.
        let u2 = build_view_uniform(&cam, &xf, -1.0);
        assert_eq!(u2.params[0], 0.0);
    }

    #[test]
    fn stretch_only_for_stretched_billboard() {
        assert_eq!(stretch_for_mode(RenderMode::Billboard), 0.0);
        assert!(stretch_for_mode(RenderMode::StretchedBillboard) > 0.0);
        // Mesh/Trail build their own geometry, so the quad stretch is unused.
        assert_eq!(stretch_for_mode(RenderMode::Mesh), 0.0);
        assert_eq!(stretch_for_mode(RenderMode::Trail), 0.0);
    }

    #[test]
    fn sort_back_to_front_orders_farthest_first() {
        let cam = Vec3::new(0.0, 0.0, 0.0);
        let mut instances = vec![
            ParticleInstance3D {
                position: [0.0, 0.0, -1.0],
                size: 1.0,
                color: 0,
                rotation: 0.0,
                uv_rect: instance::FULL_UV_RECT,
            },
            ParticleInstance3D {
                position: [0.0, 0.0, -10.0],
                size: 1.0,
                color: 0,
                rotation: 0.0,
                uv_rect: instance::FULL_UV_RECT,
            },
            ParticleInstance3D {
                position: [0.0, 0.0, -5.0],
                size: 1.0,
                color: 0,
                rotation: 0.0,
                uv_rect: instance::FULL_UV_RECT,
            },
        ];
        sort_back_to_front(&mut instances, cam);
        // Farthest (z = -10) first, nearest (z = -1) last.
        assert_eq!(instances[0].position[2], -10.0);
        assert_eq!(instances[1].position[2], -5.0);
        assert_eq!(instances[2].position[2], -1.0);
    }

    #[test]
    fn sort_back_to_front_handles_empty_and_single() {
        let cam = Vec3::ZERO;
        let mut empty: Vec<ParticleInstance3D> = Vec::new();
        sort_back_to_front(&mut empty, cam);
        assert!(empty.is_empty());

        let mut one = vec![ParticleInstance3D {
            position: [1.0, 2.0, 3.0],
            size: 1.0,
            color: 0,
            rotation: 0.0,
            uv_rect: instance::FULL_UV_RECT,
        }];
        sort_back_to_front(&mut one, cam);
        assert_eq!(one.len(), 1);
    }

    #[test]
    fn sort_back_to_front_is_nan_safe_and_deterministic() {
        // A particle whose position is NaN yields a NaN squared distance. With
        // the old `partial_cmp(...).unwrap_or(Equal)` comparator the order is
        // non-total and can scramble (or panic on some std sorts); with
        // `total_cmp` it is well-defined. This must not panic, must keep every
        // element, and the finite elements must retain their back-to-front
        // (farthest-first) order relative to each other.
        let cam = Vec3::ZERO;
        let make = |z: f32| ParticleInstance3D {
            position: [0.0, 0.0, z],
            size: 1.0,
            color: 0,
            rotation: 0.0,
            uv_rect: instance::FULL_UV_RECT,
        };
        let mut instances = vec![make(-1.0), make(f32::NAN), make(-10.0), make(-5.0)];
        sort_back_to_front(&mut instances, cam);
        assert_eq!(instances.len(), 4, "no elements dropped");

        // The finite distances, in the order they ended up, must be descending
        // (farthest first). NaN sorts to one end under total_cmp; filter it out
        // and check the remaining finite ones are monotonically non-increasing.
        let finite_d2: Vec<f32> = instances
            .iter()
            .map(|i| dist2(i.position, cam))
            .filter(|d| d.is_finite())
            .collect();
        assert_eq!(finite_d2, vec![100.0, 25.0, 1.0], "finite order preserved");
    }

    #[test]
    fn sheet_grid_extracts_from_modifier() {
        use crate::curve::Curve;
        use glam::UVec2;
        let mut effect = ParticleEffect::default();
        effect
            .modifiers
            .push(crate::effect::ModifierDesc::TextureSheetAnimation {
                grid: UVec2::new(4, 2),
                frame_curve: Curve::constant(0.0),
                cycles: 1,
            });
        assert_eq!(sheet_grid(&effect), Some((4, 2)));
    }

    #[test]
    fn sheet_grid_none_without_modifier() {
        let effect = ParticleEffect::default();
        assert_eq!(sheet_grid(&effect), None);
    }

    #[test]
    fn lazy_init_no_op_without_gpu() {
        let mut world = World::new();
        prepare_vfx_render_resources_system(&mut world);
        assert!(world.get_resource::<VfxRenderResources>().is_none());
    }

    #[test]
    fn view_uniform_no_op_without_gpu_or_resources() {
        let mut world = World::new();
        prepare_vfx_view_uniform_system(&mut world);
        assert!(world.get_resource::<VfxViewBuffer>().is_none());
    }

    #[test]
    fn instances_system_no_op_without_resources() {
        let mut world = World::new();
        // No VfxRenderResources, no GpuDevice: must not panic.
        prepare_vfx_instances_system(&mut world);
    }

    #[test]
    fn drained_or_stopped_emitter_draw_count_resets_to_zero() {
        // The crux of the ghost-particle fix: an emitter that had N instances
        // last frame and produces none this frame (stopped or drained to zero
        // particles) must end up with a draw count of 0 so the billboard loop
        // does not replay its stale buffer. `reconciled_draw_count` is the
        // per-emitter decision the prep system applies to each cached entry.
        let drained = EmitterKey::three_d(Entity::new(1, 0));
        let mut existing = HashSet::new();
        existing.insert(drained);
        // Not live this frame (no upload) -> count forced to 0 even though the
        // cached buffer still holds last frame's N instances.
        let live: HashSet<EmitterKey> = HashSet::new();
        assert_eq!(
            reconciled_draw_count(drained, 64, &live),
            0,
            "a stopped/drained emitter must draw nothing"
        );
        // It still exists, so its buffer is retained for cheap reuse.
        assert!(
            keep_cache_entry(drained, &existing),
            "an existing emitter's buffer is retained for reuse"
        );
    }

    #[test]
    fn live_emitter_keeps_its_uploaded_count() {
        // An emitter that uploaded instances this frame keeps its fresh count.
        let live_e = EmitterKey::three_d(Entity::new(2, 0));
        let mut live = HashSet::new();
        live.insert(live_e);
        assert_eq!(reconciled_draw_count(live_e, 32, &live), 32);
    }

    #[test]
    fn despawned_emitter_cache_entry_is_dropped() {
        // An emitter whose entity despawned / lost its component is no longer
        // in `existing`, so its cache entry is dropped (buffer freed, no leak).
        let gone = EmitterKey::three_d(Entity::new(3, 0));
        let existing: HashSet<EmitterKey> = HashSet::new();
        assert!(
            !keep_cache_entry(gone, &existing),
            "a despawned emitter's cache entry must be dropped"
        );
    }

    #[test]
    fn emitter_cache_key_separates_2d_and_3d_components_on_same_entity() {
        let entity = Entity::new(4, 0);
        let key_3d = EmitterKey::three_d(entity);
        let key_2d = EmitterKey::two_d(entity);
        assert_ne!(key_3d, key_2d);

        let mut existing = HashSet::new();
        existing.insert(key_2d);
        assert!(!keep_cache_entry(key_3d, &existing));
        assert!(keep_cache_entry(key_2d, &existing));
    }

    #[test]
    fn instance_prep_scratch_reuses_upload_slots_and_capacity() {
        let key = EmitterKey::three_d(Entity::new(5, 0));
        let mut scratch = VfxInstancePrepScratch::default();

        scratch.begin_frame();
        {
            let upload = scratch.next_upload(key);
            upload.instances.reserve(16);
            upload.instances.push(ParticleInstance3D {
                position: [0.0, 0.0, 0.0],
                size: 1.0,
                color: 0,
                rotation: 0.0,
                uv_rect: instance::FULL_UV_RECT,
            });
            upload.max_particles = 16;
        }
        scratch.existing.insert(key);
        scratch.live.insert(key);
        let capacity = scratch.uploads[0].instances.capacity();

        scratch.begin_frame();
        assert_eq!(scratch.upload_count, 0);
        assert!(scratch.existing.is_empty());
        assert!(scratch.live.is_empty());

        let upload = scratch.next_upload(key);
        assert_eq!(upload.instances.len(), 0);
        assert_eq!(upload.instances.capacity(), capacity);
        assert_eq!(upload.max_particles, 0);
    }

    #[test]
    fn register_vfx_render_systems_installs_instance_prep_scratch() {
        let mut app = App::new();
        register_vfx_render_systems(&mut app);
        assert!(app.world.get_resource::<VfxInstancePrepScratch>().is_some());
        assert!(app.world.get_resource::<VfxParticleTextures>().is_some());
    }

    #[test]
    fn effect_texture_reads_the_authored_asset_id() {
        // The miss this fixes: the loader parses `ParticleEffect::texture` and
        // registers it as an asset dependency, but nothing under `render/` ever
        // read the field back, so no particle texture was ever uploaded or
        // bound and every emitter drew the default 1x1 white. The renderer must
        // now read the id an effect authored — the same shape `sheet_grid`
        // reads the texture-sheet grid the instance builder needs.
        let texture_id = AssetId::new();
        let effect = ParticleEffect {
            texture: Some(texture_id),
            ..Default::default()
        };
        assert_eq!(
            effect_texture(&effect),
            Some(texture_id),
            "an authored particle texture must reach the renderer"
        );
        assert_eq!(effect_texture(&ParticleEffect::default()), None);
    }

    #[test]
    fn effect_texture_treats_a_nil_id_as_no_texture() {
        // A nil id is not an asset to chase through the server; it means the
        // emitter keeps the default white.
        let effect = ParticleEffect {
            texture: Some(AssetId::NIL),
            ..Default::default()
        };
        assert_eq!(effect_texture(&effect), None);
    }

    #[test]
    fn resolve_effect_texture_needs_a_resolved_effect() {
        // A nil effect reference is never chased, and an unresolvable one (no
        // asset server / not loaded) yields no texture rather than panicking:
        // the emitter simply draws the default white this frame.
        let world = World::new();
        assert_eq!(
            resolve_effect_texture(&world, AssetRef::<ParticleEffect>::new(AssetId::NIL)),
            None
        );
        assert_eq!(
            resolve_effect_texture(&world, AssetRef::<ParticleEffect>::new(AssetId::new())),
            None
        );
    }

    #[cfg(feature = "particles3d")]
    #[test]
    fn texture_collection_skips_emitters_with_unresolved_effects() {
        // The upload walk must tolerate an emitter whose effect has not loaded
        // yet (or has no asset server at all) and simply ask for nothing.
        let mut world = World::new();
        world.register_component::<ParticleSystem3D>("ParticleSystem3D");
        let entity = world.spawn();
        world.add_component(
            entity,
            ParticleSystem3D::from_ref(AssetRef::new(AssetId::new())),
        );
        let mut wanted = vec![AssetId::new()];
        collect_authored_texture_ids(&world, &mut wanted);
        assert!(wanted.is_empty(), "collection clears and finds nothing");
    }

    #[test]
    fn authored_texture_selects_its_own_bind_group_over_the_default() {
        // The draw-side half of the miss: the CPU pass bound the default white
        // ONCE for the whole pass, outside the per-emitter loop, so an emitter
        // could never sample its own texture. The per-emitter selection must
        // pick the authored texture's bind group when it is uploaded.
        let authored = AssetId::new();
        let mut built = HashMap::new();
        built.insert(authored, "authored");
        assert_eq!(
            *select_texture_bind_group(Some(authored), &built, &"default"),
            "authored",
            "an emitter with an uploaded texture must bind that texture"
        );
        assert_eq!(
            *select_texture_bind_group(None, &built, &"default"),
            "default",
            "an emitter with no authored texture keeps the 1x1 white"
        );
        assert_eq!(
            *select_texture_bind_group(Some(AssetId::new()), &built, &"default"),
            "default",
            "an authored texture that is still loading falls back to white, \
             so the emitter still draws"
        );
    }

    #[test]
    fn particle_textures_upload_as_srgb() {
        // Particle art is color content: the sample must decode to linear before
        // the shader multiplies it by the (linear) instance tint, exactly like
        // the default white texture does.
        assert_eq!(
            particle_texture_format(ImageFormat::Rgba8),
            acacia_gpu::api::TextureFormat::Rgba8UnormSrgb
        );
        assert_eq!(
            particle_texture_format(ImageFormat::Bc7),
            acacia_gpu::api::TextureFormat::Bc7RgbaUnormSrgb
        );
    }

    #[test]
    fn compressed_particle_texture_mips_round_up_to_block_size() {
        // write_texture rejects a copy that is not a whole number of blocks; the
        // small mips of a BC7 chain are logically smaller than one 4x4 block.
        let extent = block_aligned_extent(ImageFormat::Bc7, 3, 1);
        assert_eq!((extent.width, extent.height), (4, 4));
        let uncompressed = block_aligned_extent(ImageFormat::Rgba8, 3, 1);
        assert_eq!((uncompressed.width, uncompressed.height), (3, 1));
    }

    #[test]
    fn texture_upload_no_op_without_gpu() {
        let mut world = World::new();
        prepare_vfx_particle_textures_system(&mut world);
        assert!(world.get_resource::<VfxParticleTextures>().is_none());
    }

    #[test]
    fn feature_ids_and_slots() {
        let f = VfxBillboardFeature::new();
        assert_eq!(f.id(), "acacia::vfx_billboard");
        assert!(f
            .produces()
            .contains(&PipelineSlot::Color(VFX_COLOR_TARGET.to_string())));
        assert!(f
            .requires()
            .contains(&PipelineSlot::Depth(VFX_DEPTH_TARGET.to_string())));
    }

    #[test]
    fn feature_defaults_to_swapchain_target() {
        // The default target is the graph output (swapchain), NOT "hdr": in a
        // pure-2D pipeline nothing composites an "hdr" texture to the screen,
        // so the billboard pass must write the presentable target like the
        // sprite/tilemap passes or particles are never visible.
        let f = VfxBillboardFeature::new();
        assert_eq!(f.target(), acacia_render::FRAME_TARGET_GRAPH_OUTPUT);
        assert_eq!(VFX_COLOR_TARGET, acacia_render::FRAME_TARGET_GRAPH_OUTPUT);
        assert!(f.produces().contains(&PipelineSlot::Color(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT.to_string()
        )));
    }

    #[test]
    fn feature_with_target_overrides_color_slot() {
        // The 3D/HDR path opts into the material tonemap chain via with_target.
        let f = VfxBillboardFeature::with_target(VFX_HDR_COLOR_TARGET);
        assert_eq!(f.target(), "hdr");
        assert!(f
            .produces()
            .contains(&PipelineSlot::Color(VFX_HDR_COLOR_TARGET.to_string())));
        // Depth requirement is unchanged regardless of color target.
        assert!(f
            .requires()
            .contains(&PipelineSlot::Depth(VFX_DEPTH_TARGET.to_string())));
    }

    #[test]
    fn billboard_target_resource_defaults_to_swapchain() {
        assert_eq!(
            VfxBillboardTarget::default().target,
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT
        );
        assert_eq!(VfxBillboardTarget::new("hdr").target, "hdr");
    }

    #[test]
    fn billboard_color_format_follows_target() {
        // Headless world (no FrameTarget): swapchain target falls back to the
        // settings hdr_format; an explicit offscreen target also uses hdr_format.
        let world = World::new();
        let settings = RenderTargetSettings::default();
        assert_eq!(
            billboard_color_format(&world, acacia_render::FRAME_TARGET_GRAPH_OUTPUT),
            settings.hdr_format,
            "no FrameTarget -> fall back to hdr_format for the swapchain target"
        );
        assert_eq!(
            billboard_color_format(&world, VFX_HDR_COLOR_TARGET),
            settings.hdr_format,
            "an offscreen HDR target uses hdr_format"
        );
    }

    #[test]
    fn active_camera_picks_highest_priority() {
        let mut world = World::new();
        world.register_component::<Camera3D>("Camera3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");

        let low = world.spawn();
        world.add_component(
            low,
            Camera3D {
                priority: 0,
                ..test_camera()
            },
        );
        world.add_component(low, GlobalTransform3D::identity());

        let high = world.spawn();
        world.add_component(
            high,
            Camera3D {
                priority: 10,
                ..test_camera()
            },
        );
        world.add_component(high, GlobalTransform3D::identity());

        let (cam, _) = active_camera(&world).expect("a camera");
        assert_eq!(cam.priority, 10);
    }

    #[test]
    fn active_camera_skips_disabled() {
        let mut world = World::new();
        world.register_component::<Camera3D>("Camera3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        let e = world.spawn();
        world.add_component(
            e,
            Camera3D {
                enabled: false,
                ..test_camera()
            },
        );
        world.add_component(e, GlobalTransform3D::identity());
        assert!(active_camera(&world).is_none());
    }
}
