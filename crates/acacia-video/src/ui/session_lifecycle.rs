use super::{OptionalAudioState, VideoState, VideoSurfaceId};
use acacia_loader::AssetServer;

// Without `audio` the state handle is a unit placeholder that keeps one call
// shape across both builds, so the parameter goes unread there.
#[cfg_attr(not(feature = "audio"), allow(unused_variables))]
pub(super) fn remove_session(
    state: &mut VideoState,
    id: &VideoSurfaceId,
    server: &AssetServer,
    audio_state: OptionalAudioState<'_>,
    transient: &mut std::collections::HashSet<VideoSurfaceId>,
) -> bool {
    let Some(session) = state.sessions.get_mut(id) else {
        transient.remove(id);
        return true;
    };
    #[cfg(feature = "audio")]
    if !crate::audio_route::stop_audio(session, audio_state) {
        return false;
    }

    let was_transient = transient.remove(id);
    let session = state
        .sessions
        .remove(id)
        .expect("the session was borrowed immediately above");
    let asset_id = session.clip().id();
    let release_transient = was_transient
        && !state
            .sessions
            .iter()
            .any(|(other_id, other)| transient.contains(other_id) && other.clip().id() == asset_id);
    drop(session);
    if release_transient {
        server.release(asset_id);
    }
    true
}
