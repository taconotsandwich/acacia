//! The handle the game and the output share for one audio runtime.

#[cfg(not(target_arch = "wasm32"))]
use acacia_audio_mixer::mixer::reclaim::ReclaimReceiver;
use acacia_audio_mixer::mixer::runtime_update::RuntimeMailbox;
#[cfg(not(target_arch = "wasm32"))]
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[derive(Clone)]
pub struct RuntimeControlInner {
    pub memory: acacia_audio_core::AudioMemory,
    pub updates: Arc<RuntimeMailbox>,
    pub autoplay_resumed: Arc<AtomicBool>,
    pub output_selection_supported: Arc<AtomicBool>,
    pub generation: Arc<AtomicU64>,
    render: Arc<std::sync::Mutex<Option<acacia_audio_mixer::mixer::control::RenderResources>>>,
    output: Arc<std::sync::Mutex<std::sync::Weak<crate::output::OutputAccess>>>,
    render_waker: Arc<std::sync::Mutex<Option<std::task::Waker>>>,
    #[cfg(not(target_arch = "wasm32"))]
    streams: Arc<std::sync::Mutex<Option<Arc<acacia_audio_voice::stream::worker::StreamDriver>>>>,
}

#[derive(Clone)]
pub struct AudioRuntimeControl(pub Arc<RuntimeControlInner>);

impl std::ops::Deref for AudioRuntimeControl {
    type Target = RuntimeControlInner;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl AudioRuntimeControl {
    pub fn new(memory: acacia_audio_core::AudioMemory) -> Self {
        Self(Arc::new(RuntimeControlInner {
            memory,
            updates: Arc::new(RuntimeMailbox::default()),
            autoplay_resumed: Arc::new(AtomicBool::new(false)),
            output_selection_supported: Arc::new(AtomicBool::new(false)),
            generation: Arc::new(AtomicU64::new(0)),
            render: Arc::new(std::sync::Mutex::new(None)),
            output: Arc::default(),
            render_waker: Arc::default(),
            #[cfg(not(target_arch = "wasm32"))]
            streams: Arc::new(std::sync::Mutex::new(None)),
        }))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn stream_driver(
        &self,
        capacity: usize,
        diagnostics: AudioDiagnostics,
        reclaim_rx: ReclaimReceiver,
        clock: Arc<acacia_audio_clock::DspClock>,
        limits: acacia_audio_core::RenderLimits,
    ) -> Result<Arc<acacia_audio_voice::stream::worker::StreamDriver>, acacia_audio_core::AudioError> {
        let mut streams = self.streams.lock().expect("audio stream driver initialization");
        if let Some(driver) = streams.as_ref() {
            return Ok(Arc::clone(driver));
        }
        let driver = acacia_audio_voice::stream::worker::StreamDriver::new(
            capacity,
            diagnostics,
            reclaim_rx,
            clock,
            limits,
            &self.memory,
        )?;
        *streams = Some(Arc::clone(&driver));
        Ok(driver)
    }

    pub fn render_resources(&self) -> Option<acacia_audio_mixer::mixer::control::RenderResources> {
        self.render.lock().expect("audio render resources").clone()
    }

    pub fn output_access(&self) -> Option<Arc<crate::output::OutputAccess>> {
        self.output.lock().expect("audio output access").upgrade()
    }

    pub(crate) fn set_output_access(&self, output: &Arc<crate::output::OutputAccess>) {
        *self.output.lock().expect("audio output access") = Arc::downgrade(output);
    }

    pub fn render_waker(&self) -> Option<std::task::Waker> {
        self.render_waker.lock().expect("audio render waker").clone()
    }

    pub(crate) fn set_render_waker(&self, waker: std::task::Waker) {
        *self.render_waker.lock().expect("audio render waker") = Some(waker);
    }

    fn wake_render(&self) {
        let waker = self.render_waker();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn shutdown_streams(&self) {
        if let Some(driver) = self.streams.lock().expect("audio stream driver shutdown").take() {
            driver.shutdown();
        }
    }
    pub fn set_render_resources(&self, resources: acacia_audio_mixer::mixer::control::RenderResources) {
        *self.render.lock().expect("audio render resources") = Some(resources);
    }

    pub fn begin_generation(&self) -> u64 {
        let mut current = self.generation.load(Ordering::Acquire);
        loop {
            let next = current.wrapping_add(1).max(1);
            match self
                .generation
                .compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => {
                    self.wake_render();
                    return next;
                }
                Err(observed) => current = observed,
            }
        }
    }

    pub fn retire(&self, generation: u64) {
        let next = generation.wrapping_add(1).max(1);
        if self
            .generation
            .compare_exchange(generation, next, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            self.wake_render();
        }
    }
    pub fn current_generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub fn is_same_runtime(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.generation, &other.generation)
    }
}
