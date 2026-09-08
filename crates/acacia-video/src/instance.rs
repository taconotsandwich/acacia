//! Surface identity and the resource that holds every live playback.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::Resource;

use crate::audio_settings::VideoAudioSettings;
use crate::decode::budget::DecodeBudget;
use crate::error::{PlaybackError, VideoErrorCategory};
use crate::filesystem::FilesystemSources;
use crate::presentation::VideoPresentation;
use crate::session::PlaybackSession;
use crate::snapshot::VideoSnapshot;

/// Which `<video>` element a playback belongs to, within one canvas.
///
/// An authored `id` survives document edits and hot reloads; a DOM index does
/// not -- insert a sibling above a `<video>` and the index moves under an
/// element nobody touched, so the playback follows the wrong node. Elements
/// carrying an `id` are keyed by it, and position is only the fallback for
/// elements that do not.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum ElementIdentity {
    Authored(Arc<str>),
    Position(u32),
}

/// Opaque identity of one video surface: a canvas entity plus the element.
///
/// The representation is deliberately private. Callers name a surface through
/// the constructors and compare the results; nothing outside this crate should
/// be able to synthesise one from a DOM index it happens to hold.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VideoSurfaceId {
    entity: Entity,
    element: ElementIdentity,
}

impl VideoSurfaceId {
    /// Key by the element's authored `id`. Stable across reorder and reload.
    pub fn authored(entity: Entity, id: &str) -> Self {
        Self {
            entity,
            element: ElementIdentity::Authored(Arc::from(id)),
        }
    }

    /// Key by DOM position, for an element that carries no authored `id`.
    pub fn positional(entity: Entity, dom_index: u32) -> Self {
        Self {
            entity,
            element: ElementIdentity::Position(dom_index),
        }
    }

    /// The canvas the surface lives on.
    pub fn entity(&self) -> Entity {
        self.entity
    }

    /// Whether this identity survives a document edit. `false` means the
    /// element carries no authored `id` and is keyed by its position, so
    /// reordering the document moves the playback with the index.
    pub fn is_stable(&self) -> bool {
        matches!(self.element, ElementIdentity::Authored(_))
    }

    /// The fixed-width value that names this surface outside the engine.
    pub fn token(&self) -> VideoSurfaceToken {
        let mut hash = FNV_OFFSET;
        hash = fnv1a(hash, &self.entity.index().to_le_bytes());
        hash = fnv1a(hash, &self.entity.generation().to_le_bytes());
        match &self.element {
            ElementIdentity::Authored(id) => {
                hash = fnv1a(hash, &[AUTHORED_TAG]);
                hash = fnv1a(hash, id.as_bytes());
            }
            ElementIdentity::Position(index) => {
                hash = fnv1a(hash, &[POSITION_TAG]);
                hash = fnv1a(hash, &index.to_le_bytes());
            }
        }
        VideoSurfaceToken(if hash == 0 { 1 } else { hash })
    }
}

/// The name one video surface answers to outside the engine.
///
/// [`VideoSurfaceId`] holds a string, and the event record that carries a
/// surface across the ABI is fixed-layout, so what crosses is a 64-bit digest
/// of the identity rather than the identity itself. Two surfaces are the same
/// surface exactly when their tokens match, and a token computed on one run
/// matches the same surface on the next, so a game may store one.
///
/// Zero is [`VideoSurfaceToken::NONE`] and never names a surface, so a zeroed
/// record reads as naming none rather than as naming the first one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VideoSurfaceToken(u64);

impl VideoSurfaceToken {
    /// Names no surface.
    pub const NONE: Self = Self(0);

    /// The value as it crosses the ABI.
    pub fn get(self) -> u64 {
        self.0
    }

    /// A token read back from outside the engine.
    ///
    /// No validation, and none is possible: the digest carries no structure to
    /// check against. A value that names nothing simply resolves to no surface,
    /// which is what [`VideoState::surface`] reports.
    pub fn from_raw(value: u64) -> Self {
        Self(value)
    }
}

/// FNV-1a 64, the workspace's stable-identity digest -- see `ui_action_id`.
/// A digest rather than a counter because it has to agree across processes
/// and across runs without anything being written down.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x100_0000_01b3;

/// Tags keep an authored `id` from colliding with the decimal spelling of a
/// position that happens to hash the same way.
const AUTHORED_TAG: u8 = 1;
const POSITION_TAG: u8 = 2;

