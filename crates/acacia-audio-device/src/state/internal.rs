use super::AudioSourceKey;
use super::AudioState;
use super::output::OutputRequest;
use super::output::secondary::SecondaryOutput;
use super::source_pose::SourcePose;
use crate::processor::AudioProcessors;
use acacia_audio_clock::transport::RuntimeSender;
use acacia_audio_clock::{AudioFade, DspClock};
use acacia_audio_core::memory::vector::DspVec;
use acacia_audio_core::{AudioBusId, AudioClip, AudioError, AudioVoiceId};
use acacia_audio_io::output::AudioOutputFormat;
use acacia_audio_io::runtime_control::AudioRuntimeControl;
use acacia_audio_mixer::backend::AudioBackend;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::mixer::reclaim::ReclaimReceiver;
use acacia_audio_mixer::schema::output::AmbisonicOrder;
use acacia_audio_mixer_control::inspection::AudioVoiceInspection;
use acacia_audio_source_graph::GraphValue;
use acacia_audio_spatial::spatial::paths::VoiceTap;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_spatial::spatial::rooms::reflections::ReflectiveRoom;
#[cfg(feature = "dimension-2d")]
use acacia_audio_spatial::spatial::rooms::{RoomGraph2D, Space2D};
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::spatial::rooms::{RoomGraph3D, Space3D};
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;
use acacia_audio_voice::voice::modulation::{AudioModulation, Modulator, ModulatorAction};
use acacia_audio_voice::voice::monitor::VoiceContribution;
use std::sync::Arc;

pub trait AudioStateInternal: Sized {
    fn drain_reclaims(&self) -> usize;

    #[allow(clippy::too_many_arguments)]
    fn from_runtime(
        command_tx: RuntimeSender<acacia_audio_mixer::state::RuntimeAudioCommand>,
        clock: Arc<DspClock>,
        diagnostics: AudioDiagnostics,
        reclaim_rx: ReclaimReceiver,
        runtime_control: AudioRuntimeControl,
        runtime_generation: u64,
        runtime_config_frozen: bool,
        config: &AudioMixerSettings,
    ) -> Result<Self, AudioError>;

    #[allow(clippy::too_many_arguments)]
    fn replace_runtime(
        &mut self,
        command_tx: RuntimeSender<acacia_audio_mixer::state::RuntimeAudioCommand>,
        clock: Arc<DspClock>,
        diagnostics: AudioDiagnostics,
        reclaim_rx: ReclaimReceiver,
        runtime_control: AudioRuntimeControl,
        runtime_generation: u64,
        runtime_config_frozen: bool,
        config: &AudioMixerSettings,
    );

    fn runtime_config(&self) -> &AudioMixerSettings;

    fn runtime_config_is_frozen(&self) -> bool;

    fn runtime_lifecycle(&self) -> Option<(AudioRuntimeControl, u64)>;

    #[cfg(target_arch = "wasm32")]
    fn pump_streams(&mut self);

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn stop_source_voices(&mut self, key: AudioSourceKey) -> bool;

    fn play_event_voice(
        &mut self,
        clip: &AudioClip,
        options: &impl acacia_audio_mixer_control::preset::PlayPresetOptions,
        key_off: bool,
        ducking: acacia_audio_mixer::command::DuckingRamp,
    ) -> Result<AudioVoiceId, AudioError>;

    fn set_event_ducking(
        &self,
        voice_id: AudioVoiceId,
        ducking: acacia_audio_mixer::command::DuckingRamp,
    ) -> Result<(), AudioError>;

    fn concurrency_internal(&self) -> &crate::event::concurrency::SharedConcurrency;

    fn check_graph_replacement(&mut self, voice: AudioVoiceId, identity: u64) -> Result<(), AudioError>;

    fn replace_graph_edit(
        &mut self,
        voice: AudioVoiceId,
        identity: Option<u64>,
        graph: &acacia_audio_source_graph::AudioSourceGraph,
        at: u64,
        fade: acacia_audio_clock::AudioFade,
    ) -> Result<(), AudioError>;

    fn send_graph_edit(
        &mut self,
        voice: AudioVoiceId,
        graph_id: u64,
        name: &str,
        value: Option<GraphValue>,
        at: u64,
    ) -> Result<(), AudioError>;

    fn published_reflections(&self) -> impl Iterator<Item = (AudioVoiceId, &[VoiceTap])>;

