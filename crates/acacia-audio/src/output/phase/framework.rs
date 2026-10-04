use std::cell::Cell;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use acacia_dylib::DynamicLibrary;
use block2::{Block, RcBlock};
use objc2::msg_send;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2_avf_audio::AVAudioFormat;
use objc2_core_audio_types::{AudioBufferList, AudioTimeStamp};
use objc2_foundation::{NSDictionary, NSError, NSString, ns_string};

pub(crate) type RenderHandler =
    dyn Fn(*mut Bool, *const AudioTimeStamp, u32, *mut AudioBufferList) -> i32;
pub(crate) type RenderBlock = Block<RenderHandler>;

static FRAMEWORK: OnceLock<Result<DynamicLibrary, String>> = OnceLock::new();

fn load() -> Result<(), String> {
    // Keep the framework loaded for process lifetime: Objective-C classes and
    // callbacks may outlive an individual stream. Runtime loading also leaves
    // older supported OS versions able to use CoreAudio without loading PHASE.
    FRAMEWORK
        .get_or_init(|| {
            let path = Path::new("/System/Library/Frameworks/PHASE.framework/PHASE");
            // SAFETY: the system PHASE framework only registers Objective-C
            // classes when loaded; it runs no initializers that need setup here.
            unsafe { DynamicLibrary::load(path) }
                .map_err(|error| format!("PHASE framework unavailable: {error}"))
        })
        .as_ref()
        .map(|_| ())
        .map_err(Clone::clone)
}

pub(crate) fn available() -> bool {
    objc2::rc::autoreleasepool(|_| {
        load().is_ok() && AnyClass::get(c"PHASEPullStreamNodeDefinition").is_some()
    })
}

fn class(name: &std::ffi::CStr) -> Result<&'static AnyClass, String> {
    AnyClass::get(name).ok_or_else(|| format!("PHASE class {name:?} unavailable on this OS"))
}

struct Status {
    live: AtomicBool,
    prepared: AtomicI32,
    failed: AtomicI32,
    wake_failure: Box<dyn Fn() + Send + Sync>,
}

impl Status {
    fn fail(&self, reason: i32) {
        if self.live.load(Ordering::Acquire)
            && self
                .failed
                .compare_exchange(0, reason, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            (self.wake_failure)();
        }
    }
}

pub(crate) struct Stream {
    engine: Retained<AnyObject>,
    event: Retained<AnyObject>,
    status: Arc<Status>,
    started: Cell<bool>,
}

impl Stream {
    pub(crate) fn open(
        format: &AVAudioFormat,
        render: &RenderBlock,
        wake_failure: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        objc2::rc::autoreleasepool(|_| {
            load()?;
            let pull = class(c"PHASEPullStreamNodeDefinition")?;
            // SAFETY: the format is immutable and is read on the output owner.
            if !unsafe { format.isStandard() } {
                return Err("PHASE requires planar Float32 PCM".into());
            }
            // SAFETY: as above, a read of the immutable format's layout.
            let layout = unsafe { format.channelLayout() }
                .ok_or("PHASE channel mixer requires an explicit channel layout")?;
            let engine_class = class(c"PHASEEngine")?;
            let mixer_class = class(c"PHASEChannelMixerDefinition")?;
            let event_class = class(c"PHASESoundEvent")?;
            // SAFETY: these signatures (here and in the sends below) are the
            // public PHASE SDK declarations. NSInteger is isize, and each init
            // consumes its newly allocated object.
            let engine: Option<Retained<AnyObject>> = unsafe {
                let allocated: Allocated<AnyObject> = msg_send![engine_class, alloc];
                msg_send![allocated, initWithUpdateMode: 0isize]
            };
            let engine = engine.ok_or("PHASE engine creation failed")?;
            // SAFETY: public SDK initializer; `layout` outlives the call.
            let mixer: Option<Retained<AnyObject>> = unsafe {
                let allocated: Allocated<AnyObject> = msg_send![mixer_class, alloc];
                msg_send![allocated, initWithChannelLayout: &*layout]
            };
            let mixer = mixer.ok_or("PHASE rejected the channel mixer layout")?;
            // SAFETY: public SDK initializer; mixer and format outlive the call.
            let definition: Option<Retained<AnyObject>> = unsafe {
                let allocated: Allocated<AnyObject> = msg_send![pull, alloc];
                msg_send![allocated, initWithMixerDefinition: &*mixer,
                format: format, identifier: ns_string!("acacia-stream")]
            };
            let definition = definition.ok_or("PHASE pull stream definition failed")?;
            // SAFETY: public SDK BOOL setter on the live definition.
            unsafe {
                let _: () = msg_send![&*definition, setNormalize: false];
            }
            // SAFETY: public SDK getter returning the engine's retained registry.
            let registry: Retained<AnyObject> = unsafe { msg_send![&*engine, assetRegistry] };
            let mut error: Option<Retained<NSError>> = None;
            // SAFETY: public SDK registration; `error` is a valid out pointer.
            let asset: Option<Retained<AnyObject>> = unsafe {
                msg_send![&*registry, registerSoundEventAssetWithRootNode: &*definition,
                identifier: ns_string!("acacia-output"), error: &mut error]
            };
            asset.ok_or_else(|| format!("PHASE stream registration failed: {error:?}"))?;
            // SAFETY: public SDK initializer; `error` is a valid out pointer.
            let event: Option<Retained<AnyObject>> = unsafe {
                let allocated: Allocated<AnyObject> = msg_send![event_class, alloc];
                msg_send![allocated, initWithEngine: &*engine,
                assetIdentifier: ns_string!("acacia-output"), error: &mut error]
            };
            let event = event.ok_or_else(|| format!("PHASE event creation failed: {error:?}"))?;
            let nodes: Retained<NSDictionary<NSString, AnyObject>> =
                // SAFETY: public SDK getter returning an NSString-keyed dictionary.
                unsafe { msg_send![&*event, pullStreamNodes] };
            let node = nodes
                .objectForKey(ns_string!("acacia-stream"))
                .ok_or("PHASE did not create the pull stream")?;
            // SAFETY: PHASE retains the heap block before preparation. The caller's
            // captures own all callback storage and remain valid until PHASE
            // releases it.
            unsafe {
                let _: () = msg_send![&*node, setRenderBlock: render];
            }
            Ok(Self {
                engine,
                event,
                status: Arc::new(Status {
                    live: AtomicBool::new(true),
                    prepared: AtomicI32::new(-1),
                    failed: AtomicI32::new(0),
                    wake_failure: Box::new(wake_failure),
                }),
                started: Cell::new(false),
            })
        })
    }

