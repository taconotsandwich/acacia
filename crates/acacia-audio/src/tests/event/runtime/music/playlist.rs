use super::*;
use crate::event::music::PlaylistRun;
use crate::event::selection::Random;
use crate::event::{MusicPlaylist, MusicSync, PlaylistItem, SegmentCues, SelectionMode};

#[path = "playlist_control.rs"]
mod control;

const SEGMENT: usize = 4_800;

fn segment(event: &str, loop_count: u32) -> PlaylistItem {
    weighted_segment(event, loop_count, 1.0)
}

fn weighted_segment(event: &str, loop_count: u32, weight: f32) -> PlaylistItem {
    PlaylistItem::Segment {
        event: event.into(),
        loop_count,
        weight,
    }
}

fn group(selection: SelectionMode, children: Vec<PlaylistItem>, loop_count: u32) -> PlaylistItem {
    PlaylistItem::Group {
        selection,
        children,
        loop_count,
        weight: 1.0,
    }
}

fn playlist_of(root: PlaylistItem) -> AudioEventDefinition {
    definition(Instrument::Playlist(MusicPlaylist {
        root,
        stingers: Default::default(),
        child: Default::default(),
    }))
}

/// The first `count` segments the tree plays, fewer if it plays out first.
fn walk(root: &PlaylistItem, seed: u64, count: usize) -> Vec<String> {
    let memory = Harness::new(8).audio.memory();
    let mut run = PlaylistRun::new(root, &memory).unwrap();
    let mut random = Random::new(seed);
    let mut order = Vec::new();
    while order.len() < count && run.cursor.advance(root, &mut random) {
        order.push(run.cursor.segment(root).unwrap().to_owned());
    }
    order
}

fn names(order: &[&str]) -> Vec<String> {
    order.iter().map(|name| (*name).to_owned()).collect()
}

fn define(h: &mut Harness, path: &str, data: AudioEventDefinition) {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(data);
    h.definitions.insert(path.into(), handle);
}

/// A segment event called `name` whose clip's samples name their own frames.
fn ramp_segment(h: &mut Harness, name: &str, frames: usize) -> AudioEventDefinition {
    let clip = format!("{name}.clip");
    ramp(h, &clip, frames);
    let mut data = definition(Instrument::Single { clip });
    data.name = name.into();
    define(h, name, data.clone());
    data
}

fn begin(h: &mut Harness, data: AudioEventDefinition) -> AudioEventId {
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    id
}

fn child_name(h: &Harness, id: AudioEventId) -> Option<String> {
    let child = h.events.child(id).unwrap()?;
    Some(h.events.instance(child)?.definition.name.clone())
}

/// The segments the event plays up to `samples`, or until it ends.
fn played(h: &mut Harness, id: AudioEventId, block: usize, samples: u64) -> Vec<String> {
    let mut order = Vec::new();
    let mut last = None;
    while h.beat.clock_sample() < samples && h.events.state(id) != EventState::Stopped {
        let child = h.events.child(id).unwrap();
        if child.is_some() && child != last {
            order.push(child_name(h, id).unwrap());
            last = child;
        }
        h.render(block);
        h.tick();
    }
    order
}

fn render_for(h: &mut Harness, frames: usize, block: usize) -> Vec<f32> {
    let mut output = Vec::new();
    let mut rendered = 0;
    while rendered < frames {
        let next = block.min(frames - rendered);
        output.extend(h.render(next));
        h.tick();
        rendered += next;
    }
    output
}

/// Each frame of `output` from `first` holds the clip frame the plan says, on
/// the left channel of a stereo mix with one constant gain.
fn assert_frames(output: &[f32], gain: f32, plan: &[(usize, usize, usize)], what: &str) {
    for &(first, start, count) in plan {
        for frame in 0..count {
            let expected = gain * (start + frame) as f32 / SEGMENT as f32;
            let actual = output[(first + frame) * 2];
            assert!(
                (actual - expected).abs() < 1.0e-4,
                "{what}: output frame {} is {actual}, not {expected}",
                first + frame
            );
        }
    }
}

/// The gain of a mix that plays a ramp's frame `SEGMENT / 2` on output frame `at`.
fn gain_at(output: &[f32], at: usize) -> f32 {
    output[at * 2] / 0.5
}