    fn set_reflection_settings_issue(&mut self, issue: Option<String>);

    /// Takes effect on the next room update.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn set_voice_emitters(
        &mut self,
        emitters: std::collections::HashMap<AudioVoiceId, acacia_audio_spatial::spatial::rooms::emitters::VoiceEmitter>,
    );

    fn finish_output_mode(&mut self, mode: acacia_audio_mixer::AudioOutputMode, succeeded: bool);

    fn output_access(&self) -> Result<std::sync::Arc<acacia_audio_io::output::OutputAccess>, AudioError>;

    fn requested_output_mode(&self) -> Option<acacia_audio_mixer::AudioOutputMode>;

    fn set_output_device(&mut self, device: Option<String>, backend: AudioBackend);

    fn set_output_error(&mut self, error: Option<String>);

    fn set_output_format(&mut self, output: Option<AudioOutputFormat>);

    fn take_output_request(&mut self) -> Option<OutputRequest>;

    /// Reopen the streams whose voices went virtual under Play from Beginning.
    /// A seek that cannot run now keeps its request for the next update.
    fn service_virtual_rewinds(&mut self);

    /// What each live voice last put into the mix, in voice order.
    fn voice_contributions(&self) -> Vec<(AudioVoiceId, AudioBusId, VoiceContribution)>;

    fn bind_processors(&self, processors: &AudioProcessors) -> Result<(), AudioError>;

    fn control_modulator(&mut self, handle: AudioModulation, action: ModulatorAction) -> Result<(), AudioError>;

    fn install_modulator(
        &mut self,
        voice: AudioVoiceId,
        slot: usize,
        modulator: Option<Modulator>,
        initial_control: Option<ModulatorAction>,
    ) -> Result<Option<AudioModulation>, AudioError>;

    /// Run the rays due this update. `query` gives the loss along a ray, `None`
    /// inside for a clear ray and `None` outside when the world is unavailable.
    #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
    fn update_geometry_transmission(
        &mut self,
        delta_seconds: f32,
        query: impl FnMut(
            super::geometry::GeometryRay,
        ) -> Option<Option<acacia_audio_spatial::spatial::occlusion::AudioOcclusion>>,
    );

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn observe_source_pose(
        &mut self,
        key: AudioSourceKey,
        position: glam::Vec3,
        rotation: glam::Quat,
    ) -> Result<(), AudioError>;

    fn source_pose_internal(&self, key: AudioSourceKey) -> Option<SourcePose>;

    fn retain_source_poses_internal(&mut self, alive: impl FnMut(&AudioSourceKey) -> bool);

    fn inspect_voices(&self) -> Vec<AudioVoiceInspection>;

    fn service_audio_objects(&mut self);

    fn secondary_outputs(&self) -> &[SecondaryOutput];

    /// Apply device losses the stream threads reported. Runs each frame.
    fn service_secondary_outputs(&mut self);

    fn spatial_snapshot(&self) -> &super::spatial::SpatialRoomSnapshot;

    fn room_issues(&self) -> &[String];

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn set_room_issues(&mut self, issues: Vec<String>);

    /// Publish each live voice's routes when they change. With no rooms, no
    /// emitters, and nothing published this returns at once, so a scene with
    /// none of them sends no commands. A full queue leaves the old value and
    /// retries next update.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn update_room_paths(
        &mut self,
        #[cfg(feature = "dimension-2d")] graph_2d: &RoomGraph2D,
        #[cfg(feature = "dimension-3d")] graph_3d: &RoomGraph3D,
    );

    /// Hand the mixer what each voice adds beside its direct path: the walls of
    /// the room it shares with its listeners, and the other positions of its
    /// emitter. With reflections off, no emitters, and nothing published no
    /// command leaves here, so this costs a scene nothing.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn update_room_reflections(
        &mut self,
        #[cfg(feature = "dimension-2d")] graph_2d: &RoomGraph2D,
        #[cfg(feature = "dimension-2d")] rooms_2d: &[ReflectiveRoom<Space2D>],
        #[cfg(feature = "dimension-3d")] graph_3d: &RoomGraph3D,
        #[cfg(feature = "dimension-3d")] rooms_3d: &[ReflectiveRoom<Space3D>],
        issues: &mut Vec<String>,
    );

    /// The order `AudioMixerSettings::ambisonic_order` holds soundfields to. A process
    /// runtime keeps the config it first opened with, and the cap only shapes the
    /// decoders built from now on, so it can follow the settings that replace it.
    fn set_soundfield_order_cap(&mut self, cap: AmbisonicOrder);

    /// Prepare every layer before submitting a single render command. Failed
    /// preparation or submission restores all game-side voice allocations.
    fn play_event_group(
        &mut self,
        layers: &[(&AudioClip, impl acacia_audio_mixer_control::preset::PlayPresetOptions)],
        key_off: bool,
        ducking: acacia_audio_mixer::command::DuckingRamp,
    ) -> Result<(DspVec<AudioVoiceId>, Arc<acacia_audio_voice::voice::group::GroupStart>), AudioError>;

    fn cancel_event_group(
        &mut self,
        old: impl Iterator<Item = AudioVoiceId> + Clone,
        replacements: impl Iterator<Item = AudioVoiceId> + Clone,
        progress: &acacia_audio_mixer::event::transition_status::TransitionProgress,
    ) -> Result<bool, AudioError>;

    #[allow(clippy::too_many_arguments)]
    fn transition_event_group(
        &mut self,
        old: &[AudioVoiceId],
        layers: &[(&AudioClip, impl acacia_audio_mixer_control::preset::PlayPresetOptions)],
        key_off: bool,
        paused: bool,
        fade: AudioFade,
        ducking: acacia_audio_mixer::command::DuckingRamp,
        late_policy: acacia_audio_mixer::event::TransitionLatePolicy,
        overlap: bool,
        bridge_frames: Option<u64>,
    ) -> Result<
        (
            DspVec<AudioVoiceId>,
            Arc<acacia_audio_mixer::event::transition_status::TransitionProgress>,
        ),
        AudioError,
    >;
}

