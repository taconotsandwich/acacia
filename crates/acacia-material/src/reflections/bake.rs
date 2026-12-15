use super::*;
use acacia_light3d::IblPrefilteredEnv;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Weak, mpsc};
use std::task::{Context, Poll, Waker};
use std::thread::ThreadId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReflectionBakeRequestError {
    RequestIdsExhausted,
}

impl std::fmt::Display for ReflectionBakeRequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RequestIdsExhausted => f.write_str("reflection bake request IDs exhausted"),
        }
    }
}

impl std::error::Error for ReflectionBakeRequestError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReflectionBakeError {
    Cancelled,
    Failed(String),
}

#[derive(Debug)]
pub enum ReflectionBakeEvent {
    FacesCompleted(u8),
    Finished(Result<ReflectionProbeData, ReflectionBakeError>),
}

/// A request stays on the canonical render thread through capture, filtering and readback.
pub struct ReflectionBakeTicket {
    pub id: u64,
    pub events: mpsc::Receiver<ReflectionBakeEvent>,
    cancel: Arc<AtomicBool>,
}

impl ReflectionBakeTicket {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl Drop for ReflectionBakeTicket {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub(super) struct PendingBake {
    pub entity: Entity,
    pub events: mpsc::Sender<ReflectionBakeEvent>,
    pub cancel: Arc<AtomicBool>,
}

impl PendingBake {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }

    pub fn finish(self, result: Result<ReflectionProbeData, ReflectionBakeError>) {
        let _ = self.events.send(ReflectionBakeEvent::Finished(result));
    }
}

#[derive(Default)]
pub struct ReflectionBakeRequests {
    next_id: u64,
    pending: VecDeque<PendingBake>,
}
impl Resource for ReflectionBakeRequests {}

impl ReflectionBakeRequests {
    pub fn request(&mut self, entity: Entity) -> Result<ReflectionBakeTicket, ReflectionBakeRequestError> {
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or(ReflectionBakeRequestError::RequestIdsExhausted)?;
        let (events, receiver) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.pending.push_back(PendingBake {
            entity,
            events,
            cancel: Arc::clone(&cancel),
        });
        Ok(ReflectionBakeTicket {
            id: self.next_id,
            events: receiver,
            cancel,
        })
    }
}

pub(super) fn take_requests(world: &mut World) -> VecDeque<PendingBake> {
    world
        .get_resource_mut::<ReflectionBakeRequests>()
        .map(|requests| std::mem::take(&mut requests.pending))
        .unwrap_or_default()
}

pub(super) fn fail_queued(world: &mut World, error: &str) {
    for request in take_requests(world) {
        request.finish(Err(ReflectionBakeError::Failed(error.to_string())));
    }
}

#[derive(Debug)]
pub(super) enum ReflectionBakeReadbackError {
    WrongThread,
    AlreadyRetired,
    Unavailable,
    Gpu(acacia_gpu::GpuError),
    InvalidProbeData(&'static str),
}

impl std::fmt::Display for ReflectionBakeReadbackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongThread => f.write_str("Reflection bake readback changed render threads."),
            Self::AlreadyRetired => f.write_str("Reflection bake readback is already retired."),
            Self::Unavailable => f.write_str("Reflection bake readback is unavailable."),
            Self::Gpu(error) => error.fmt(f),
            Self::InvalidProbeData(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ReflectionBakeReadbackError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Gpu(error) => Some(error),
            _ => None,
        }
    }
}

impl From<acacia_gpu::GpuError> for ReflectionBakeReadbackError {
    fn from(error: acacia_gpu::GpuError) -> Self {
        Self::Gpu(error)
    }
}

type ReadbackFuture = Pin<Box<dyn Future<Output = Result<ReflectionProbeData, ReflectionBakeReadbackError>>>>;

struct LocalReadback {
    lifetime: Weak<()>,
    future: ReadbackFuture,
}