fn fnv1a(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// All live playback sessions and their drainable lifecycle events.
///
/// Sessions are keyed by the surface that asked for them, which is what the
/// UI presenter has to hand. The key is the map's business rather than the
/// session's: a [`PlaybackSession`] carries no surface identity, so feeding
/// several presenters from one session later is a change to this map and to
/// nothing inside the session.
pub struct VideoState {
    pub sessions: HashMap<VideoSurfaceId, PlaybackSession>,
    /// How much decoding this world may do at once. See
    /// [`crate::decode::budget`].
    budget: Arc<DecodeBudget>,
    pub events: crate::events::VideoEventQueue,
    /// What is known about each surface the document has shown, whether or not
    /// it currently has a session.
    ///
    /// Separate from the session because a source change and a failure both
    /// replace or destroy one: a count kept there would restart at one every
    /// time, and a failure recorded there would vanish in the same frame the
    /// presenter tore the session down. An entry lives exactly as long as the
    /// surface does -- [`Self::forget`] is what ends it -- so this map is
    /// bounded by what the document holds rather than by everything it ever
    /// held.
    surfaces: HashMap<VideoSurfaceId, SurfaceRecord>,
    /// Which filesystem paths a `<video>` in this world may be read from,
    /// after the catalog has been asked and missed.
    ///
    /// Per world rather than per process, for the reason the decode budget is:
    /// an editor previewing a game runs two of them, and the project the
    /// editor opened is not a root the game it is previewing gets to read.
    /// Empty by default, which is what makes a shipped player read nothing --
    /// see [`crate::filesystem`].
    filesystem: FilesystemSources,
}

/// What outlives a surface's session.
#[derive(Clone, Debug, Default, PartialEq)]
struct SurfaceRecord {
    /// How many sources this surface has had, counting from one. Zero means no
    /// source ever loaded, which is the state a surface whose first `src`
    /// failed is left in.
    generation: u32,
    last_error: Option<PlaybackError>,
    source: Option<SourceRequest>,
    audio: VideoAudioSettings,
    presentation: VideoPresentation,
    /// The still shown whenever the surface has no picture: while a source
    /// loads, before one is named, and after a stop that asks for it. Beside
    /// the presentation rather than inside it because it is a string, and
    /// [`VideoPresentation`] is the fixed-layout half that crosses the ABI by
    /// value.
    poster: Option<String>,
    /// The still shown instead when the source failed, falling back to `poster`
    /// when unset -- so an author who wants one image for both writes one
    /// attribute.
    error_poster: Option<String>,
}

/// A source asked for through the API rather than written in the markup.
///
/// Held on the surface rather than applied on the spot because opening a clip
/// needs the asset server, which only the presenter has. It replaces what the
/// markup says until the markup says something different, which is the same
/// rule the transport follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceRequest {
    /// Play this instead of the markup's `src`.
    Set(String),
    /// Play nothing, whatever the markup says.
    Clear,
}

impl Resource for VideoState {}