#[test]
fn sequences_follow_their_loop_counts() {
    let root = group(
        SelectionMode::Sequential,
        vec![
            segment("a", 2),
            group(
                SelectionMode::Sequential,
                vec![segment("b", 1), segment("c", 1)],
                2,
            ),
            segment("d", 1),
        ],
        1,
    );
    assert_eq!(
        walk(&root, 7, 100),
        names(&["a", "a", "b", "c", "b", "c", "d"])
    );
    let root = group(
        SelectionMode::Sequential,
        vec![segment("a", 1), segment("b", 1)],
        3,
    );
    assert_eq!(walk(&root, 7, 100), names(&["a", "b", "a", "b", "a", "b"]));
    assert_eq!(walk(&segment("a", 3), 7, 100), names(&["a", "a", "a"]));
}

#[test]
fn a_loop_count_of_zero_repeats_and_keeps_what_follows_waiting() {
    let root = group(
        SelectionMode::Sequential,
        vec![segment("a", 1), segment("b", 0), segment("c", 1)],
        1,
    );
    let order = walk(&root, 7, 1000);
    assert_eq!(order.len(), 1000);
    assert_eq!(order[0], "a");
    assert!(order[1..].iter().all(|name| name == "b"));
    let root = group(
        SelectionMode::Sequential,
        vec![segment("a", 1), segment("b", 1)],
        0,
    );
    let order = walk(&root, 7, 1001);
    assert_eq!(order.len(), 1001);
    assert_eq!(order[1000], "a");
}

#[test]
fn a_shuffled_group_plays_every_child_once_per_pass() {
    let children: Vec<_> = ["a", "b", "c", "d", "e"]
        .into_iter()
        .map(|name| segment(name, 1))
        .collect();
    let root = group(SelectionMode::Shuffle, children, 8);
    let order = walk(&root, 7, 1000);
    assert_eq!(order.len(), 40);
    for pass in order.chunks(5) {
        let mut sorted = pass.to_vec();
        sorted.sort();
        assert_eq!(sorted, names(&["a", "b", "c", "d", "e"]));
    }
    assert!(
        order.chunks(5).any(|pass| pass != &order[..5]),
        "every pass came out in one order"
    );
    let nested = group(
        SelectionMode::Sequential,
        vec![
            group(
                SelectionMode::Shuffle,
                vec![segment("a", 1), segment("b", 1), segment("c", 1)],
                1,
            ),
            group(
                SelectionMode::Sequential,
                vec![group(
                    SelectionMode::Shuffle,
                    vec![segment("d", 1), segment("e", 1)],
                    1,
                )],
                1,
            ),
        ],
        1,
    );
    let order = walk(&nested, 7, 100);
    assert_eq!(order.len(), 5);
    let mut first = order[..3].to_vec();
    first.sort();
    assert_eq!(first, names(&["a", "b", "c"]));
}

#[test]
fn random_groups_pick_by_weight_once_per_pass() {
    let root = group(
        SelectionMode::Random,
        vec![weighted_segment("a", 1, 1.0), weighted_segment("b", 1, 3.0)],
        4000,
    );
    let order = walk(&root, 7, 5000);
    assert_eq!(order.len(), 4000);
    let heavy = order.iter().filter(|name| *name == "b").count() as f32 / 4000.0;
    assert!((heavy - 0.75).abs() < 0.03, "b came up {heavy} of the time");
    let inner = group(
        SelectionMode::Random,
        vec![
            group(
                SelectionMode::Sequential,
                vec![segment("a", 1), segment("b", 1)],
                1,
            ),
            segment("c", 1),
        ],
        200,
    );
    let order = walk(&inner, 7, 1000);
    assert!(order.contains(&"c".to_owned()));
    for (index, name) in order.iter().enumerate() {
        if name == "a" {
            assert_eq!(order[index + 1], "b", "a chosen group plays all of itself");
        }
    }
}

#[test]
fn a_no_repeat_group_never_picks_a_child_twice_running() {
    let root = group(
        SelectionMode::RandomNoRepeat,
        vec![segment("a", 1), segment("b", 1), segment("c", 1)],
        1000,
    );
    let order = walk(&root, 7, 2000);
    assert_eq!(order.len(), 1000);
    assert!(order.windows(2).all(|pair| pair[0] != pair[1]));
    for name in ["a", "b", "c"] {
        assert!(order.iter().any(|picked| picked == name));
    }
    let alone = group(SelectionMode::RandomNoRepeat, vec![segment("a", 1)], 3);
    assert_eq!(walk(&alone, 7, 10), names(&["a", "a", "a"]));
}

fn mixed_tree() -> PlaylistItem {
    group(
        SelectionMode::Sequential,
        vec![
            segment("intro", 1),
            group(
                SelectionMode::Random,
                vec![
                    weighted_segment("a", 1, 1.0),
                    weighted_segment("b", 2, 2.0),
                    group(
                        SelectionMode::Shuffle,
                        vec![segment("c", 1), segment("d", 1)],
                        1,
                    ),
                ],
                6,
            ),
        ],
        0,
    )
}

