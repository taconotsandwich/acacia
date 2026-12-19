//! Textures handed from a producer that renders them to a consumer that
//! samples them, on one device and without a CPU copy.
//!
//! Both sides submit to the device's one queue, so a frame published after
//! its render was submitted is complete for any later sampling submission.
//! A slot is written again only once the frames sampled from it are done.

use std::sync::{Arc, Mutex};

use acacia_rhi::{
    Extent3d, SubmissionId, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    TextureViewDescriptor,
};

use crate::api::{Texture, TextureView};
use crate::device::{GpuDevice, GpuDeviceId};
use crate::error::GpuError;

/// The most slots an exchange holds: one shown, one sampled, one written.
pub const MAX_TEXTURE_EXCHANGE_SLOTS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureExchangeDescriptor {
    pub label: &'static str,
    pub format: TextureFormat,
    /// Consumers sample every slot, so `TEXTURE_BINDING` is always added.
    pub usage: TextureUsages,
    /// Two or three. The latest frame is never written, so one slot would
    /// never be written again.
    pub slots: usize,
}

/// Creates an exchange whose slot textures are allocated on `gpu` as the
/// producer asks for them.
#[must_use]
pub fn texture_exchange(gpu: &GpuDevice, descriptor: TextureExchangeDescriptor) -> (TextureProducer, TextureConsumer) {
    exchange(
        gpu,
        (0..descriptor.slots).map(|_| Slot::default()).collect(),
        Some(descriptor),
    )
}

/// Creates an exchange over `textures`, one slot each, for frames written
/// into them elsewhere, such as by another process. No texture is ever
/// allocated or freed: the producer names the slot it publishes with
/// [`TextureProducer::acquire_slot`], once the frame in it is complete, and
/// asks [`TextureProducer::is_spare`] before letting a slot be written again.
#[must_use]
pub fn texture_exchange_over(gpu: &GpuDevice, textures: Vec<Texture>) -> (TextureProducer, TextureConsumer) {
    let slots = textures
        .into_iter()
        .map(|texture| {
            assert!(
                texture.usage().contains(TextureUsages::TEXTURE_BINDING),
                "consumers sample every slot of a texture exchange"
            );
            let view = slot_views(&texture);
            Slot {
                target: Some(SlotTarget { texture, view }),
                ..Slot::default()
            }
        })
        .collect();
    exchange(gpu, slots, None)
}

fn exchange(
    gpu: &GpuDevice,
    slots: Vec<Slot>,
    allocation: Option<TextureExchangeDescriptor>,
) -> (TextureProducer, TextureConsumer) {
    assert!(
        (2..=MAX_TEXTURE_EXCHANGE_SLOTS).contains(&slots.len()),
        "a texture exchange needs two or three slots, not {}",
        slots.len()
    );
    let shared = Arc::new(Mutex::new(Exchange {
        slots,
        latest: None,
        generation: 0,
    }));
    let producer = TextureProducer {
        gpu: gpu.clone(),
        allocation,
        shared: Arc::clone(&shared),
        writing: None,
        tickets: 0,
    };
    let consumer = TextureConsumer {
        gpu: gpu.clone(),
        shared,
    };
    (producer, consumer)
}

#[derive(Default)]
struct Slot {
    target: Option<SlotTarget>,
    generation: u64,
    /// The last submission that sampled a frame from this slot.
    sampled: Option<SubmissionId>,
    /// Handed to the consumer, which has not yet said which submission
    /// samples it.
    lent: bool,
}

/// The view or views of an exchange slot, derived from the texture's format.
#[derive(Clone, Debug)]
pub enum ExchangeView {
    Whole(TextureView),
    TwoPlane { luma: TextureView, chroma: TextureView },
}