impl VideoState {
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
            budget: Arc::new(DecodeBudget::for_host()),
            events: crate::events::VideoEventQueue::new(),
            surfaces: HashMap::new(),
            filesystem: FilesystemSources::deny_all(),
        }
    }

    /// Which filesystem paths this world's `<video>` elements may read from
    /// after a catalog miss. Nothing, until a host says otherwise.
    pub fn filesystem_sources(&self) -> &FilesystemSources {
        &self.filesystem
    }

    /// Approve everything under `root`. The editor calls this with the project
    /// directory; a shipped player calls it with nothing.
    pub fn allow_filesystem_root(&mut self, root: impl AsRef<std::path::Path>) {
        self.filesystem.add_root(root);
    }

    /// Replace the policy outright, for a host that assembles one.
    pub fn set_filesystem_sources(&mut self, sources: FilesystemSources) {
        self.filesystem = sources;
    }

    /// The decode budget every session in this world opens against.
    ///
    /// Handed out rather than reached through, because a session is built
    /// before it is installed and has to carry the budget with it.
    pub fn budget(&self) -> Arc<DecodeBudget> {
        Arc::clone(&self.budget)
    }

    /// Install a session for `id` as that surface's next source.
    ///
    /// Going through here rather than inserting directly is what keeps the
    /// generation counting across a source change, which is the only thing that
    /// tells a game its last reading was of a different clip. The previous
    /// source's failure is cleared with it: a new source has not failed.
    pub fn open(&mut self, id: VideoSurfaceId, session: PlaybackSession) {
        self.begin_source(&id);
        self.sessions.insert(id, session);
    }

    /// Count a source this surface never asked for.
    ///
    /// A hot reload replaces the media behind a handle the surface is already
    /// holding, so there is no session to install: the transport, the position,
    /// and the settings all survive it, and only the generation must not. It is
    /// the one thing that tells a game its last reading was of a different
    /// clip, and after a reload every earlier reading is. The full policy is on
    /// [`crate::session`].
    pub fn reload(&mut self, id: &VideoSurfaceId) {
        self.begin_source(id);
    }

    /// What both ways of starting a source share. Kept in one place because a
    /// generation counted in two is a generation the two come to disagree on.
    fn begin_source(&mut self, id: &VideoSurfaceId) {
        let record = self.surfaces.entry(id.clone()).or_default();
        record.generation = record.generation.saturating_add(1);
        record.last_error = None;
    }

    /// Note that the document holds this surface.
    ///
    /// A `<video>` element with no source yet is still a surface a game can
    /// bind to and hand a source to. Without this it would be unaddressable
    /// until something else gave it a record, which is backwards: the element
    /// existing is what makes the surface exist.
    pub fn observe(&mut self, id: &VideoSurfaceId) {
        self.surfaces.entry(id.clone()).or_default();
    }

    /// Ask for a source, replacing whatever the markup names.
    pub fn request_source(&mut self, id: &VideoSurfaceId, request: SourceRequest) {
        self.surfaces.entry(id.clone()).or_default().source = Some(request);
    }

    /// The source asked for through the API, if one still stands.
    pub fn source_request(&self, id: &VideoSurfaceId) -> Option<&SourceRequest> {
        self.surfaces.get(id)?.source.as_ref()
    }

    /// Drop the API's source, handing the surface back to its markup.
    pub fn clear_source_request(&mut self, id: &VideoSurfaceId) {
        if let Some(record) = self.surfaces.get_mut(id) {
            record.source = None;
        }
    }

    /// What this surface asks of the mixer, or the defaults for one the
    /// document does not hold.
    pub fn audio_settings(&self, id: &VideoSurfaceId) -> VideoAudioSettings {
        self.surfaces
            .get(id)
            .map_or_else(VideoAudioSettings::default, |record| record.audio)
    }

    /// How this surface's picture is placed in its box.
    pub fn presentation(&self, id: &VideoSurfaceId) -> VideoPresentation {
        self.surfaces
            .get(id)
            .map_or_else(VideoPresentation::default, |record| record.presentation)
    }

    /// Change how this surface's picture is placed, from the next frame drawn.
    ///
    /// On the surface rather than on the session for the reason the audio
    /// settings are: a game that asked for letterboxing is talking about the
    /// surface, and the next clip is still that surface.
    pub fn presentation_mut(&mut self, id: &VideoSurfaceId) -> &mut VideoPresentation {
        &mut self.surfaces.entry(id.clone()).or_default().presentation
    }

    /// The still this surface shows when it has no picture.
    pub fn poster(&self, id: &VideoSurfaceId) -> Option<&str> {
        self.surfaces.get(id)?.poster.as_deref()
    }

    /// The still this surface shows when its source failed, which is its poster
    /// unless a different one was named for the failure.
    pub fn error_poster(&self, id: &VideoSurfaceId) -> Option<&str> {
        let record = self.surfaces.get(id)?;
        record.error_poster.as_deref().or(record.poster.as_deref())
    }

    /// Name the still shown when this surface has no picture, or `None` to show
    /// whatever the element's own style says.
    pub fn set_poster(&mut self, id: &VideoSurfaceId, poster: Option<String>) {
        self.surfaces.entry(id.clone()).or_default().poster = poster;
    }

    /// Name the still shown when this surface's source failed.
    pub fn set_error_poster(&mut self, id: &VideoSurfaceId, poster: Option<String>) {
        self.surfaces.entry(id.clone()).or_default().error_poster = poster;
    }

    /// Change what this surface asks of the mixer, from the next tick.
    ///
    /// Kept on the surface rather than on the session so that it outlives a
    /// source change: a game that turned a surface down is talking about the
    /// surface, not about the clip that happens to be on it.
    pub fn audio_settings_mut(&mut self, id: &VideoSurfaceId) -> &mut VideoAudioSettings {
        &mut self.surfaces.entry(id.clone()).or_default().audio
    }

    /// Queue an event for a surface, stamped with the source it is about.
    ///
    /// The only way events are made. The generation is read from the surface's
    /// own record rather than passed in, because a caller that had to supply it
    /// would be the second owner of a number that already has one -- and two
    /// owners of one number is how they come to differ.
    pub fn raise(&mut self, id: &VideoSurfaceId, kind: crate::events::VideoEventKind) {
        let generation = self.surfaces.get(id).map_or(0, |record| record.generation);
        self.events.push(crate::events::VideoEvent {
            surface: id.clone(),
            generation,
            kind,
        });
    }

    /// Record why a surface has no picture, so the reason outlives whatever
    /// session carried it.
    ///
    /// Both failures reach a game this way. A `src` that will not load never
    /// produces a session at all, and a session that fails while playing is
    /// torn down by the presenter in the same frame it failed -- so without
    /// this, a game polling the surface finds nothing where a failure was just
    /// reported. The event says a failure happened; this says it is still true.
    pub fn fail(&mut self, id: &VideoSurfaceId, error: PlaybackError) {
        self.surfaces.entry(id.clone()).or_default().last_error = Some(error);
    }

    /// Report what became of one decoded frame on its way to the GPU.
    ///
    /// `Err` records why the surface is blank and raises one
    /// [`crate::events::VideoEventKind::Error`]; `Ok` clears a failure the
    /// surface has recovered from and raises
    /// [`crate::events::VideoEventKind::Ready`], which is already the
    /// vocabulary for a frame being presentable where none was. Clearing it
    /// silently would leave a game that reacted to the failure with nothing to
    /// react to when it ended, short of polling.
    ///
    /// Both edges, rather than one report per frame. The upload is attempted
    /// once per frame and a device that refuses one frame refuses the next, so
    /// reporting each attempt would say one thing sixty times a second --
    /// [`crate::events::VideoEventKind::Error`] deliberately does not collapse,
    /// and the queue evicts non-errors first, so it would empty the queue of
    /// exactly the events it exists to keep. The surface's own record is what
    /// remembers, so there is no second copy of the fact to drift from it.
    ///
    /// Nothing is torn down either way. The session decoded the frame; it was
    /// the frame that had nowhere to go. Only a presentation failure is cleared
    /// by a success, because a source that would not load and a bitstream a
    /// decoder rejected are not answered by a later frame going up.
    pub fn record_presentation(&mut self, id: &VideoSurfaceId, outcome: Result<(), String>) {
        let failing = self
            .surfaces
            .get(id)
            .and_then(|record| record.last_error.as_ref())
            .map(PlaybackError::category)
            == Some(VideoErrorCategory::Presentation);
        match outcome {
            // A surface that is failing has a record already, so this reaches
            // for one rather than making one: a frame going up is not news
            // about a surface nothing was ever wrong with.
            Ok(()) if failing => {
                self.surfaces.entry(id.clone()).or_default().last_error = None;
                self.raise(id, crate::events::VideoEventKind::Ready);
            }
            Err(message) if !failing => {
                let error = PlaybackError::presentation(message);
                self.surfaces.entry(id.clone()).or_default().last_error = Some(error.clone());
                self.raise(id, crate::events::VideoEventKind::Error(error));
            }
            Ok(()) | Err(_) => {}
        }
    }

    /// Drop everything held for a surface that no longer exists.
    ///
    /// A source change removes the session and keeps the record; this is the
    /// other case, where the element itself is gone and there is nothing left
    /// to remember it for.
    pub fn forget(&mut self, id: &VideoSurfaceId) {
        self.sessions.remove(id);
        self.surfaces.remove(id);
    }

    /// Every surface the document holds, whether or not it has a session.
    ///
    /// A caller sweeping surfaces against the document has to work from this
    /// rather than from `sessions`: a surface whose source failed has a record
    /// and no session, and sweeping the sessions alone would leave it behind.
    pub fn surface_ids(&self) -> impl Iterator<Item = &VideoSurfaceId> {
        self.surfaces.keys()
    }

    /// The surface a token names, if the document still holds one.
    ///
    /// A scan rather than a reverse map: a token is a digest, so the map would
    /// have to be maintained alongside the surfaces for a lookup over the
    /// handful of them one document shows at once.
    pub fn find(&self, token: VideoSurfaceToken) -> Option<&VideoSurfaceId> {
        self.surfaces.keys().find(|id| id.token() == token)
    }

    /// Read one surface's transport, source, and failure together.
    ///
    /// Answers for a surface with no session as well as one with, because the
    /// case a game most wants to poll -- a source that failed to load -- is
    /// exactly the case where there is no session to read.
    pub fn snapshot(&self, token: VideoSurfaceToken) -> Option<VideoSnapshot> {
        let id = self.find(token)?;
        let record = self.surfaces.get(id)?;
        Some(match self.sessions.get(id) {
            Some(session) => VideoSnapshot::of(
                id,
                record.generation,
                record.audio,
                record.presentation,
                session,
                // The surface's copy first. A live session's own failure is at
                // most a frame old -- the presenter tears down a failed session
                // where it finds it, copying the reason here on the way -- so
                // the only failure a *playing* surface can carry is one the
                // session never had: a frame the GPU refused.
                record
                    .last_error
                    .clone()
                    .or_else(|| session.last_error().cloned()),
            ),
            None => VideoSnapshot::without_session(
                id,
                record.generation,
                record.audio,
                record.presentation,
                record.last_error.clone(),
            ),
        })
    }
}

impl Default for VideoState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/instance/mod.rs"]
mod tests;
