use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use super::*;
use crate::clip::streaming::SegmentedClip;
use crate::clip_source::ClipStreamingBudget;
use crate::graph::descriptor::*;
use acacia_animation_core::{AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId};
use acacia_loader::MemoryProvider;

/// Split the loaded clip `source` into `seconds`-long pose segments owned by
/// `owner`. The segmented clip replaces `source` when both are the same asset,
/// and is loaded as a new clip otherwise.
pub(super) fn segment(server: &mut AssetServer, source: AssetId, owner: AssetId, seconds: f32) -> SegmentedClip {
    let handle = server.get_handle::<AnimationClip3D>(source).unwrap();
    let baked = handle.get().unwrap().segmented(owner, "", seconds).unwrap();
    if owner == source {
        assert!(acacia_loader::engine::handle_reload_with(&handle, baked.clip.clone()));
    } else {
        crate::test_assets::load(server, owner, &baked.clip);
    }
    baked
}

/// Serve `segments` from memory when requested. With `waits_for`, each load
/// waits for its dependency pass after decoding. Once per app: the first
/// memory provider answers for every group.
pub(super) fn serve<'a>(
    server: &mut AssetServer,
    segments: impl IntoIterator<Item = &'a BakedClipSegment>,
    waits_for: Option<AssetId>,
) {
    let dependencies = waits_for
        .map(|id| format!("dependencies = ['{id}']\n"))
        .unwrap_or_default();
    let mut catalog =
        format!("schema = {FIXTURE_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = 'group.bin'\ncompression = 'none'\n");
    let mut provider = MemoryProvider::new();
    let mut offset = 0;
    for segment in segments {
        let size = segment.bytes.len();
        catalog.push_str(&format!(
            "[[entries]]\nasset_id = '{id}'\ntype_name = '{}'\ncontent_group = 1\n\
            offset = {offset}\ncompressed_size = {size}\nuncompressed_size = {size}\n\
            {dependencies}keys = ['project://assets/{id}.acaciadata']\n",
            ClipSegment::TYPE_NAME,
            id = segment.id,
        ));
        provider.insert(segment.id, segment.bytes.clone());
        offset += size;
    }
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    server.add_provider(provider);
}

pub(super) fn set_loop_mode(server: &AssetServer, clip: AssetId, mode: LoopMode) {
    let handle = server.get_handle::<AnimationClip3D>(clip).unwrap();
    let mut value = handle.get().unwrap().as_ref().clone();
    value.loop_mode = mode;
    assert!(acacia_loader::engine::handle_reload_with(&handle, value));
}

pub(super) fn set_graph(app: &mut App, entity: Entity, ids: SceneIds, graph: AnimationGraph3D) {
    app.world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .set_graph_handle(loaded_as(ids.graph, graph));
}

/// A playback channel, node 3, on the scene clip with `second` as its other
/// state, and the offset of its current state in the animator state.
pub(super) fn two_states(ids: SceneIds, second: AssetId) -> (AnimationGraph3D, usize) {
    let id = AnimationNodeId;
    let clip = |node, asset: AssetId| AnimationNodeDescriptor::Clip {
        id: id(node),
        clip: asset.into(),
        speed_parameter: None,
    };
    let state = |name: &str, node| AnimationStateDescriptor {
        name: name.into(),
        pose: id(node),
        tags: Vec::new(),
    };
    let graph = compile_descriptor(&AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: ids.skeleton,
        parameters: Vec::new(),
        slots: Vec::new(),
        nodes: vec![
            clip(1, ids.clip),
            clip(2, second),
            AnimationNodeDescriptor::PlaybackChannel {
                id: id(3),
                states: vec![state("first", 1), state("second", 2)],
            },
        ],
        output: id(3),
    })
    .unwrap();
    let offset = graph
        .nodes
        .iter()
        .find_map(|node| match node {
            GraphNode::PlaybackChannel { state_offset, .. } => Some(*state_offset as usize),
            _ => None,
        })
        .unwrap();
    (graph, offset)
}

/// A 1D blend space that samples only the scene clip until its "blend"
/// parameter selects `second`, which then starts from its beginning.
pub(super) fn blend_space(ids: SceneIds, second: AssetId) -> AnimationGraph3D {
    let entry = |position, clip: AssetId| AnimationBlendSpace1DEntry {
        position,
        clip: clip.into(),
    };
    compile_descriptor(&AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: ids.skeleton,
        parameters: vec![AnimationParameterDescriptor::float(
            AnimationParameterId(1),
            "blend",
            0.0,
        )],
        slots: Vec::new(),
        nodes: vec![AnimationNodeDescriptor::BlendSpace1D {
            id: AnimationNodeId(1),
            parameter: AnimationParameterId(1),
            entries: vec![entry(0.0, ids.clip), entry(1.0, second)],
        }],
        output: AnimationNodeId(1),
    })
    .unwrap()
}

pub(super) fn current_state(app: &App, entity: Entity, offset: usize) -> u16 {
    let state = &app.world.get::<Animator3D>(entity).unwrap().graph_instance.state;
    u16::from_le_bytes(state[offset..offset + 2].try_into().unwrap())
}

pub(super) fn set_budget(app: &mut App, lookahead_seconds: f32, max_prefetch_segments: u32) {
    *app.world.resource_mut::<ClipStreamingBudget>() = ClipStreamingBudget {
        lookahead_seconds,
        max_prefetch_segments,
    };
}

pub(super) fn streaming_stats(app: &App) -> ClipStreamingStats {
    *app.world.resource::<ClipStreamingStats>()
}

pub(super) fn segment_handle(app: &App, id: AssetId) -> Option<Handle<ClipSegment>> {
    app.world.resource::<AssetServer>().get_handle::<ClipSegment>(id)
}

/// Whether anything besides the asset server holds segment `id`.
pub(super) fn referenced(app: &App, id: AssetId) -> bool {
    segment_handle(app, id).is_some_and(|handle| acacia_loader::engine::handle_ref_count(&handle) > 1)
}

/// Segments `entity`'s own stream cache holds: those it sampled and those its
/// cursor travels into.
pub(super) fn requests(app: &App, entity: Entity) -> usize {
    app.world.resource::<AnimationEvaluationCache>().entries[&entity]
        .clip_sampling
        .streams
        .active_requests()
}

pub(super) fn waits_for_streaming(logs: &[(tracing::Level, String)]) -> bool {
    logs.iter().any(|(_, message)| message.contains("waits for streaming"))
}

pub(super) fn settled_streaming_stats(app: &mut App) -> ClipStreamingStats {
    let evicted_segments = streaming_stats(app).evicted_segments;
    let mut cache = app.world.resource_mut::<AnimationEvaluationCache>();
    let cache = &mut *cache;
    let [frame, fixed] = &mut cache.prefetch;
    let caches = cache.entries.values().map(|scratch| &scratch.clip_sampling.streams);
    ClipStreamingStats {
        evicted_segments,
        ..frame.census(fixed, caches)
    }
}
