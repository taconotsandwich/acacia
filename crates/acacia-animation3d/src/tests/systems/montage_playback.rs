struct MontageScene {
    skeleton: Arc<Skeleton3D>,
    graph: AnimationGraph3D,
    server: AssetServer,
    attack_id: AssetId,
    block_id: AssetId,
    attack: Montage3D,
    block: Montage3D,
}

fn one_section_montage(clip: AssetId, blend_in: f32, blend_out: f32) -> Montage3D {
    Montage3D {
        slot: "UpperBody".to_string(),
        sections: vec![MontageSection3D {
            name: "Only".to_string(),
            clip: clip.into(),
            clip_start: 0.0,
            clip_end: 1.0,
            next_section: None,
            speed: 1.0,
            tags: Vec::new(),
        }],
        duration: 1.0,
        blend_in: BlendParams {
            duration: blend_in,
            curve: Ease::Linear,
        },
        blend_out: BlendParams {
            duration: blend_out,
            curve: Ease::Linear,
        },
        blend_out_trigger: 0.0,
        root_motion: false,
        interruption: Default::default(),
    }
}

/// Attack reaches x = 4 after one second and block x = -4; the graph itself
/// shows the rest pose at x = 0 under them.
fn montage_scene(blend_in: f32, blend_out: f32) -> MontageScene {
    let (attack_clip, block_clip) = (AssetId::new(), AssetId::new());
    let (attack_id, block_id) = (AssetId::new(), AssetId::new());
    let attack = one_section_montage(attack_clip, blend_in, blend_out);
    let block = one_section_montage(block_clip, blend_in, blend_out);
    let mut server = AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    server.register_loader(Montage3DLoader);
    add_asset_catalog(
        &mut server,
        &[
            (
                "project://assets/clips/attack.acaciadata",
                attack_clip,
                "acacia.animation3d.animationclip3d",
            ),
            (
                "project://assets/clips/block.acaciadata",
                block_clip,
                "acacia.animation3d.animationclip3d",
            ),
            (
                "project://assets/montages/attack.acaciadata",
                attack_id,
                "acacia.animation3d.montage",
            ),
            (
                "project://assets/montages/block.acaciadata",
                block_id,
                "acacia.animation3d.montage",
            ),
        ],
    );
    for (id, x) in [(attack_clip, 4.0), (block_clip, -4.0)] {
        let bytes = crate::asset_codec::encode(&make_translation_clip(AssetId::NIL, x)).unwrap();
        server.load_from_bytes::<AnimationClip3D>(id, &bytes);
    }
    for (id, montage) in [(attack_id, &attack), (block_id, &block)] {
        let bytes = crate::asset_codec::encode(montage).unwrap();
        server.load_from_bytes::<Montage3D>(id, &bytes);
    }
    server.process_dependencies();
    MontageScene {
        skeleton: Arc::new(make_test_skeleton(1)),
        graph: AnimationGraph3D {
            skeleton_id: AssetId::NIL,
            nodes: vec![
                GraphNode::RestPose { out: 0 },
                GraphNode::MontageSlot {
                    slot_name: "UpperBody".to_string(),
                    source: 0,
                    out: 1,
                    mask: None,
                },
                GraphNode::Output { input: 1 },
            ],
            parameter_layout: ParameterLayout::default(),
            clip_references: vec![attack_clip, block_clip],
            max_concurrent_poses: 2,
            state_size: 0,
            state_metadata: Vec::new(),
        },
        server,
        attack_id,
        block_id,
        attack,
        block,
    }
}

impl MontageScene {
    fn animator(&self) -> Animator3D {
        Animator3D::new(AssetId::NIL, 0, &self.graph.parameter_layout)
    }

    fn play_attack(&self, animator: &mut Animator3D) -> acacia_core::playback::PlaybackHandle {
        animator.play_loaded_montage(
            &self.attack,
            self.attack_id,
            crate::montage::MontagePlayOptions::new(acacia_animation_core::SlotReplacement::BlendOut),
        )
    }

    fn evaluate(
        &self,
        animator: &mut Animator3D,
        scratch: &mut AnimationEntityEvaluationScratch,
        dt: f32,
    ) -> f32 {
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        evaluate_single_entity_with_runtime(
            &self.skeleton,
            &self.graph,
            animator,
            AnimationEvalTargets {
                pose_output: &mut pose_output,
                skinning: &mut skinning,
                root_motion: None,
                morph_weights: None,
            },
            AnimationEvalOptions {
                dt,
                asset_server: Some(&self.server),
            },
            Entity::new(0, 1),
            AnimationRuntimeInputs {
                skeleton_id: self.graph.skeleton_id,
                physics_world: None,
                entity_global: None,
                tag_events: None,
            engine_events: None,
                motion_match_lod_level: 0,
                motion_match_lod_config: None,
                motion_match_async_queries: None,
                scratch,
                prefetch: None,
                debug: None,
            },
        );
        pose_output.local_transforms[0].translation.x
    }
}