#[test]
fn a_seed_reproduces_the_order_and_another_seed_changes_it() {
    let tree = mixed_tree();
    assert_eq!(walk(&tree, 7, 300), walk(&tree, 7, 300));
    assert_ne!(walk(&tree, 7, 300), walk(&tree, 8, 300));
}

fn seeded(seed: u64) -> Harness {
    let mut h = Harness::new(1024);
    h.events = AudioEvents::new(&h.audio, 512, seed).unwrap();
    for name in ["intro", "a", "b", "c", "d"] {
        ramp_segment(&mut h, name, 2_400);
    }
    h
}

#[test]
fn the_played_order_follows_the_seed_at_any_block_size() {
    let order = |seed: u64, block: usize| {
        let mut h = seeded(seed);
        let id = begin(&mut h, playlist_of(mixed_tree()));
        played(&mut h, id, block, 10 * 48_000)
    };
    let expected = order(7, 480);
    assert!(expected.len() > 100, "only {} segments", expected.len());
    assert_eq!(
        expected,
        walk(&mixed_tree(), 0x7, expected.len()),
        "the event draws nothing but the order"
    );
    for block in [64, 1024] {
        assert_eq!(order(7, block), expected, "block {block}");
    }
    assert_ne!(order(8, 480), expected);
}

fn ab_sequence() -> PlaylistItem {
    group(
        SelectionMode::Sequential,
        vec![segment("a", 1), segment("b", 1), segment("a", 1)],
        1,
    )
}

#[test]
fn segments_meet_on_their_sample_at_any_block_size() {
    for block in [64, 480, 1024] {
        let mut h = Harness::new(1024);
        ramp_segment(&mut h, "a", SEGMENT);
        ramp_segment(&mut h, "b", SEGMENT);
        let id = begin(&mut h, playlist_of(ab_sequence()));
        let output = render_for(&mut h, 3 * SEGMENT + 960, block);
        let gain = gain_at(&output, SEGMENT / 2);
        assert!(gain > 0.1, "block {block}: silent");
        assert_frames(
            &output,
            gain,
            &[
                (0, 0, SEGMENT),
                (SEGMENT, 0, SEGMENT),
                (2 * SEGMENT, 0, SEGMENT),
            ],
            &format!("block {block}"),
        );
        assert!(
            output[(3 * SEGMENT + 16) * 2..].iter().all(|s| *s == 0.0),
            "block {block}: the event plays on past its last segment"
        );
        assert_eq!(h.events.state(id), EventState::Stopped, "block {block}");
        assert_eq!(h.events.instances.len(), 1, "block {block}");
        assert!(h.events.instance(id).unwrap().error().is_none());
    }
}

#[test]
fn segments_leave_at_their_exit_cue_and_enter_at_their_entry_cue() {
    for block in [64, 480] {
        let mut h = Harness::new(1024);
        let cued = |mut data: AudioEventDefinition, entry: f64, exit: Option<f64>| {
            data.timeline.cues = Some(SegmentCues {
                entry_seconds: entry,
                exit_seconds: exit,
            });
            data
        };
        let a = ramp_segment(&mut h, "a", SEGMENT);
        define(&mut h, "a", cued(a, 0.025, Some(0.075)));
        let b = ramp_segment(&mut h, "b", SEGMENT);
        define(&mut h, "b", cued(b, 0.025, None));
        let root = group(
            SelectionMode::Sequential,
            vec![segment("a", 1), segment("b", 1)],
            1,
        );
        begin(&mut h, playlist_of(root));
        let output = render_for(&mut h, 2 * SEGMENT, block);
        let gain = output[1200 * 2] / (2400.0 / SEGMENT as f32);
        // `a` enters 1200 frames in and leaves 2400 frames later.
        assert_frames(
            &output,
            gain,
            &[(0, 1200, 2400), (2400, 1200, SEGMENT - 1200)],
            &format!("block {block}"),
        );
    }
}

#[test]
fn a_looped_segment_replays_gapless_under_its_own_instance_limit() {
    for block in [64, 480] {
        let mut h = Harness::new(1024);
        let mut a = ramp_segment(&mut h, "a", SEGMENT);
        a.max_instances = 1;
        a.stealing = StealingMode::None;
        define(&mut h, "a", a);
        let id = begin(&mut h, playlist_of(segment("a", 3)));
        let output = render_for(&mut h, 3 * SEGMENT + 960, block);
        let gain = gain_at(&output, SEGMENT / 2);
        assert_frames(
            &output,
            gain,
            &[
                (0, 0, SEGMENT),
                (SEGMENT, 0, SEGMENT),
                (2 * SEGMENT, 0, SEGMENT),
            ],
            &format!("block {block}"),
        );
        assert!(h.events.instance(id).unwrap().error().is_none());
        assert_eq!(h.events.state(id), EventState::Stopped);
    }
}

