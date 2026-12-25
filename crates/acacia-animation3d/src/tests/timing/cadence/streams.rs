use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use super::*;
use crate::clip::streaming::SegmentedClip;
use crate::clip_source::{ClipStreamingBudget, ClipStreamingStats};
use acacia_loader::MemoryProvider;

/// Replace the loaded clip `clip` with its `seconds`-long pose segments.
fn segment(server: &AssetServer, clip: AssetId, seconds: f32) -> SegmentedClip {
    let handle = server.get_handle::<AnimationClip3D>(clip).unwrap();
    let baked = handle.get().unwrap().segmented(clip, "", seconds).unwrap();
    assert!(acacia_loader::engine::handle_reload_with(&handle, baked.clip.clone()));
    baked
}

/// Serve `segments` from memory when requested.
fn serve(server: &mut AssetServer, segments: &[BakedClipSegment]) {
    let mut catalog =
        format!("schema = {FIXTURE_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = 'group.bin'\ncompression = 'none'\n");
    let mut provider = MemoryProvider::new();
    let mut offset = 0;
    for segment in segments {
        let size = segment.bytes.len();
        catalog.push_str(&format!(
            "[[entries]]\nasset_id = '{id}'\ntype_name = '{}'\ncontent_group = 1\n\
            offset = {offset}\ncompressed_size = {size}\nuncompressed_size = {size}\n\
            keys = ['project://assets/{id}.acaciadata']\n",
            ClipSegment::TYPE_NAME,
            id = segment.id,
        ));
        provider.insert(segment.id, segment.bytes.clone());
        offset += size;
    }
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    server.add_provider(provider);
}

fn set_budget(app: &mut App, lookahead_seconds: f32, max_prefetch_segments: u32) {
    *app.world.resource_mut::<ClipStreamingBudget>() = ClipStreamingBudget {
        lookahead_seconds,
        max_prefetch_segments,
    };
}

/// Whether anything besides the asset server holds segment `id`.
fn referenced(app: &App, id: AssetId) -> bool {
    app.world
        .resource::<AssetServer>()
        .get_handle::<ClipSegment>(id)
        .is_some_and(|handle| acacia_loader::engine::handle_ref_count(&handle) > 1)
}

/// Referenced segments, those only prefetched, and refused prefetches.
fn stats(app: &App) -> (u32, u32, u32) {
    let stats = *app.world.resource::<ClipStreamingStats>();
    (
        stats.referenced_segments,
        stats.prefetch_segments,
        stats.refused_prefetches,
    )
}

#[test]
fn a_skipped_animator_keeps_its_segments_within_the_current_budget() {
    let ids = SceneIds::new();
    let (mut app, entity) = cadenced(ids, 2);
    let mut server = app.world.resource_mut::<AssetServer>();
    let baked = segment(&server, ids.clip, 0.25);
    serve(&mut server, &baked.segments);
    set_budget(&mut app, 0.6, 256);
    align(&mut app, entity, 4);
    // Sampled at 0.3 in the second segment, travelling into the last two,
    // with the graph's start in the first.
    tick(&mut app, 0.3, FrameExecution::UpdateOnly);
    finish_loads(&app);
    assert_eq!(stats(&app), (4, 3, 0));
    tick(&mut app, 0.04, FrameExecution::UpdateOnly);
    finish_loads(&app);
    close(cursor(&app, entity), 0.3);
    assert_eq!(stats(&app), (4, 3, 0));
    assert!(baked.segments.iter().all(|segment| referenced(&app, segment.id)));
    // A skipped frame admits its nearest travel first under a smaller budget.
    set_budget(&mut app, 0.6, 1);
    for frame in 2..4 {
        tick(&mut app, 0.04, FrameExecution::UpdateOnly);
        finish_loads(&app);
        close(cursor(&app, entity), 0.3);
        assert_eq!(stats(&app), (2, 1, 2), "frame {frame}");
        let held: Vec<bool> = baked
            .segments
            .iter()
            .map(|segment| referenced(&app, segment.id))
            .collect();
        assert_eq!(held, [false, true, true, false], "frame {frame}");
    }
    tick(&mut app, 0.04, FrameExecution::UpdateOnly);
    finish_loads(&app);
    close(cursor(&app, entity), 0.46);
    assert_eq!(stats(&app), (2, 1, 2));
}