impl AudioStateInternal for AudioState {
    fn drain_reclaims(&self) -> usize {
        AudioState::drain_reclaims(self)
    }

    fn from_runtime(
        command_tx: RuntimeSender<acacia_audio_mixer::state::RuntimeAudioCommand>,
        clock: Arc<DspClock>,
        diagnostics: AudioDiagnostics,
        reclaim_rx: ReclaimReceiver,
        runtime_control: AudioRuntimeControl,
        runtime_generation: u64,
        runtime_config_frozen: bool,
        config: &AudioMixerSettings,
    ) -> Result<Self, AudioError> {
        AudioState::from_runtime(
            command_tx,
            clock,
            diagnostics,
            reclaim_rx,
            runtime_control,
            runtime_generation,
            runtime_config_frozen,
            config,
        )
    }

    fn replace_runtime(
        &mut self,
        command_tx: RuntimeSender<acacia_audio_mixer::state::RuntimeAudioCommand>,
        clock: Arc<DspClock>,
        diagnostics: AudioDiagnostics,
        reclaim_rx: ReclaimReceiver,
        runtime_control: AudioRuntimeControl,
        runtime_generation: u64,
        runtime_config_frozen: bool,
        config: &AudioMixerSettings,
    ) {
        AudioState::replace_runtime(
            self,
            command_tx,
            clock,
            diagnostics,
            reclaim_rx,
            runtime_control,
            runtime_generation,
            runtime_config_frozen,
            config,
        )
    }

    fn runtime_config(&self) -> &AudioMixerSettings {
        AudioState::runtime_config(self)
    }

    fn runtime_config_is_frozen(&self) -> bool {
        AudioState::runtime_config_is_frozen(self)
    }

    fn runtime_lifecycle(&self) -> Option<(AudioRuntimeControl, u64)> {
        AudioState::runtime_lifecycle(self)
    }

