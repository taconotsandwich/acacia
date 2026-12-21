//! Runtime inspection provider for [`AudioPlugin`](crate::AudioPlugin) (`"acacia.audio"` domain).

use std::fmt;
use std::sync::{
    Arc, Mutex, OnceLock, Weak,
    atomic::{AtomicU64, Ordering},
};

use acacia_audio_clock::BeatClock;
use acacia_audio_clock::ports::ScheduleHost as _;
use acacia_audio_core::AudioError;
use acacia_audio_device::processor::AudioProcessors;
use acacia_audio_device::{Audio, AudioMixer, AudioState};
use acacia_audio_io::AudioInput;
use acacia_ecs::{Resource, World};
use acacia_inspection::{InspectionIdentity, InspectionProvider, InspectionRecord};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{AudioInspection, encode_json};
use crate::{AudioEvents, AudioLiveCaptureHost, AudioLiveContext, AudioLiveEdit, AudioLiveEditResult};

/// Inspection domain registered for runtime audio snapshots and live edits.
pub const AUDIO_INSPECTION_DOMAIN: &str = "acacia.audio";

/// Maximum serialized [`AudioLiveEdit`] / [`ScopedAudioEdit`] command payload in bytes.
pub const MAX_AUDIO_LIVE_EDIT_BYTES: usize = 256 * 1024;

/// Error prefix returned when a scoped edit targets a superseded audio runtime.
pub const STALE_AUDIO_RUNTIME_PREFIX: &str = "stale audio runtime:";

/// [`InspectionIdentity::entity`] identifying the primary [`AudioInspection`] snapshot record.
pub const AUDIO_SNAPSHOT_ENTITY: Uuid = Uuid::nil();

/// [`InspectionIdentity::entity`] identifying the post-edit [`AudioLiveEditResult`] record.
pub const AUDIO_EDIT_RESULT_ENTITY: Uuid = Uuid::from_u128(1);

/// Returns `true` when `message` indicates a superseded audio runtime generation.
pub fn is_stale_audio_runtime_error(message: &str) -> bool {
    message.contains(STALE_AUDIO_RUNTIME_PREFIX)
}

/// Optional [`World`] resource hosting command-capture start/stop for `"acacia.audio"` live edits.
pub struct AudioLiveCaptureResource(Box<dyn AudioLiveCaptureHost + Send + Sync>);

impl Resource for AudioLiveCaptureResource {}

impl AudioLiveCaptureResource {
    pub fn new(host: impl AudioLiveCaptureHost + Send + Sync + 'static) -> Self {
        Self(Box::new(host))
    }

    pub fn get(&self) -> &(dyn AudioLiveCaptureHost + Send + Sync) {
        &*self.0
    }

    pub fn get_mut(&mut self) -> &mut (dyn AudioLiveCaptureHost + Send + Sync) {
        &mut *self.0
    }
}

/// Runtime-guarded [`AudioLiveEdit`] targeting a specific observed audio runtime identity.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopedAudioEdit {
    pub runtime: u64,
    pub edit: AudioLiveEdit,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum DecodedAudioCommand {
    Scoped(ScopedAudioEdit),
    Direct(AudioLiveEdit),
}

struct RuntimeEntry {
    clock: Weak<acacia_audio_clock::DspClock>,
    generation: u64,
    id: u64,
}

static AUDIO_RUNTIMES: OnceLock<Mutex<Vec<RuntimeEntry>>> = OnceLock::new();
static NEXT_AUDIO_RUNTIME: AtomicU64 = AtomicU64::new(1);