impl ExchangeView {
    /// Returns the single view when this slot holds a single-plane format,
    /// returning `None` for two-plane slots.
    #[must_use]
    pub fn whole(&self) -> Option<&TextureView> {
        match self {
            Self::Whole(view) => Some(view),
            Self::TwoPlane { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SlotViewPlan {
    Whole(TextureViewDescriptor),
    TwoPlane {
        luma: TextureViewDescriptor,
        chroma: TextureViewDescriptor,
    },
}

fn plan_slot_views(format: TextureFormat) -> SlotViewPlan {
    match format {
        TextureFormat::Nv12 => SlotViewPlan::TwoPlane {
            luma: TextureViewDescriptor {
                format: Some(TextureFormat::R8Unorm),
                aspect: TextureAspect::Plane0,
                ..TextureViewDescriptor::default()
            },
            chroma: TextureViewDescriptor {
                format: Some(TextureFormat::Rg8Unorm),
                aspect: TextureAspect::Plane1,
                ..TextureViewDescriptor::default()
            },
        },
        _ => SlotViewPlan::Whole(TextureViewDescriptor::default()),
    }
}

fn slot_views(texture: &Texture) -> ExchangeView {
    match plan_slot_views(texture.format()) {
        SlotViewPlan::Whole(descriptor) => ExchangeView::Whole(texture.create_view(&descriptor)),
        SlotViewPlan::TwoPlane { luma, chroma } => ExchangeView::TwoPlane {
            luma: texture.create_view(&luma),
            chroma: texture.create_view(&chroma),
        },
    }
}

#[derive(Clone)]
struct SlotTarget {
    texture: Texture,
    view: ExchangeView,
}

impl SlotTarget {
    fn has_size(&self, width: u32, height: u32) -> bool {
        self.texture.width() == width && self.texture.height() == height
    }
}

struct Exchange {
    slots: Vec<Slot>,
    latest: Option<usize>,
    generation: u64,
}

impl Exchange {
    /// Whether a slot can be written without changing a frame that is shown
    /// or still being sampled.
    fn is_spare(&self, index: usize, completed: Option<SubmissionId>) -> bool {
        let slot = &self.slots[index];
        self.latest != Some(index) && !slot.lent && slot.sampled.is_none_or(|sampled| completed >= Some(sampled))
    }

    fn spare(&self, width: u32, height: u32, completed: Option<SubmissionId>) -> Option<usize> {
        let mut spare = (0..self.slots.len()).filter(|&index| self.is_spare(index, completed));
        let first = spare.clone().next()?;
        Some(
            spare
                .find(|&index| {
                    self.slots[index]
                        .target
                        .as_ref()
                        .is_some_and(|target| target.has_size(width, height))
                })
                .unwrap_or(first),
        )
    }
}

/// The side that renders frames. There is one producer per exchange.
pub struct TextureProducer {
    gpu: GpuDevice,
    /// How slot textures are made, or `None` for an exchange over textures
    /// it was given.
    allocation: Option<TextureExchangeDescriptor>,
    shared: Arc<Mutex<Exchange>>,
    /// The ticket and slot acquired last, until it is published.
    writing: Option<(u64, usize)>,
    tickets: u64,
}

impl SlotTarget {
    fn to_frame(&self, generation: u64, device: GpuDeviceId) -> ExchangeFrame {
        ExchangeFrame {
            texture: self.texture.clone(),
            view: self.view.clone(),
            width: self.texture.width(),
            height: self.texture.height(),
            format: match self.view {
                ExchangeView::TwoPlane { .. } => TextureFormat::Nv12,
                ExchangeView::Whole(_) => self.texture.format(),
            },
            generation,
            device,
        }
    }
}

/// A slot acquired for writing one frame.
pub struct ExchangeSlot {
    index: usize,
    ticket: u64,
    target: SlotTarget,
}

impl ExchangeSlot {
    #[must_use]
    pub fn index(&self) -> usize {
        self.index
    }

    #[must_use]
    pub fn texture(&self) -> &Texture {
        &self.target.texture
    }

    #[must_use]
    pub fn view(&self) -> &ExchangeView {
        &self.target.view
    }
}

impl TextureProducer {
    /// Acquires a slot to render a `width` by `height` frame into, or `None`
    /// when the frame should be skipped: the size is empty or every spare
    /// slot is still shown or sampled. An exchange over given textures only
    /// offers a slot of that size. A slot acquired earlier and never
    /// published is given up.
    pub fn acquire(&mut self, width: u32, height: u32) -> Result<Option<ExchangeSlot>, GpuError> {
        let completed = self.gpu.completed_submission()?;
        self.acquire_at(width, height, completed)
    }

    fn acquire_at(
        &mut self,
        width: u32,
        height: u32,
        completed: Option<SubmissionId>,
    ) -> Result<Option<ExchangeSlot>, GpuError> {
        self.writing = None;
        if width == 0 || height == 0 {
            return Ok(None);
        }
        let mut exchange = self.shared.lock().unwrap();
        let Some(index) = exchange.spare(width, height, completed) else {
            return Ok(None);
        };
        let slot = &mut exchange.slots[index];
        let target = match (&slot.target, self.allocation) {
            (Some(target), _) if target.has_size(width, height) => target.clone(),
            (_, Some(descriptor)) => {
                let target = self.create_target(descriptor, width, height)?;
                slot.target = Some(target.clone());
                target
            }
            (_, None) => return Ok(None),
        };
        slot.sampled = None;
        drop(exchange);
        Ok(Some(self.lend(index, target)))
    }

    /// Acquires slot `index`, whose texture holds a complete frame, to
    /// publish that frame, or `None` while the slot is shown, sampled or
    /// has no texture. A slot acquired earlier and never published is given
    /// up.
    pub fn acquire_slot(&mut self, index: usize) -> Result<Option<ExchangeSlot>, GpuError> {
        let completed = self.gpu.completed_submission()?;
        Ok(self.acquire_slot_at(index, completed))
    }

    fn acquire_slot_at(&mut self, index: usize, completed: Option<SubmissionId>) -> Option<ExchangeSlot> {
        self.writing = None;
        let mut exchange = self.shared.lock().unwrap();
        if !exchange.is_spare(index, completed) {
            return None;
        }
        let slot = &mut exchange.slots[index];
        let target = slot.target.clone()?;
        slot.sampled = None;
        drop(exchange);
        Some(self.lend(index, target))
    }

    /// Whether slot `index` may take a new frame: it is not shown, no
    /// sampling of it is pending and it is not acquired for writing.
    pub fn is_spare(&self, index: usize) -> Result<bool, GpuError> {
        let completed = self.gpu.completed_submission()?;
        Ok(self.is_spare_at(index, completed))
    }

    fn is_spare_at(&self, index: usize, completed: Option<SubmissionId>) -> bool {
        self.writing.is_none_or(|(_, writing)| writing != index)
            && self.shared.lock().unwrap().is_spare(index, completed)
    }

    fn lend(&mut self, index: usize, target: SlotTarget) -> ExchangeSlot {
        self.tickets += 1;
        self.writing = Some((self.tickets, index));
        ExchangeSlot {
            index,
            ticket: self.tickets,
            target,
        }
    }

    /// Shows the frame rendered into `slot` and returns its descriptor without
    /// yet marking it lent for sampling. Call it once the render is submitted.
    pub fn publish(&mut self, slot: ExchangeSlot) -> ExchangeFrame {
        assert_eq!(
            self.writing.take(),
            Some((slot.ticket, slot.index)),
            "only the slot acquired last can be published"
        );
        let mut exchange = self.shared.lock().unwrap();
        exchange.generation += 1;
        let generation = exchange.generation;
        let frame = slot.target.to_frame(generation, self.gpu.id());
        let published = &mut exchange.slots[slot.index];
        published.target = Some(slot.target);
        published.generation = generation;
        exchange.latest = Some(slot.index);
        frame
    }

    /// Frees every texture except the one shown, for a producer that will not
    /// render for a while. An exchange over given textures keeps them all.
    pub fn trim(&mut self) {
        if self.allocation.is_none() {
            return;
        }
        let mut exchange = self.shared.lock().unwrap();
        let latest = exchange.latest;
        for (index, slot) in exchange.slots.iter_mut().enumerate() {
            if latest != Some(index) {
                slot.target = None;
            }
        }
    }

    fn create_target(
        &self,
        descriptor: TextureExchangeDescriptor,
        width: u32,
        height: u32,
    ) -> Result<SlotTarget, GpuError> {
        let texture = self.gpu.create_texture(
            &TextureDescriptor::new(
                Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                descriptor.format,
                descriptor.usage | TextureUsages::TEXTURE_BINDING,
            )
            .with_label(descriptor.label),
        )?;
        let view = slot_views(&texture);
        Ok(SlotTarget { texture, view })
    }
}

/// The side that samples frames. Clones share one exchange and are meant to
/// travel to the code that records the sampling.
#[derive(Clone)]
pub struct TextureConsumer {
    gpu: GpuDevice,
    shared: Arc<Mutex<Exchange>>,
}

impl std::fmt::Debug for TextureConsumer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TextureConsumer")
            .field("device", &self.gpu.id())
            .finish_non_exhaustive()
    }
}

/// The latest published frame of an exchange.
#[derive(Clone, Debug)]
pub struct ExchangeFrame {
    pub texture: Texture,
    pub view: ExchangeView,
    pub width: u32,
    pub height: u32,
    pub format: TextureFormat,
    /// Grows by one with every published frame.
    pub generation: u64,
    /// The device the texture lives on. A consumer on another device cannot
    /// sample it.
    pub device: GpuDeviceId,
}

impl ExchangeFrame {
    /// A single NV12 image can be backed by a multiplanar texture or by
    /// two native textures sharing the same decoder-owned surface.
    #[must_use]
    pub fn is_nv12(&self) -> bool {
        let ExchangeView::TwoPlane { luma, chroma } = &self.view else {
            return false;
        };
        if self.format != TextureFormat::Nv12
            || luma.texture() != &self.texture
            || self.width != self.texture.width()
            || self.height != self.texture.height()
        {
            return false;
        }
        let uv = chroma.texture();
        match self.texture.format() {
            TextureFormat::Nv12 => uv == &self.texture,
            TextureFormat::R8Unorm => {
                uv.format() == TextureFormat::Rg8Unorm
                    && uv.shares_device_with(&self.texture)
                    && uv.width() == self.texture.width().div_ceil(2)
                    && uv.height() == self.texture.height().div_ceil(2)
            }
            _ => false,
        }
    }
}

#[cfg(target_os = "macos")]
impl GpuDevice {
    /// Import both planes without copying. This frame has one immutable
    /// slot. The decoder, not a TextureProducer, owns the backing pool.
    pub fn import_nv12_surface(
        &self,
        port: &acacia_rhi::MachSendRight,
        owner: Arc<dyn Send + Sync>,
        width: u32,
        height: u32,
    ) -> Result<(ExchangeFrame, TextureConsumer), GpuError> {
        let plane = |format, width, height| {
            let descriptor = TextureDescriptor::new(
                Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                format,
                TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
            );
            let raw = self.checked(self.raw_device().import_nv12_plane(&descriptor, port, owner.clone()))?;
            Ok::<_, GpuError>(self.shared_texture(raw, &descriptor))
        };
        let y = plane(TextureFormat::R8Unorm, width, height)?;
        let uv = plane(TextureFormat::Rg8Unorm, width.div_ceil(2), height.div_ceil(2))?;
        let target = SlotTarget {
            view: ExchangeView::TwoPlane {
                luma: y.create_view(&TextureViewDescriptor::default()),
                chroma: uv.create_view(&TextureViewDescriptor::default()),
            },
            texture: y,
        };
        let frame = target.to_frame(1, self.id());
        let consumer = TextureConsumer {
            gpu: self.clone(),
            shared: Arc::new(Mutex::new(Exchange {
                slots: vec![Slot {
                    target: Some(target),
                    generation: 1,
                    ..Slot::default()
                }],
                latest: Some(0),
                generation: 1,
            })),
        };
        Ok((frame, consumer))
    }
}

impl TextureConsumer {
    /// Returns the device that owns this exchange's textures.
    #[must_use]
    pub fn gpu(&self) -> &GpuDevice {
        &self.gpu
    }

    /// The latest published frame. Its slot is not written again until a
    /// later [`Self::mark_sampled`] reports the submission that samples it.
    #[must_use]
    pub fn latest(&self) -> Option<ExchangeFrame> {
        let mut exchange = self.shared.lock().unwrap();
        let latest = exchange.latest?;
        let slot = &mut exchange.slots[latest];
        let target = slot.target.as_ref()?;
        let frame = target.to_frame(slot.generation, self.gpu.id());
        slot.lent = true;
        Some(frame)
    }

    /// Marks the slot carrying `generation` as lent to a consumer that will
    /// report its sampling submission through [`Self::mark_sampled`].
    pub fn mark_lent(&self, generation: u64) {
        let mut exchange = self.shared.lock().unwrap();
        for slot in &mut exchange.slots {
            if slot.generation == generation {
                slot.lent = true;
                break;
            }
        }
    }

    /// Reports that `submission` samples the frame of `generation`. Older
    /// frames handed out and never reported count as sampled by it too:
    /// the queue completes it after anything submitted for them.
    pub fn mark_sampled(&self, generation: u64, submission: SubmissionId) {
        let mut exchange = self.shared.lock().unwrap();
        let mut marked = false;
        for slot in &mut exchange.slots {
            if slot.lent && slot.generation <= generation {
                slot.lent = false;
                slot.sampled = slot.sampled.max(Some(submission));
                marked = true;
            }
        }
        drop(exchange);
        if marked {
            self.gpu.track_completion(submission);
        }
    }
}

#[cfg(test)]
#[path = "tests/texture_exchange/mod.rs"]
mod tests;