    #[cfg(target_arch = "wasm32")]
    fn pump_streams(&mut self) {
        AudioState::pump_streams(self)
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn stop_source_voices(&mut self, key: AudioSourceKey) -> bool {
        AudioState::stop_source_voices(self, key)
    }

    fn play_event_voice(
        &mut self,
        clip: &AudioClip,
        options: &impl acacia_audio_mixer_control::preset::PlayPresetOptions,
        key_off: bool,
        ducking: acacia_audio_mixer::command::DuckingRamp,
    ) -> Result<AudioVoiceId, AudioError> {
        AudioState::play_event_voice(self, clip, options, key_off, ducking)
    }

    fn set_event_ducking(
        &self,
        voice_id: AudioVoiceId,
        ducking: acacia_audio_mixer::command::DuckingRamp,
    ) -> Result<(), AudioError> {
        AudioState::set_event_ducking(self, voice_id, ducking)
    }

    fn concurrency_internal(&self) -> &crate::event::concurrency::SharedConcurrency {
        AudioState::concurrency_internal(self)
    }

    fn check_graph_replacement(&mut self, voice: AudioVoiceId, identity: u64) -> Result<(), AudioError> {
        AudioState::check_graph_replacement(self, voice, identity)
    }

    fn replace_graph_edit(
        &mut self,
        voice: AudioVoiceId,
        identity: Option<u64>,
        graph: &acacia_audio_source_graph::AudioSourceGraph,
        at: u64,
        fade: acacia_audio_clock::AudioFade,
    ) -> Result<(), AudioError> {
        AudioState::replace_graph_edit(self, voice, identity, graph, at, fade)
    }

    fn send_graph_edit(
        &mut self,
        voice: AudioVoiceId,
        graph_id: u64,
        name: &str,
        value: Option<GraphValue>,
        at: u64,
    ) -> Result<(), AudioError> {
        AudioState::send_graph_edit(self, voice, graph_id, name, value, at)
    }

    fn published_reflections(&self) -> impl Iterator<Item = (AudioVoiceId, &[VoiceTap])> {
        AudioState::published_reflections(self)
    }

    fn set_reflection_settings_issue(&mut self, issue: Option<String>) {
        AudioState::set_reflection_settings_issue(self, issue)
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn set_voice_emitters(
        &mut self,
        emitters: std::collections::HashMap<AudioVoiceId, acacia_audio_spatial::spatial::rooms::emitters::VoiceEmitter>,
    ) {
        AudioState::set_voice_emitters(self, emitters)
    }

    fn finish_output_mode(&mut self, mode: acacia_audio_mixer::AudioOutputMode, succeeded: bool) {
        AudioState::finish_output_mode(self, mode, succeeded)
    }

    fn output_access(&self) -> Result<std::sync::Arc<acacia_audio_io::output::OutputAccess>, AudioError> {
        AudioState::output_access(self)
    }

    fn requested_output_mode(&self) -> Option<acacia_audio_mixer::AudioOutputMode> {
        AudioState::requested_output_mode(self)
    }

    fn set_output_device(&mut self, device: Option<String>, backend: AudioBackend) {
        AudioState::set_output_device(self, device, backend)
    }

    fn set_output_error(&mut self, error: Option<String>) {
        AudioState::set_output_error(self, error)
    }

    fn set_output_format(&mut self, output: Option<AudioOutputFormat>) {
        AudioState::set_output_format(self, output)
    }

    fn take_output_request(&mut self) -> Option<OutputRequest> {
        AudioState::take_output_request(self)
    }

    fn service_virtual_rewinds(&mut self) {
        AudioState::service_virtual_rewinds(self)
    }

    fn voice_contributions(&self) -> Vec<(AudioVoiceId, AudioBusId, VoiceContribution)> {
        AudioState::voice_contributions(self)
    }

    fn bind_processors(&self, processors: &AudioProcessors) -> Result<(), AudioError> {
        AudioState::bind_processors(self, processors)
    }

    fn control_modulator(&mut self, handle: AudioModulation, action: ModulatorAction) -> Result<(), AudioError> {
        AudioState::control_modulator(self, handle, action)
    }

    fn install_modulator(
        &mut self,
        voice: AudioVoiceId,
        slot: usize,
        modulator: Option<Modulator>,
        initial_control: Option<ModulatorAction>,
    ) -> Result<Option<AudioModulation>, AudioError> {
        AudioState::install_modulator(self, voice, slot, modulator, initial_control)
    }

    #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
    fn update_geometry_transmission(
        &mut self,
        delta_seconds: f32,
        query: impl FnMut(
            super::geometry::GeometryRay,
        ) -> Option<Option<acacia_audio_spatial::spatial::occlusion::AudioOcclusion>>,
    ) {
        AudioState::update_geometry_transmission(self, delta_seconds, query)
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn observe_source_pose(
        &mut self,
        key: AudioSourceKey,
        position: glam::Vec3,
        rotation: glam::Quat,
    ) -> Result<(), AudioError> {
        AudioState::observe_source_pose(self, key, position, rotation)
    }

    fn source_pose_internal(&self, key: AudioSourceKey) -> Option<SourcePose> {
        AudioState::source_pose_internal(self, key)
    }

    fn retain_source_poses_internal(&mut self, alive: impl FnMut(&AudioSourceKey) -> bool) {
        AudioState::retain_source_poses_internal(self, alive)
    }

    fn inspect_voices(&self) -> Vec<AudioVoiceInspection> {
        AudioState::inspect_voices(self)
    }

    fn service_audio_objects(&mut self) {
        AudioState::service_audio_objects(self)
    }

    fn secondary_outputs(&self) -> &[SecondaryOutput] {
        AudioState::secondary_outputs(self)
    }

    fn service_secondary_outputs(&mut self) {
        AudioState::service_secondary_outputs(self)
    }

    fn spatial_snapshot(&self) -> &super::spatial::SpatialRoomSnapshot {
        self.lanes.spatial.snapshot()
    }

    fn room_issues(&self) -> &[String] {
        AudioState::room_issues(self)
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn set_room_issues(&mut self, issues: Vec<String>) {
        AudioState::set_room_issues(self, issues)
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn update_room_paths(
        &mut self,
        #[cfg(feature = "dimension-2d")] graph_2d: &RoomGraph2D,
        #[cfg(feature = "dimension-3d")] graph_3d: &RoomGraph3D,
    ) {
        AudioState::update_room_paths(
            self,
            #[cfg(feature = "dimension-2d")]
            graph_2d,
            #[cfg(feature = "dimension-3d")]
            graph_3d,
        )
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn update_room_reflections(
        &mut self,
        #[cfg(feature = "dimension-2d")] graph_2d: &RoomGraph2D,
        #[cfg(feature = "dimension-2d")] rooms_2d: &[ReflectiveRoom<Space2D>],
        #[cfg(feature = "dimension-3d")] graph_3d: &RoomGraph3D,
        #[cfg(feature = "dimension-3d")] rooms_3d: &[ReflectiveRoom<Space3D>],
        issues: &mut Vec<String>,
    ) {
        AudioState::update_room_reflections(
            self,
            #[cfg(feature = "dimension-2d")]
            graph_2d,
            #[cfg(feature = "dimension-2d")]
            rooms_2d,
            #[cfg(feature = "dimension-3d")]
            graph_3d,
            #[cfg(feature = "dimension-3d")]
            rooms_3d,
            issues,
        )
    }

    fn set_soundfield_order_cap(&mut self, cap: AmbisonicOrder) {
        AudioState::set_soundfield_order_cap(self, cap)
    }

    fn play_event_group(
        &mut self,
        layers: &[(&AudioClip, impl acacia_audio_mixer_control::preset::PlayPresetOptions)],
        key_off: bool,
        ducking: acacia_audio_mixer::command::DuckingRamp,
    ) -> Result<(DspVec<AudioVoiceId>, Arc<acacia_audio_voice::voice::group::GroupStart>), AudioError> {
        AudioState::play_event_group(self, layers, key_off, ducking)
    }

    fn cancel_event_group(
        &mut self,
        old: impl Iterator<Item = AudioVoiceId> + Clone,
        replacements: impl Iterator<Item = AudioVoiceId> + Clone,
        progress: &acacia_audio_mixer::event::transition_status::TransitionProgress,
    ) -> Result<bool, AudioError> {
        AudioState::cancel_event_group(self, old, replacements, progress)
    }

    fn transition_event_group(
        &mut self,
        old: &[AudioVoiceId],
        layers: &[(&AudioClip, impl acacia_audio_mixer_control::preset::PlayPresetOptions)],
        key_off: bool,
        paused: bool,
        fade: AudioFade,
        ducking: acacia_audio_mixer::command::DuckingRamp,
        late_policy: acacia_audio_mixer::event::TransitionLatePolicy,
        overlap: bool,
        bridge_frames: Option<u64>,
    ) -> Result<
        (
            DspVec<AudioVoiceId>,
            Arc<acacia_audio_mixer::event::transition_status::TransitionProgress>,
        ),
        AudioError,
    > {
        AudioState::transition_event_group(
            self,
            old,
            layers,
            key_off,
            paused,
            fade,
            ducking,
            late_policy,
            overlap,
            bridge_frames,
        )
    }
}
