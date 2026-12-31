//! The project's early reflection settings, from their document to the mix. The
//! catalog holding the document mounts after the plugin builds and a file may
//! appear later still, so every frame looks for it. A document that cannot be
//! used leaves the last good settings in force and says why, and a live edit
//! holds until the document next changes.

use acacia_audio_device::state::internal::AudioStateInternal as _;
use std::sync::Arc;

use acacia_app::App;
use acacia_core::AssetState;
use acacia_ecs::Phase;
use acacia_ecs::system::param::{EventReader, Res, ResMut};
use acacia_loader::{AssetEvent, AssetServer, Handle};

use acacia_audio_device::{Audio, AudioState};
use acacia_audio_spatial::schema::AudioReflectSettings;

struct ReflectDocument {
    key: String,
    handle: Option<Handle<AudioReflectSettings>>,
    /// What the mix last took from the document.
    applied: Option<Arc<AudioReflectSettings>>,
}

impl acacia_ecs::Resource for ReflectDocument {}

pub(super) fn install_reflect(app: &mut App) {
    app.add_resource(ReflectDocument {
        key: format!("project://{}", acacia_audio_spatial::engine::REFLECT_SETTINGS_PATH),
        handle: None,
        applied: None,
    });
    app.add_system(Phase::EarlyUpdate, read_reflect_document);
}

fn read_reflect_document(
    mut document: ResMut<'_, ReflectDocument>,
    audio: Option<ResMut<'_, Audio>>,
    assets: Option<Res<'_, AssetServer>>,
    events: EventReader<'_, AssetEvent>,
) {
    let (Some(mut audio), Some(assets)) = (audio, assets) else {
        return;
    };
    let audio = AudioState::of_mut(&mut audio);
    let ReflectDocument { key, handle, applied } = &mut *document;
    if let Some(id) = assets.key_to_id(key)
        && handle.as_ref().map(Handle::id) != Some(id)
    {
        match assets.load_key::<AudioReflectSettings>(key) {
            Ok(loaded) => *handle = Some(loaded),
            Err(error) => say(audio, Some(error.to_string())),
        }
    }
    let Some(handle) = handle else {
        return;
    };
    let id = handle.id();
    // A failed reload leaves the handle as it was, so only its event tells.
    for event in events.read() {
        match event {
            AssetEvent::ReloadFailed { id: failed, error } if *failed == id => {
                say(audio, Some(error.to_string()));
            }
            AssetEvent::Reloaded { id: reloaded } if *reloaded == id => say(audio, None),
            _ => {}
        }
    }
    match handle.state() {
        AssetState::Failed => {
            if let Some(error) = acacia_loader::engine::handle_error(handle) {
                say(audio, Some(error.to_string()));
            }
        }
        AssetState::Missing => say(audio, Some("the document is gone".to_owned())),
        _ => {}
    }
    let Some(value) = handle.get() else {
        return;
    };
    if applied.as_ref().is_some_and(|last| Arc::ptr_eq(last, &value)) {
        return;
    }
    match audio.set_reflection_settings(*value) {
        Ok(()) => say(audio, None),
        Err(error) => say(audio, Some(error.to_string())),
    }
    *applied = Some(value);
}

/// Hold why the document is not in force, and say so once.
fn say(audio: &mut AudioState, issue: Option<String>) {
    if audio.reflection_settings_issue() == issue.as_deref() {
        return;
    }
    if let Some(issue) = &issue {
        eprintln!(
            "warning: {} refused, audio keeps its reflection settings: {issue}",
            acacia_audio_spatial::engine::REFLECT_SETTINGS_PATH
        );
    }
    audio.set_reflection_settings_issue(issue);
}