/// Returns a monotonic, collision-free runtime identifier for the active clock and schedule generation.
pub fn audio_runtime_id(audio: &AudioState) -> u64 {
    let clock = audio.clock_handle();
    let generation = audio.schedule_generation();
    let table = AUDIO_RUNTIMES.get_or_init(Mutex::default);
    let mut entries = table.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    entries.retain(|entry| entry.clock.strong_count() > 0);
    if let Some(found) = entries.iter().find(|entry| {
        entry
            .clock
            .upgrade()
            .is_some_and(|existing| Arc::ptr_eq(&existing, &clock))
            && entry.generation == generation
    }) {
        return found.id;
    }
    let id = NEXT_AUDIO_RUNTIME.fetch_add(1, Ordering::Relaxed);
    entries.push(RuntimeEntry {
        clock: Arc::downgrade(&clock),
        generation,
        id,
    });
    id
}

fn snapshot_identity(runtime: u64) -> InspectionIdentity {
    InspectionIdentity {
        entity: AUDIO_SNAPSHOT_ENTITY,
        graph_revision: None,
        execution: Some(runtime),
        source_node: None,
    }
}

fn result_identity(runtime: u64) -> InspectionIdentity {
    InspectionIdentity {
        entity: AUDIO_EDIT_RESULT_ENTITY,
        graph_revision: None,
        execution: Some(runtime),
        source_node: None,
    }
}

/// Captures `(runtime_id, AudioInspection)` when `world` has `AudioState` and `AudioMixer`.
pub fn capture_audio_inspection(world: &World) -> Option<(u64, AudioInspection)> {
    let audio = world.get_resource::<Audio>()?;
    let state = AudioState::of(&audio);
    let mixer = world.get_resource::<AudioMixer>()?;
    let events = world.get_resource::<AudioEvents>();
    let beat = world.get_resource::<BeatClock>();
    let input = world.get_resource::<AudioInput>();
    let processors = world.get_resource::<AudioProcessors>();
    let runtime = audio_runtime_id(state);
    let snapshot = AudioInspection::capture(state, &mixer, events.as_deref(), beat.as_deref())
        .with_input(input.as_deref())
        .with_processors(processors.as_deref());
    Some((runtime, snapshot))
}

/// Failure when encoding, decoding, or applying an `"acacia.audio"` inspection payload or live edit.
#[derive(Debug)]
pub enum AudioInspectionError {
    Encode(AudioError),
    EditTooLarge { len: usize, limit: usize },
    EmptyCommand,
    MissingRuntimeIdentity,
    MissingSnapshotRecord,
    DecodeSnapshot(AudioError),
    DecodeResult(serde_json::Error),
    InvalidCommand(serde_json::Error),
    AudioStateUnavailable,
    AudioMixerUnavailable,
    StaleRuntime { expected: u64, actual: u64 },
    Apply(AudioError),
}

impl fmt::Display for AudioInspectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Encode(err) | Self::DecodeSnapshot(err) | Self::Apply(err) => write!(f, "{err}"),
            Self::EditTooLarge { len, limit } => {
                write!(f, "audio live edit exceeds its byte limit ({len} > {limit} bytes)")
            }
            Self::EmptyCommand => write!(f, "audio live edit is empty"),
            Self::MissingRuntimeIdentity => write!(f, "audio inspection record missing runtime identity"),
            Self::MissingSnapshotRecord => write!(f, "audio command reply missing snapshot record"),
            Self::DecodeResult(err) => write!(f, "{err}"),
            Self::InvalidCommand(err) => write!(f, "invalid audio live edit: {err}"),
            Self::AudioStateUnavailable => write!(f, "audio state is unavailable"),
            Self::AudioMixerUnavailable => write!(f, "audio mixer is unavailable"),
            Self::StaleRuntime { .. } => {
                write!(
                    f,
                    "{STALE_AUDIO_RUNTIME_PREFIX} inspect this runtime before applying edits"
                )
            }
        }
    }
}

impl std::error::Error for AudioInspectionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Encode(err) | Self::DecodeSnapshot(err) | Self::Apply(err) => Some(err),
            Self::DecodeResult(err) | Self::InvalidCommand(err) => Some(err),
            _ => None,
        }
    }
}