#[test]
fn an_outgoing_montage_stays_in_the_pose_under_its_replacement() {
    let scene = montage_scene(0.0, 1.0);
    let mut animator = scene.animator();
    let mut scratch = AnimationEntityEvaluationScratch::default();
    let attack = scene.play_attack(&mut animator);
    assert!((scene.evaluate(&mut animator, &mut scratch, 0.25) - 1.0).abs() < 1e-4);

    let block = animator.play_loaded_montage(
        &scene.block,
        scene.block_id,
        crate::montage::MontagePlayOptions::new(acacia_animation_core::SlotReplacement::BlendOut),
    );
    // Attack fades at weight 0.75; block at t = 0.25 (x = -1) holds full
    // weight above it.
    assert!((scene.evaluate(&mut animator, &mut scratch, 0.25) + 1.0).abs() < 1e-4);
    assert_eq!(animator.outgoing_montages().len(), 1);
    assert_eq!(
        animator.query_playback(attack).contribution,
        acacia_core::playback::PlaybackContribution::Outgoing
    );

    animator.stop_playback(block, acacia_core::playback::PlaybackStop::Immediate);
    // Only the fade is left: attack at t = 0.75 (x = 3) at weight 0.5.
    assert!((scene.evaluate(&mut animator, &mut scratch, 0.25) - 1.5).abs() < 1e-4);
}

#[test]
fn a_cancelled_montage_keeps_contributing_until_its_fade_ends() {
    let scene = montage_scene(0.0, 0.5);
    let mut animator = scene.animator();
    let mut scratch = AnimationEntityEvaluationScratch::default();
    let handle = scene.play_attack(&mut animator);
    scene.evaluate(&mut animator, &mut scratch, 0.25);

    animator.stop_playback(handle, acacia_core::playback::PlaybackStop::BlendOut);
    // t = 0.5 is x = 2 at half weight.
    assert!((scene.evaluate(&mut animator, &mut scratch, 0.25) - 1.0).abs() < 1e-4);
    assert_eq!(scene.evaluate(&mut animator, &mut scratch, 0.25), 0.0);
    assert_eq!(
        animator.query_playback(handle),
        acacia_core::playback::PlaybackStatus {
            result: acacia_core::playback::PlaybackResult::Cancelled,
            contribution: acacia_core::playback::PlaybackContribution::None,
        }
    );
}

#[test]
fn stopping_on_a_settled_animator_evaluates_once_more_to_remove_the_pose() {
    let scene = montage_scene(0.0, 0.0);
    let mut animator = scene.animator();
    let mut scratch = AnimationEntityEvaluationScratch::default();
    let handle = scene.play_attack(&mut animator);
    scene.evaluate(&mut animator, &mut scratch, 0.25);
    assert!(scratch.needs_evaluation(&scene.skeleton, &scene.graph, &animator));

    animator.stop_playback(handle, acacia_core::playback::PlaybackStop::Immediate);
    scratch.settled = true;
    assert!(scratch.needs_evaluation(&scene.skeleton, &scene.graph, &animator));
    assert_eq!(scene.evaluate(&mut animator, &mut scratch, 0.25), 0.0);
    scratch.settled = true;
    assert!(!scratch.needs_evaluation(&scene.skeleton, &scene.graph, &animator));
}

#[test]
fn a_fade_keeps_a_settled_animator_evaluating() {
    let scene = montage_scene(0.0, 1.0);
    let mut animator = scene.animator();
    let mut scratch = AnimationEntityEvaluationScratch::default();
    let handle = scene.play_attack(&mut animator);
    animator.stop_playback(handle, acacia_core::playback::PlaybackStop::BlendOut);
    scene.evaluate(&mut animator, &mut scratch, 0.25);
    scratch.settled = true;
    assert!(scratch.needs_evaluation(&scene.skeleton, &scene.graph, &animator));
}

#[test]
fn a_failed_montage_asset_ends_its_playback_as_target_lost() {
    let scene = montage_scene(0.0, 0.0);
    let mut animator = scene.animator();
    let mut scratch = AnimationEntityEvaluationScratch::default();
    let handle = animator.play_loaded_montage(
        &scene.attack,
        AssetId::new(),
        crate::montage::MontagePlayOptions::new(acacia_animation_core::SlotReplacement::Reject),
    );
    scene.evaluate(&mut animator, &mut scratch, 0.25);
    assert_eq!(
        animator.query_playback(handle).result,
        acacia_core::playback::PlaybackResult::TargetLost
    );
    assert!(animator.montage_instances().is_empty());
}