    pub(crate) fn play(&self) -> Result<(), String> {
        objc2::rc::autoreleasepool(|_| {
            if self.status.failed.load(Ordering::Acquire) != 0 {
                return Err("PHASE event failed; rebuild the output stream".into());
            }
            let mut error: Option<Retained<NSError>> = None;
            let started: bool =
                // SAFETY: engine/event lifecycle calls are serialized on the owner.
                unsafe { msg_send![&*self.engine, startAndReturnError: &mut error] };
            if !started {
                return Err(format!("PHASE engine start failed: {error:?}"));
            }
            if !self.started.replace(true) {
                let prepared_status = self.status.clone();
                let prepared = RcBlock::new(move |reason: isize| {
                    prepared_status
                        .prepared
                        .store(reason as i32, Ordering::Release);
                    if reason != 1 {
                        prepared_status.fail(1);
                    }
                });
                let completion_status = self.status.clone();
                let completion = RcBlock::new(move |_: isize| {
                    // A pull stream is indefinite. Any unsolicited completion means
                    // that the live output no longer consumes the mixer.
                    completion_status.fail(2);
                });
                // SAFETY: owner-serialized lifecycle calls; PHASE copies both
                // completion blocks before returning.
                unsafe {
                    let _: () = msg_send![&*self.event, prepareWithCompletion: &*prepared];
                    let _: () = msg_send![&*self.event, startWithCompletion: &*completion];
                }
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                let failed = self.status.failed.load(Ordering::Acquire);
                if failed != 0 {
                    return Err(format!("PHASE event failed during startup ({failed})"));
                }
                // SAFETY: public SDK NSInteger getter on the live event.
                let rendering: isize = unsafe { msg_send![&*self.event, renderingState] };
                if self.status.prepared.load(Ordering::Acquire) == 1 && rendering == 1 {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    self.status.fail(3);
                    return Err("PHASE event startup timed out".into());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        })
    }

    pub(crate) fn pause(&self) {
        // Pausing the engine keeps the indefinite event and callback storage.
        objc2::rc::autoreleasepool(|_| {
            // SAFETY: owner-serialized lifecycle call on the live engine.
            unsafe {
                let _: () = msg_send![&*self.engine, pause];
            }
        });
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.status.live.store(false, Ordering::Release);
        // Late completions retain Status and observe live=false. PHASE retains
        // callback storage independently, so teardown cannot leave a dangling block.
        objc2::rc::autoreleasepool(|_| {
            // SAFETY: owner-serialized teardown of the live event and engine.
            unsafe {
                let _: () = msg_send![&*self.event, stopAndInvalidate];
                let _: () = msg_send![&*self.engine, stop];
            }
        });
    }
}
