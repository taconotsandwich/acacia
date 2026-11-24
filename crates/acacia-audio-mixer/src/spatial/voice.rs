use acacia_audio_core::VoiceId;
use acacia_audio_spatial::PreparedSpatialParams;
use acacia_audio_spatial::PreparedSpatializersInternal;
use acacia_audio_spatial::spatial::ListenerState;
use acacia_audio_spatial::spatial::hrtf;
use acacia_audio_spatial::spatial::hrtf::HrtfSpatializer;
use acacia_audio_spatial::spatial::hrtf::Spatializer;
use acacia_audio_spatial::spatial::listeners::ListenerMix;
use acacia_audio_spatial::spatial::listeners::MAX_LISTENERS;
use acacia_audio_spatial::spatial::occlusion::OcclusionFilter;
use acacia_audio_spatial::spatial::renderers::PreparedSpatializers;
#[cfg(feature = "test-support")]
pub mod state;
#[cfg(not(feature = "test-support"))]
mod state;
pub use state::{RecordedSpatialListener, RecordedSpatialVoice};
test_access! {

#[derive(Debug)]
pub(crate) struct SpatialVoiceState {
    pub voice: Option<VoiceId>,
    pub listeners: [SpatialListenerState; MAX_LISTENERS],
    kind: Spatializer,
}
}
test_access! {


#[derive(Debug)]
pub(crate) struct SpatialListenerState {
    pub renderer: Box<dyn HrtfSpatializer>,
    pub filter: OcclusionFilter,
    path_filter: OcclusionFilter,
    path_enabled: bool,
    pub direction: glam::Vec3,
    active: bool,
}
}

impl SpatialVoiceState {
    pub fn new(
        kind: Spatializer,
        rate: u32,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let renderers = acacia_audio_spatial::spatial::renderers::prepare_renderers(|| {
            hrtf::build(kind, rate, memory)
        })?;
        Ok(Self {
            voice: None,
            kind,
            listeners: renderers.map(|renderer| SpatialListenerState {
                renderer,
                filter: OcclusionFilter::default(),
                path_filter: OcclusionFilter::default(),
                path_enabled: false,
                direction: glam::Vec3::Z,
                active: false,
            }),
        })
    }
    pub fn uses_speaker_panning(&self, custom: Option<&PreparedSpatializers>) -> bool {
        custom.map_or(Some(self.kind), |custom| custom.builtin()) == Some(Spatializer::Panning)
    }
    pub fn reset(&mut self) {
        self.voice = None;
        for listener in &mut self.listeners {
            listener.reset();
        }
    }
    pub fn bind(&mut self, voice: VoiceId) {
        if self.voice != Some(voice) {
            self.reset();
            self.voice = Some(voice);
        }
    }
    pub fn configure(
        &mut self,
        spatial: &PreparedSpatialParams,
        mix: &ListenerMix<'_>,
        occlusion: &[Option<acacia_audio_spatial::OcclusionParams>; MAX_LISTENERS],
        rate: u32,
        mut custom: Option<&mut PreparedSpatializers>,
    ) -> [f32; MAX_LISTENERS] {
        let mut selected = 0u8;
        let mut gains = [0.0; MAX_LISTENERS];
        for (index, listener, weight) in mix.iter() {
            selected |= 1 << index;
            let state = &mut self.listeners[index];
            let renderer = custom
                .as_deref_mut()
                .map(|custom| custom.renderer_mut(index));
            state.configure(spatial, &listener.state, rate, renderer);
            if state.path_enabled && occlusion[index].is_none() {
                state.path_filter.reset();
            }
            state.path_enabled = occlusion[index].is_some();
            state
                .path_filter
                .configure(occlusion[index].unwrap_or_default(), rate);
            gains[index] = weight
                * listener.volume
                * acacia_audio_spatial::spatial::listeners::listener_gain(listener, spatial);
        }
        self.retain(selected, custom);
        gains
    }

    pub fn deactivate(&mut self, custom: Option<&mut PreparedSpatializers>) {
        self.retain(0, custom);
    }

    fn retain(&mut self, selected: u8, mut custom: Option<&mut PreparedSpatializers>) {
        for (index, state) in self.listeners.iter_mut().enumerate() {
            if selected & (1 << index) == 0 && state.active {
                state.reset();
                if let Some(custom) = custom.as_deref_mut() {
                    custom.renderer_mut(index).reset();
                }
            }
        }
    }

    pub fn tail_frames(
        &self,
        mix: &ListenerMix<'_>,
        custom: Option<&PreparedSpatializers>,
    ) -> usize {
        mix.iter()
            .map(|(index, _, _)| {
                custom.map_or_else(
                    || self.listeners[index].renderer.tail_frames(),
                    |custom| custom.renderer(index).tail_frames(),
                )
            })
            .max()
            .unwrap_or(0)
    }
}

impl SpatialListenerState {
    pub fn filter_sample(&mut self, sample: f32, channel: usize) -> f32 {
        let sample = self.filter.process(sample, channel);
        if self.path_enabled {
            self.path_filter.process(sample, channel)
        } else {
            sample
        }
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.renderer.reset();
        self.filter.reset();
        self.path_filter.reset();
        self.path_enabled = false;
    }

    fn configure(
        &mut self,
        spatial: &PreparedSpatialParams,
        listener: &ListenerState,
        rate: u32,
        renderer: Option<&mut dyn HrtfSpatializer>,
    ) {
        let direction =
            (spatial.position.as_dvec3() - listener.position.as_dvec3()).normalize_or_zero();
        let forward = listener.forward.as_dvec3().normalize_or_zero();
        let right = forward.cross(listener.up.as_dvec3()).normalize_or_zero();
        let up = right.cross(forward).normalize_or_zero();
        let azimuth = direction.dot(right).atan2(direction.dot(forward)) as f32;
        let elevation = direction.dot(up).clamp(-1.0, 1.0).asin() as f32;
        self.direction = glam::Vec3::new(
            direction.dot(right) as f32,
            direction.dot(up) as f32,
            direction.dot(forward) as f32,
        )
        .try_normalize()
        .unwrap_or(glam::Vec3::Z);
        renderer
            .unwrap_or(self.renderer.as_mut())
            .set_direction(azimuth, elevation);
        self.filter.configure(spatial.occlusion, rate);
        self.active = true;
    }
}

#[cfg(all(test, feature = "hrtf"))]
#[path = "../tests/spatial/hrtf_render.rs"]
mod hrtf_render_tests;