#[test]
fn a_segment_loop_region_ends_a_pass_of_the_playlist() {
    let mut h = Harness::new(1024);
    let mut a = ramp_segment(&mut h, "a", SEGMENT);
    a.timeline.loop_region = Some(Region {
        name: "loop".into(),
        start: 0.0,
        end: 0.05,
    });
    define(&mut h, "a", a);
    ramp_segment(&mut h, "b", SEGMENT);
    let root = group(
        SelectionMode::Sequential,
        vec![segment("a", 2), segment("b", 1)],
        1,
    );
    begin(&mut h, playlist_of(root));
    let output = render_for(&mut h, 3 * 2400 + 480, 480);
    // Frame 1200 of a 4800 frame ramp holds a quarter.
    let gain = output[1200 * 2] * 4.0;
    assert_frames(
        &output,
        gain,
        &[(0, 0, 2400), (2400, 0, 2400), (4800, 0, 2400)],
        "loop passes",
    );
}

/// The worst allocation count of any tick that neither starts nor hands over.
fn worst_quiet_tick(h: &mut Harness, id: AudioEventId, block: usize, samples: u64) -> u64 {
    let mut worst = 0;
    let mut settled = 0;
    while h.beat.clock_sample() < samples {
        h.render(block);
        let before = (h.events.next_id, h.events.child(id).unwrap());
        let measured = crate::test_allocation::measure_memory_operations(|| h.tick());
        let quiet = before == (h.events.next_id, h.events.child(id).unwrap());
        settled = if quiet { settled + 1 } else { 0 };
        // The tick after a hop may resolve the next segment.
        if settled > 1 {
            worst = worst.max(measured.allocations);
        }
    }
    worst
}

/// What a tick costs with no event at all: the shared beat clock allocates when
/// it moves and again when it crosses a beat.
fn idle_ticks(block: usize, samples: u64) -> u64 {
    let mut h = Harness::new(256);
    let mut worst = 0;
    while h.beat.clock_sample() < samples {
        h.render(block);
        let measured = crate::test_allocation::measure_memory_operations(|| h.tick());
        worst = worst.max(measured.allocations);
    }
    worst
}

#[test]
fn a_playing_playlist_ticks_without_allocating() {
    let block = 480;
    let samples = 14 * 48_000;
    let idle = idle_ticks(block, samples);
    let mut h = Harness::new(1024);
    for name in ["a", "b"] {
        h.clip(&format!("{name}.clip"), 3 * 48_000);
        let mut data = definition(Instrument::Single {
            clip: format!("{name}.clip"),
        });
        data.name = name.into();
        define(&mut h, name, data);
    }
    let root = group(
        SelectionMode::Shuffle,
        vec![segment("a", 1), segment("b", 1)],
        0,
    );
    let id = begin(&mut h, playlist_of(root));
    for _ in 0..4 {
        h.render(block);
        h.tick();
    }
    let worst = worst_quiet_tick(&mut h, id, block, samples);
    assert!(
        worst <= idle,
        "a tick made {worst} allocations, idle {idle}"
    );
}

#[test]
fn an_endless_playlist_stays_flat_and_keeps_its_memory() {
    let block = 480;
    let mut h = Harness::new(1024);
    ramp_segment(&mut h, "a", SEGMENT);
    ramp_segment(&mut h, "b", SEGMENT);
    let root = group(
        SelectionMode::Sequential,
        vec![segment("a", 1), segment("b", 1)],
        0,
    );
    let id = begin(&mut h, playlist_of(root));
    let memory = h.audio.memory();
    render_for(&mut h, 8 * SEGMENT, block);
    let instances = h.events.instances.len();
    let reserved = memory.usage(None).reserved_bytes;
    assert!(instances <= 4, "{instances} instances");
    for pass in 0..100 {
        render_for(&mut h, 2 * SEGMENT, block);
        assert_eq!(h.events.instances.len(), instances, "pass {pass}");
        assert_eq!(
            memory.usage(None).reserved_bytes,
            reserved,
            "pass {pass}: reservations grew"
        );
    }
    assert_eq!(h.events.state(id), EventState::Playing);
    h.events.stop(id, Fade::NONE).unwrap();
    for _ in 0..4 {
        h.tick();
        h.render(block);
    }
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.events.instances.len(), 1);
}