thread_local! {
    static READBACKS: RefCell<Vec<Option<LocalReadback>>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn retire_readbacks() {
    READBACKS.with(|readbacks| {
        let mut readbacks = readbacks.borrow_mut();
        for slot in readbacks.iter_mut() {
            if slot.as_ref().is_some_and(|task| task.lifetime.strong_count() == 0) {
                *slot = None;
            }
        }
        while readbacks.last().is_some_and(Option::is_none) {
            let _ = readbacks.pop();
        }
    });
}

pub(super) struct Readback {
    owner: ThreadId,
    slot: Option<usize>,
    _lifetime: Arc<()>,
}

impl Drop for Readback {
    fn drop(&mut self) {
        if self.owner != std::thread::current().id() {
            return;
        }
        if let Some(slot) = self.slot.take() {
            let _ = READBACKS.try_with(|readbacks| {
                if let Some(value) = readbacks.borrow_mut().get_mut(slot) {
                    *value = None;
                }
            });
        }
    }
}

impl Readback {
    fn retain(future: ReadbackFuture) -> Self {
        retire_readbacks();
        let lifetime = Arc::new(());
        let slot = READBACKS.with(|readbacks| {
            let mut readbacks = readbacks.borrow_mut();
            let slot = readbacks.iter().position(Option::is_none).unwrap_or(readbacks.len());
            let task = Some(LocalReadback {
                lifetime: Arc::downgrade(&lifetime),
                future,
            });
            if slot == readbacks.len() {
                readbacks.push(task);
            } else {
                readbacks[slot] = task;
            }
            slot
        });
        Self {
            owner: std::thread::current().id(),
            slot: Some(slot),
            _lifetime: lifetime,
        }
    }

    pub(super) fn poll(&mut self) -> Poll<Result<ReflectionProbeData, ReflectionBakeReadbackError>> {
        if self.owner != std::thread::current().id() {
            return Poll::Ready(Err(ReflectionBakeReadbackError::WrongThread));
        }
        let Some(slot) = self.slot else {
            return Poll::Ready(Err(ReflectionBakeReadbackError::AlreadyRetired));
        };
        let result = READBACKS.with(|readbacks| {
            let mut readbacks = readbacks.borrow_mut();
            let Some(task) = readbacks.get_mut(slot).and_then(Option::as_mut) else {
                return Poll::Ready(Err(ReflectionBakeReadbackError::Unavailable));
            };
            task.future.as_mut().poll(&mut Context::from_waker(Waker::noop()))
        });
        if result.is_ready() {
            self.slot = None;
            READBACKS.with(|readbacks| readbacks.borrow_mut()[slot] = None);
        }
        result
    }

    pub(super) fn start(gpu: &GpuDevice, image: &IblPrefilteredEnv) -> Result<Self, ReflectionBakeReadbackError> {
        use acacia_light3d::{PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT};
        let mut size = 0u64;
        let mut levels = Vec::new();
        for mip in 0..PREFILTER_MIP_COUNT {
            let edge = PREFILTER_BASE_SIZE >> mip;
            let row = (edge * 8).div_ceil(acacia_rhi::COPY_BYTES_PER_ROW_ALIGNMENT)
                * acacia_rhi::COPY_BYTES_PER_ROW_ALIGNMENT;
            levels.push((mip, edge, row, size));
            size += u64::from(row) * u64::from(edge) * 6;
        }
        let staging = gpu.create_buffer(&acacia_rhi::BufferDescriptor::labeled(
            "reflection bake readback",
            size,
            acacia_rhi::BufferUsages::COPY_DST | acacia_rhi::BufferUsages::MAP_READ,
        ))?;
        let mut encoder = gpu.create_command_encoder(&api::CommandEncoderDescriptor {
            label: Some("reflection bake readback"),
        });
        for &(mip, edge, row, offset) in &levels {
            encoder.copy_texture_to_buffer(
                api::TexelCopyTextureInfo {
                    texture: &image.texture,
                    mip_level: mip,
                    origin: acacia_rhi::Origin3d::default(),
                    aspect: acacia_rhi::TextureAspect::All,
                },
                api::TexelCopyBufferInfo {
                    buffer: &staging,
                    layout: acacia_rhi::BufferDataLayout {
                        offset,
                        bytes_per_row: Some(row),
                        rows_per_image: Some(edge),
                    },
                },
                acacia_rhi::Extent3d {
                    width: edge,
                    height: edge,
                    depth_or_array_layers: 6,
                },
            );
        }
        let submission = gpu.submit(encoder.finish())?;
        let gpu = gpu.clone();
        let future = Box::pin(async move {
            let bytes = gpu.read_buffer(&staging, 0..size, Some(submission)).await?;
            let mut channels = Vec::new();
            for (_, edge, row, offset) in levels {
                let end = offset as usize + row as usize * edge as usize * 6;
                for source in bytes[offset as usize..end].chunks_exact(row as usize) {
                    for half in source[..edge as usize * 8].as_chunks::<2>().0 {
                        channels.push(u16::from_le_bytes([half[0], half[1]]));
                    }
                }
            }
            ReflectionProbeData::new(PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT, channels)
                .map_err(ReflectionBakeReadbackError::InvalidProbeData)
        });
        Ok(Self::retain(future))
    }
}

#[cfg(test)]
#[path = "../tests/reflections/bake.rs"]
mod tests;