/// Encodes a bare [`AudioLiveEdit`] for `"acacia.audio"` [`InspectionProvider::command`].
pub fn encode_audio_edit(edit: &AudioLiveEdit) -> Result<Vec<u8>, AudioInspectionError> {
    let bytes = encode_json(edit).map_err(AudioInspectionError::Encode)?;
    if bytes.len() > MAX_AUDIO_LIVE_EDIT_BYTES {
        return Err(AudioInspectionError::EditTooLarge {
            len: bytes.len(),
            limit: MAX_AUDIO_LIVE_EDIT_BYTES,
        });
    }
    Ok(bytes)
}

/// Encodes a runtime-guarded [`ScopedAudioEdit`] for `"acacia.audio"` [`InspectionProvider::command`].
pub fn encode_scoped_audio_edit(runtime: u64, edit: &AudioLiveEdit) -> Result<Vec<u8>, AudioInspectionError> {
    let bytes = encode_json(&ScopedAudioEdit {
        runtime,
        edit: edit.clone(),
    })
    .map_err(AudioInspectionError::Encode)?;
    if bytes.len() > MAX_AUDIO_LIVE_EDIT_BYTES {
        return Err(AudioInspectionError::EditTooLarge {
            len: bytes.len(),
            limit: MAX_AUDIO_LIVE_EDIT_BYTES,
        });
    }
    Ok(bytes)
}

/// Decodes a `"acacia.audio"` capture [`InspectionRecord`] into `(runtime, AudioInspection)`.
pub fn decode_audio_inspection_record(
    record: &InspectionRecord,
) -> Result<(u64, AudioInspection), AudioInspectionError> {
    let runtime = record
        .identity
        .execution
        .ok_or(AudioInspectionError::MissingRuntimeIdentity)?;
    let snapshot = AudioInspection::from_json(&record.payload).map_err(AudioInspectionError::DecodeSnapshot)?;
    Ok((runtime, snapshot))
}

/// Decodes `"acacia.audio"` command reply records into `(runtime, AudioInspection, AudioLiveEditResult)`.
pub fn decode_audio_command_records(
    records: &[InspectionRecord],
) -> Result<(u64, AudioInspection, AudioLiveEditResult), AudioInspectionError> {
    let snapshot_record = records
        .iter()
        .find(|record| record.identity.entity == Uuid::nil())
        .ok_or(AudioInspectionError::MissingSnapshotRecord)?;
    let (runtime, snapshot) = decode_audio_inspection_record(snapshot_record)?;
    let result = match records
        .iter()
        .find(|record| record.identity.entity == AUDIO_EDIT_RESULT_ENTITY)
    {
        Some(record) => serde_json::from_slice(&record.payload).map_err(AudioInspectionError::DecodeResult)?,
        None => AudioLiveEditResult::Accepted,
    };
    Ok((runtime, snapshot, result))
}

/// Applies an encoded `"acacia.audio"` live-edit command directly to `world` and returns its [`AudioLiveEditResult`].
pub fn apply_audio_command_result(
    world: &mut World,
    command: &[u8],
) -> Result<AudioLiveEditResult, AudioInspectionError> {
    let (_, _, result) = apply_audio_command_inner(world, command, false)?;
    Ok(result)
}

/// Applies an encoded `"acacia.audio"` live-edit command directly to `world`
/// and returns its UTF-8 JSON [`AudioLiveEditResult`].
pub fn apply_audio_command_json(world: &mut World, command: &[u8]) -> Result<Vec<u8>, AudioInspectionError> {
    let result = apply_audio_command_result(world, command)?;
    encode_json(&result).map_err(AudioInspectionError::Encode)
}

