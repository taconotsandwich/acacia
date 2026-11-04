use super::*;

#[path = "music/jump.rs"]
mod jump;
#[path = "music/playlist.rs"]
mod playlist;
#[path = "music/tempo.rs"]
mod tempo;

/// A clip whose every sample names its own frame, so the output shows the exact
/// frame a jump lands on.
fn ramp(h: &mut Harness, path: &str, frames: usize) {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(AudioClip::buffered(
        (0..frames)
            .map(|frame| frame as f32 / frames as f32)
            .collect::<Vec<_>>()
            .into(),
        48_000,
        1,
        frames as u64,
        frames as f64 / 48_000.0,
    ));
    h.clips.insert(path.into(), handle);
}

/// Render `frames` in blocks, updating events after each one.
fn advance(h: &mut Harness, frames: usize, block: usize) {
    let mut rendered = 0;
    while rendered < frames {
        let next = block.min(frames - rendered);
        h.render(next);
        h.tick();
        rendered += next;
    }
}
