use std::sync::Arc;

use acacia_animation_core::engine::SPRITE_PLAYBACK_INSPECTION_DOMAIN;
use acacia_animation_core::{
    AnimationFade, AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationParameterKind,
    AnimationRestart, AnimationSlotDescriptor, AnimationSlotId, AnimationState, AnimationSync, LoopMode,
    SlotReplacement,
};
use acacia_app::{App, Time};
use acacia_binary::typed_payload;
use acacia_core::playback::{PLAYBACK_HISTORY_PAYLOAD, PlaybackHistoryEntry, PlaybackOwner};
use acacia_core::{Asset, AssetId, Color, NodePose2D, Vector2};
use acacia_inspection::InspectionProvider;
use acacia_loader::{AssetServer, Handle};
use acacia_value::Value;
use glam::Vec2;

use crate::AnimationPlugin2D;
use crate::graph::descriptor::{
    AnimationGraph2DDescriptor, AnimationNode2DDescriptor, AnimationState2DDescriptor, compile_descriptor_2d,
};
use crate::inspection::{
    ANIMATION2D_SKELETAL_INSPECTION_DOMAIN, ANIMATOR2D_INSPECTION_PAYLOAD, Animator2DInspection,
    Animator2DInspectionProvider, SpriteInspectionProvider,
};
use crate::montage::{
    BlendParams2D, Montage2D, Montage2DDescriptor, Montage2DSectionDescriptor, MontageInterruption2D,
    MontagePlayOptions2D, encode_montage_2d,
};
use crate::skeleton::{
    Attachment2D, BoneData2D, BoneInheritMode, BonePose2D, MeshAttachment2D, SKELETON2D_FORMAT_VERSION, Skeleton2D,
    SlotBlendMode, SlotData2D, StoredSkeleton2D, StoredSkin2D, StoredSkinEntry2D, VertexVertices2D,
};
use crate::tracks::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, AnimationClip2D, CurveSegment2D, DeformKey2D, DeformTimeline2D,
    StoredAnimationClip2D, Timeline2D, TrackMixBlend, TrackPlayOptions, encode_animation_clip_2d,
};

fn add_test_catalog_entry(server: &mut AssetServer, asset_id: AssetId, type_name: &str) {
    if server.has_catalog_entry(asset_id) {
        return;
    }
    let schema = acacia_loader::catalog::TOML_CATALOG_SCHEMA;
    let key = format!("project://assets/{asset_id}.acaciadata");
    let toml = format!(
        "schema = {schema}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
         [[entries]]\nasset_id = \"{asset_id}\"\ntype_name = \"{type_name}\"\n\
         content_group = 1\noffset = 0\ncompressed_size = 0\n\
         uncompressed_size = 0\nkeys = [\"{key}\"]\n"
    );
    server.add_catalog(acacia_loader::TomlCatalog::from_toml(&toml).expect("valid test catalog"));
}

fn tick_update(app: &mut App, delta_secs: f32) {
    {
        let mut time = app.world.resource_mut::<Time>();
        acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(delta_secs);
    }
    app.schedule
        .run_frame(&mut app.world, acacia_ecs::FrameExecution::UpdateOnly);
}