fn apply_audio_command_inner(
    world: &mut World,
    command: &[u8],
    capture_snapshot: bool,
) -> Result<(u64, Option<AudioInspection>, AudioLiveEditResult), AudioInspectionError> {
    if command.is_empty() {
        return Err(AudioInspectionError::EmptyCommand);
    }
    if command.len() > MAX_AUDIO_LIVE_EDIT_BYTES {
        return Err(AudioInspectionError::EditTooLarge {
            len: command.len(),
            limit: MAX_AUDIO_LIVE_EDIT_BYTES,
        });
    }
    let decoded: DecodedAudioCommand = serde_json::from_slice(command).map_err(AudioInspectionError::InvalidCommand)?;
    let (expected_runtime, edit) = match decoded {
        DecodedAudioCommand::Scoped(scoped) => (Some(scoped.runtime), scoped.edit),
        DecodedAudioCommand::Direct(edit) => (None, edit),
    };

    let resources = world.resources();
    let mut audio = resources
        .borrow_mut::<Audio>()
        .ok_or(AudioInspectionError::AudioStateUnavailable)?;
    let state = AudioState::of_mut(&mut audio);
    let mut mixer = resources
        .borrow_mut::<AudioMixer>()
        .ok_or(AudioInspectionError::AudioMixerUnavailable)?;
    let mut events = resources.borrow_mut::<AudioEvents>();
    let mut beat = resources.borrow_mut::<BeatClock>();
    let input = resources.borrow::<AudioInput>();
    let processors = resources.borrow::<AudioProcessors>();
    let mut capture = resources.borrow_mut::<AudioLiveCaptureResource>();

    let runtime = audio_runtime_id(state);
    if let Some(expected) = expected_runtime
        && expected != runtime
    {
        return Err(AudioInspectionError::StaleRuntime {
            expected,
            actual: runtime,
        });
    }

    let mut context = AudioLiveContext {
        audio: state,
        mixer: &mut mixer,
        events: events.as_deref_mut(),
        beat: beat.as_deref_mut(),
        input: input.as_deref(),
        processors: processors.as_deref(),
        capture: capture
            .as_deref_mut()
            .map(|host| host.get_mut() as &mut dyn AudioLiveCaptureHost),
    };
    let result = edit.apply(&mut context).map_err(AudioInspectionError::Apply)?;
    let after_runtime = audio_runtime_id(context.audio);
    let snapshot = capture_snapshot.then(|| {
        AudioInspection::capture(
            context.audio,
            context.mixer,
            context.events.as_deref(),
            context.beat.as_deref(),
        )
        .with_input(context.input)
        .with_processors(context.processors)
    });
    Ok((after_runtime, snapshot, result))
}

/// [`InspectionProvider`] serving the `"acacia.audio"` domain.
pub struct AudioInspectionProvider;

/// Constructs a boxed [`AudioInspectionProvider`].
pub fn audio_inspection_provider() -> Box<dyn InspectionProvider> {
    Box::new(AudioInspectionProvider)
}

impl InspectionProvider for AudioInspectionProvider {
    fn domain(&self) -> &str {
        AUDIO_INSPECTION_DOMAIN
    }

    fn capture(
        &self,
        world: &World,
        _query: &[u8],
    ) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
        let Some((runtime, snapshot)) = capture_audio_inspection(world) else {
            return Ok(Vec::new());
        };
        let payload = snapshot
            .to_json()
            .map_err(|err| acacia_inspection::InspectionProviderError::Domain(Box::new(err)))?;
        Ok(vec![InspectionRecord {
            identity: snapshot_identity(runtime),
            payload,
        }])
    }

    fn command(
        &self,
        world: &mut World,
        command: &[u8],
    ) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
        let (runtime, snapshot, result) = apply_audio_command_inner(world, command, true)
            .map_err(|err| acacia_inspection::InspectionProviderError::Domain(Box::new(err)))?;
        let snapshot = snapshot.expect("capture_snapshot=true produces snapshot");
        let snapshot_payload = snapshot
            .to_json()
            .map_err(|err| acacia_inspection::InspectionProviderError::Domain(Box::new(err)))?;
        let result_payload =
            encode_json(&result).map_err(|err| acacia_inspection::InspectionProviderError::Domain(Box::new(err)))?;
        Ok(vec![
            InspectionRecord {
                identity: snapshot_identity(runtime),
                payload: snapshot_payload,
            },
            InspectionRecord {
                identity: result_identity(runtime),
                payload: result_payload,
            },
        ])
    }
}
