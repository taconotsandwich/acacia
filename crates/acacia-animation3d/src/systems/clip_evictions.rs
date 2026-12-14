use acacia_ecs::system::param::{EventReader, Res, ResMut};
use acacia_loader::{AssetEvent, AssetServer};

// ---------------------------------------------------------------------------
// Clip segment evictions
// ---------------------------------------------------------------------------

/// Counts the clip segments the loader evicts into
/// [`ClipStreamingStats::evicted_segments`](crate::clip_source::ClipStreamingStats).
/// An unload carries no asset type; the catalog, which keeps an evicted
/// asset's entry, names it.
pub(crate) fn count_clip_segment_evictions(
    events: EventReader<'_, AssetEvent>,
    server: Res<'_, AssetServer>,
    mut stats: ResMut<'_, crate::clip_source::ClipStreamingStats>,
) {
    let segment = <crate::clip::streaming::ClipSegment as acacia_core::Asset>::TYPE_NAME;
    let evicted = events
        .read()
        .iter()
        .filter(|event| match event {
            AssetEvent::Unloaded { id } => server.type_name_for_id(*id).as_deref() == Some(segment),
            _ => false,
        })
        .count();
    if evicted > 0 {
        stats.evicted_segments += evicted as u64;
    }
}