#[test]
fn skeletal_inspection_records_tracks_deforms_graph_channels_montages_and_history() {
    let mut app = App::new();
    app.add_resource(AssetServer::new());
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_plugin(AnimationPlugin2D);

    let skeletal_provider = Animator2DInspectionProvider;
    let sprite_provider = SpriteInspectionProvider;
    assert_eq!(skeletal_provider.domain(), ANIMATION2D_SKELETAL_INSPECTION_DOMAIN);
    assert_eq!(sprite_provider.domain(), SPRITE_PLAYBACK_INSPECTION_DOMAIN);
    skeletal_provider.prepare(&mut app);
    sprite_provider.prepare(&mut app);

    let skel_id = AssetId::new();
    let clip_id = AssetId::new();
    let graph_id = AssetId::new();
    let montage_id = AssetId::new();

    let stored_skel = StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "inspect_rig".into(),
        bones: vec![BoneData2D {
            name: "root".into(),
            parent: None,
            length: 10.0,
            setup: BonePose2D::new(NodePose2D::IDENTITY, Vector2::ZERO),
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        }],
        slots: vec![SlotData2D {
            name: "cape".into(),
            bone: 0,
            attachment: Some("cape_mesh".into()),
            color: Color::WHITE,
            dark_color: None,
            blend_mode: SlotBlendMode::Normal,
        }],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".into(),
            skeleton: AssetId::NIL,
            bones: Vec::new(),
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            entries: vec![StoredSkinEntry2D {
                slot: 0,
                name: "cape_mesh".into(),
                attachment: Attachment2D::Mesh(MeshAttachment2D {
                    sprite: AssetId::new(),
                    uvs: vec![Vector2::ZERO, Vector2::UNIT_X, Vector2::UNIT_Y],
                    vertices: VertexVertices2D::Local(vec![
                        Vector2::ZERO,
                        Vector2::new(10.0, 0.0),
                        Vector2::new(0.0, 10.0),
                    ]),
                    indices: vec![0, 1, 2],
                    hull_vertex_count: 3,
                    color: Color::WHITE,
                    parent_mesh: None,
                    deform_inherit: false,
                    sequence_frames: Vec::new(),
                }),
            }],
        },
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        named_skins: Vec::new(),
        named_clips: Vec::new(),
    };

    let stored_clip = StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "flutter".into(),
        skeleton: AssetId::NIL,
        duration: 1.0,
        timelines: vec![Timeline2D::Deform(DeformTimeline2D {
            slot: 0,
            skin: None,
            attachment: "cape_mesh".into(),
            vertex_count: 3,
            keys: vec![
                DeformKey2D {
                    time: 0.0,
                    offset: 0,
                    deltas: vec![Vec2::new(1.0, 0.0)],
                    curve: CurveSegment2D::Linear,
                },
                DeformKey2D {
                    time: 1.0,
                    offset: 0,
                    deltas: vec![Vec2::new(3.0, 0.0)],
                    curve: CurveSegment2D::Linear,
                },
            ],
        })],
        tags: Vec::new(),
        sync_markers: Vec::new(),
    };

    let graph_desc = AnimationGraph2DDescriptor {
        skeleton_id: skel_id,
        parameters: vec![AnimationParameterDescriptor {
            id: AnimationParameterId(1),
            name: "speed_param".into(),
            kind: AnimationParameterKind::Float,
            default_value: Value::Float(1.5),
        }],
        slots: vec![AnimationSlotDescriptor {
            id: AnimationSlotId(1),
            name: "UpperBody".into(),
        }],
        nodes: vec![
            AnimationNode2DDescriptor::Clip {
                id: AnimationNodeId(1),
                clip_id,
                loop_mode: LoopMode::Loop,
                speed: 1.0,
                speed_parameter: None,
            },
            AnimationNode2DDescriptor::Clip {
                id: AnimationNodeId(2),
                clip_id,
                loop_mode: LoopMode::Loop,
                speed: 1.0,
                speed_parameter: None,
            },
            AnimationNode2DDescriptor::PlaybackChannel {
                id: AnimationNodeId(7),
                states: vec![
                    AnimationState2DDescriptor {
                        name: "Idle".into(),
                        pose: AnimationNodeId(1),
                        tags: Vec::new(),
                    },
                    AnimationState2DDescriptor {
                        name: "Run".into(),
                        pose: AnimationNodeId(2),
                        tags: Vec::new(),
                    },
                ],
            },
            AnimationNode2DDescriptor::MontageSlot {
                id: AnimationNodeId(8),
                slot: AnimationSlotId(1),
                source: AnimationNodeId(7),
                mask: None,
            },
        ],
        output: AnimationNodeId(8),
        source_nodes: Vec::new(),
    };
    let graph = Arc::new(compile_descriptor_2d(&graph_desc).expect("compile graph"));
    let expected_rev = graph.revision().expect("graph revision");

    let montage = Montage2DDescriptor {
        slot: "UpperBody".into(),
        blend_in: BlendParams2D::default(),
        blend_out: BlendParams2D::default(),
        blend_out_trigger: 0.0,
        interruption: MontageInterruption2D::default(),
        sections: vec![Montage2DSectionDescriptor {
            name: "Swing".into(),
            clip: clip_id,
            clip_start: 0.0,
            clip_end: 1.0,
            next_section: None,
            speed: 1.0,
            events: Vec::new(),
        }],
    }
    .compile(|_| Some(1.0))
    .expect("compile montage");

    let skel_handle = Handle::from_loaded(
        skel_id,
        Arc::new(Skeleton2D::from_stored(stored_skel).expect("valid skeleton")),
    );
    let (clip_handle, montage_handle) = {
        let mut server = app.world.resource_mut::<AssetServer>();
        add_test_catalog_entry(&mut server, clip_id, AnimationClip2D::TYPE_NAME);
        let clip_h =
            server.load_from_bytes::<AnimationClip2D>(clip_id, &encode_animation_clip_2d(&stored_clip).unwrap());
        server.process_dependencies();
        add_test_catalog_entry(&mut server, montage_id, Montage2D::TYPE_NAME);
        let mont_h = server.load_from_bytes::<Montage2D>(montage_id, &encode_montage_2d(&montage).unwrap());
        server.process_dependencies();
        (clip_h, mont_h)
    };

    let entity = app.world.spawn();
    let entity_uuid = app.world.assign_id(entity);
    let mut anim = crate::skeletal_animator::Animator2D::new(skel_handle);
    anim.set_graph_handle(Handle::from_loaded(graph_id, Arc::clone(&graph)));
    anim.sync_to_graph(&graph);

    let track_handle = anim.issue_playback();
    anim.play_track_owned_as(
        track_handle,
        1,
        clip_handle,
        TrackPlayOptions {
            looped: true,
            mix_blend: TrackMixBlend::Add,
            alpha: 0.75,
            ..TrackPlayOptions::default()
        }
        .to_internal(),
    );
    let param = graph.float("speed_param").unwrap();
    assert!(anim.set_float(&param, 2.25));
    let run_state = AnimationState {
        channel: AnimationNodeId(7),
        index: 1,
        name: "Run".into(),
    };
    let channel_handle = anim
        .play_state(
            &run_state,
            AnimationFade::default(),
            AnimationRestart::Restart,
            AnimationSync::None,
            PlaybackOwner::NONE,
        )
        .expect("play channel state");
    let loaded_m = montage_handle.get().unwrap();
    let mont_pb_handle = anim.play_loaded_montage(
        &loaded_m,
        montage_id,
        MontagePlayOptions2D::new(SlotReplacement::BlendOut),
    );
    app.world.add_component(entity, anim);

    tick_update(&mut app, 0.25);

    // Sprite domain stays completely unaffected (0 sprite animators -> only 1 history record).
    let sprite_records = sprite_provider.capture(&app.world, &[]).expect("sprite capture");
    assert_eq!(sprite_records.len(), 1);
    assert!(sprite_records[0].identity.entity.is_nil());

    // Skeletal domain captures our entity's Animator2DInspection + PlaybackHistory!
    let records = skeletal_provider.capture(&app.world, &[]).expect("skeletal capture");
    assert_eq!(records.len(), 2, "expected 1 entity record + 1 history record");
    let entity_rec = records
        .iter()
        .find(|r| r.identity.entity == entity_uuid)
        .expect("entity inspection record");
    let decoded: Animator2DInspection =
        typed_payload::decode(ANIMATOR2D_INSPECTION_PAYLOAD, &entity_rec.payload).expect("decode Animator2DInspection");

    assert_eq!(decoded.graph, graph_id);
    assert_eq!(decoded.graph_revision, Some(expected_rev));
    assert_eq!(decoded.tracks.len(), 1);
    assert_eq!(decoded.tracks[0].track, 1);
    assert_eq!(decoded.tracks[0].clip, Some(clip_id));
    assert_eq!(decoded.tracks[0].handle, track_handle);
    assert_eq!(decoded.tracks[0].mix_blend, TrackMixBlend::Add);
    assert!((decoded.tracks[0].alpha - 0.75).abs() < 1e-6);
    assert_eq!(decoded.active_deforms.len(), 1);
    assert_eq!(decoded.active_deforms[0].slot, 0);
    assert_eq!(decoded.active_deforms[0].attachment, "cape_mesh");
    assert_eq!(decoded.montages.len(), 1);
    assert_eq!(decoded.montages[0].slot, "UpperBody");
    assert_eq!(decoded.montages[0].handle, mont_pb_handle);
    assert_eq!(decoded.montages[0].montage, montage_id);
    assert_eq!(decoded.channels.len(), 1);
    assert_eq!(decoded.channels[0].channel, 7);
    assert_eq!(decoded.channels[0].state, 1);
    assert_eq!(decoded.channels[0].state_name, "Run");
    assert!(decoded.playbacks.iter().any(|r| r.handle == track_handle));
    assert!(decoded.playbacks.iter().any(|r| r.handle == channel_handle));
    assert!(decoded.playbacks.iter().any(|r| r.handle == mont_pb_handle));
    assert_eq!(decoded.parameters.len(), 1);
    assert_eq!(decoded.parameters[0].name, "speed_param");
    assert_eq!(decoded.parameters[0].kind, AnimationParameterKind::Float);
    assert_eq!(decoded.parameters[0].value, Value::from_f32(2.25));

    let hist_rec = records.iter().find(|r| r.identity.entity.is_nil()).expect("history");
    let history: Vec<PlaybackHistoryEntry> =
        typed_payload::decode(PLAYBACK_HISTORY_PAYLOAD, &hist_rec.payload).expect("decode history");
    assert!(!history.is_empty(), "started playbacks must appear in PlaybackHistory");
}
