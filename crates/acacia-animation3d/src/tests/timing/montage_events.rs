//! Events authored on montage sections fire through the same tag stream as clip
//! tags while the montage covers them.

use super::*;
use crate::montage::{
    BlendCurve, BlendParams, Montage, MontagePlayOptions, MontageSection, SlotReplacement,
};
use crate::tags::TagEventType;

fn tag(name: &str, start_time: f32, end_time: f32) -> AnimationTag {
    AnimationTag {
        name: name.into(),
        start_time,
        end_time,
        payload: TagPayload::None,
    }
}

fn section(
    name: &str,
    start: f32,
    end: f32,
    next: Option<&str>,
    tags: Vec<AnimationTag>,
) -> (String, f32, f32, Option<String>, Vec<AnimationTag>) {
    (name.into(), start, end, next.map(Into::into), tags)
}

type SectionSpec = (String, f32, f32, Option<String>, Vec<AnimationTag>);

/// An app whose animator plays a montage over the scene's clip at `speed`.
fn playing(sections: Vec<SectionSpec>, speed: f32) -> (App, Entity) {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let instant = BlendParams {
        duration: 0.0,
        curve: BlendCurve::Linear,
    };
    let montage = Montage {
        slot: "upper".into(),
        sections: sections
            .into_iter()
            .map(
                |(name, clip_start, clip_end, next_section, tags)| MontageSection {
                    name,
                    clip: ids.clip.into(),
                    clip_start,
                    clip_end,
                    next_section,
                    speed: 1.0,
                    tags,
                },
            )
            .collect(),
        duration: 1.0,
        blend_in: instant,
        blend_out: instant,
        blend_out_trigger: 0.0,
        root_motion: false,
        interruption: Default::default(),
    };
    let montage_id = AssetId::new();
    crate::test_assets::load(
        app.world.resource_mut::<AssetServer>(),
        montage_id,
        &montage,
    );
    let graph = AnimationGraph {
        skeleton_id: ids.skeleton,
        nodes: vec![
            GraphNode::RestPose { out: 0 },
            GraphNode::MontageSlot {
                slot_name: "upper".into(),
                source: 0,
                out: 1,
                mask: None,
            },
            GraphNode::Output { input: 1 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![ids.clip],
        max_concurrent_poses: 2,
        state_size: 0,
        state_metadata: Vec::new(),
    };
    let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
    animator.set_graph_handle(loaded_as(ids.graph, graph));
    animator.play_montage(
        &montage,
        montage_id,
        MontagePlayOptions {
            speed,
            ..MontagePlayOptions::new(SlotReplacement::BlendOut)
        },
    );
    (app, entity)
}

/// The section events one update fired, without the scene clip's own tags.
fn update(app: &mut App, dt: f32) -> Vec<(String, TagEventType)> {
    tick(app, dt, FrameExecution::UpdateOnly);
    app.world.swap_events();
    app.world
        .read_events::<AnimationTagEvent>()
        .map(|events| events.to_vec())
        .unwrap_or_default()
        .into_iter()
        .filter(|event| event.tag_name.starts_with("section."))
        .map(|event| (event.tag_name, event.event_type))
        .collect()
}

fn fired(name: &str) -> Vec<(String, TagEventType)> {
    vec![
        (name.into(), TagEventType::Enter),
        (name.into(), TagEventType::Exit),
    ]
}

#[test]
fn events_count_from_their_section_and_fire_as_the_cursor_covers_them() {
    let (mut app, _) = playing(
        vec![
            section(
                "first",
                0.0,
                0.5,
                Some("second"),
                vec![
                    tag("section.window", 0.1, 0.3),
                    tag("section.mark", 0.25, 0.25),
                    tag("section.late", 0.45, 0.45),
                ],
            ),
            section(
                "second",
                0.5,
                1.0,
                None,
                vec![tag("section.strike", 0.25, 0.25)],
            ),
        ],
        1.0,
    );
    assert_eq!(
        update(&mut app, 0.2),
        vec![("section.window".to_string(), TagEventType::Enter)]
    );
    let mut covered = fired("section.mark");
    covered.push(("section.window".to_string(), TagEventType::Exit));
    assert_eq!(update(&mut app, 0.2), covered);
    // The update that follows the link still owes the end of the first section.
    assert_eq!(update(&mut app, 0.2), fired("section.late"));
    assert!(update(&mut app, 0.2).is_empty());
    // Clip time 0.75 is 0.25 into the second section.
    assert_eq!(update(&mut app, 0.1), fired("section.strike"));
}

#[test]
fn a_section_linked_to_itself_fires_its_marker_every_loop() {
    let (mut app, entity) = playing(
        vec![section(
            "loop",
            0.0,
            0.5,
            Some("loop"),
            vec![
                tag("section.mark", 0.25, 0.25),
                tag("section.start", 0.0, 0.0),
            ],
        )],
        1.0,
    );
    let mut marks = 0;
    let mut starts = 0;
    for _ in 0..9 {
        for (name, kind) in update(&mut app, 0.2) {
            if kind == TagEventType::Enter {
                marks += usize::from(name == "section.mark");
                starts += usize::from(name == "section.start");
            }
        }
    }
    // Each loop takes three updates: two to cover the section and the one that
    // follows the link back to its start.
    assert_eq!(marks, 3);
    assert_eq!(starts, 3);
    let animator = app.world.get::<Animator3D>(entity).unwrap();
    assert!(animator.is_montage_active("upper"));
}

#[test]
fn leaving_a_section_backwards_lands_on_none_of_its_ranges() {
    let (mut app, _) = playing(
        vec![
            section(
                "first",
                0.0,
                0.5,
                Some("second"),
                vec![
                    tag("section.edge", 0.0, 0.05),
                    tag("section.mark", 0.25, 0.25),
                ],
            ),
            section("second", 0.5, 1.0, None, Vec::new()),
        ],
        -1.0,
    );
    assert!(update(&mut app, 0.2).is_empty());
    assert_eq!(update(&mut app, 0.2), fired("section.mark"));
    assert!(update(&mut app, 0.2).is_empty());
}
