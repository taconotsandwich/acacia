//! The textures a play session presents its frames into, which the Game
//! View makes on its own device and shares with the session. The session
//! copies each frame it draws into a slot's texture on its GPU, and the Game
//! View samples it there: no frame goes through memory, and neither side
//! waits on the other's GPU.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use acacia_editor::play::FrameDescriptor;
use acacia_editor::play::frame_handles::{FRAME_SLOT_USAGE, SharedTextureMemory};
use acacia_editor::play::frame_ring::{FRAME_RING_SLOTS, FrameRing};
use acacia_editor::session::FrameSlotExporter;
use acacia_gpu::api::{Texture, TextureDescriptor};
use acacia_gpu::{
    GpuDevice, GpuError, TextureConsumer, TextureDimension, TextureProducer, texture_exchange_over,
};

use super::ViewportRenderer;

impl ViewportRenderer {
    /// What makes the slot textures of the rings Play presents into, on the
    /// device this renderer samples them with.
    pub fn frame_slot_exporter(&self) -> Option<Arc<dyn FrameSlotExporter>> {
        let gpu = self.app.world.get_resource::<GpuDevice>()?.clone();
        Some(Arc::new(GameViewFrameSlots {
            gpu,
            exported: self.exported_slots.clone(),
        }))
    }
}

/// Makes the slot textures of a ring on the GPU on the Game View's device,
/// and keeps them where the renderer finds them by the ring.
struct GameViewFrameSlots {
    gpu: GpuDevice,
    exported: ExportedSlots,
}

impl fmt::Debug for GameViewFrameSlots {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GameViewFrameSlots")
            .finish_non_exhaustive()
    }
}

impl FrameSlotExporter for GameViewFrameSlots {
    fn export(&self, frame: FrameDescriptor) -> Result<Vec<SharedTextureMemory>, String> {
        let descriptor = slot_descriptor(frame);
        let mut textures = Vec::with_capacity(FRAME_RING_SLOTS);
        let mut memories = Vec::with_capacity(FRAME_RING_SLOTS);
        for _ in 0..FRAME_RING_SLOTS {
            let (texture, memory) = self
                .gpu
                .create_shared_texture(&descriptor)
                .map_err(|error| format!("the editor cannot share a frame texture: {error}"))?;
            textures.push(texture);
            memories.push(memory);
        }
        self.exported.keep(SlotTextures {
            descriptor: frame,
            textures,
        });
        Ok(memories)
    }
}

/// The slot textures the renderer's exporters made, by ring, until the
/// renderer shows a newer ring.
#[derive(Clone, Default)]
pub(super) struct ExportedSlots(Arc<Mutex<Vec<Arc<SlotTextures>>>>);

impl ExportedSlots {
    fn lock(&self) -> MutexGuard<'_, Vec<Arc<SlotTextures>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn keep(&self, textures: SlotTextures) {
        self.lock().push(Arc::new(textures));
    }

    /// The textures made for the ring `descriptor` names, if they were. The
    /// textures of older rings go, as the renderer shows no ring older than
    /// one it shows.
    pub(super) fn for_ring(&self, descriptor: FrameDescriptor) -> Option<Arc<SlotTextures>> {
        let mut exported = self.lock();
        exported.retain(|textures| textures.descriptor.generation() >= descriptor.generation());
        exported
            .iter()
            .find(|textures| textures.descriptor == descriptor)
            .cloned()
    }
}

/// The texture behind each slot of a `width` x `height` ring on the GPU. The
/// session imports the memory with the same.
fn slot_descriptor(descriptor: FrameDescriptor) -> TextureDescriptor<'static> {
    TextureDescriptor {
        label: Some("play frame slot"),
        size: descriptor.texture_size(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: descriptor.texture_format(),
        usage: FRAME_SLOT_USAGE,
        view_formats: &[],
    }
}

/// The textures behind the slots of one ring, in slot order, as
/// [`GameViewFrameSlots`] made them.
pub(super) struct SlotTextures {
    descriptor: FrameDescriptor,
    textures: Vec<Texture>,
}

/// The exchange that publishes the frames of one ring on the GPU in the
/// slot textures they landed in.
pub(super) struct SharedSlots {
    descriptor: FrameDescriptor,
    producer: TextureProducer,
    consumer: TextureConsumer,
    /// The slots of the ring the Game View claimed, until they are neither
    /// shown nor sampled any more.
    held: Vec<usize>,
}

impl SharedSlots {
    pub(super) fn new(
        gpu: &GpuDevice,
        descriptor: FrameDescriptor,
        textures: &SlotTextures,
    ) -> Option<Self> {
        if textures.descriptor != descriptor {
            return None;
        }
        let (producer, consumer) = texture_exchange_over(gpu, textures.textures.clone());
        Some(Self {
            descriptor,
            producer,
            consumer,
            held: Vec::with_capacity(FRAME_RING_SLOTS),
        })
    }

    /// The frame descriptor of the ring whose slots these are.
    pub(super) fn descriptor(&self) -> FrameDescriptor {
        self.descriptor
    }

    pub(super) fn consumer(&self) -> &TextureConsumer {
        &self.consumer
    }

    /// Publish the newest frame of `ring` above `shown` and return its
    /// sequence, or `None` while there is none, then hand the session back
    /// every slot the Game View no longer shows or samples. The frame shown
    /// before goes back as soon as it is spare, so the Game View holds one
    /// slot between frames and the session always has one to draw into.
    pub(super) fn publish_newest(
        &mut self,
        ring: &FrameRing,
        shown: u64,
    ) -> Result<Option<u64>, GpuError> {
        let published = self.claim_newest(ring, shown)?;
        self.hand_back_spare(ring)?;
        Ok(published)
    }

    /// Publish the newest frame of `ring` above `shown` in its slot.
    fn claim_newest(&mut self, ring: &FrameRing, shown: u64) -> Result<Option<u64>, GpuError> {
        let Some((slot, sequence)) = ring.claim_read(shown) else {
            return Ok(None);
        };
        // The session writes only slots handed back, so a claimed slot is
        // always spare here; one that is not goes back unshown.
        match self.producer.acquire_slot(slot) {
            Ok(Some(lent)) => {
                self.producer.publish(lent);
                self.held.push(slot);
                Ok(Some(sequence))
            }
            Ok(None) => {
                ring.release_slot(slot);
                Ok(None)
            }
            Err(error) => {
                ring.release_slot(slot);
                Err(error)
            }
        }
    }

    /// Hand the session back every slot the Game View no longer shows or
    /// samples.
    fn hand_back_spare(&mut self, ring: &FrameRing) -> Result<(), GpuError> {
        let mut index = 0;
        while index < self.held.len() {
            let slot = self.held[index];
            if self.producer.is_spare(slot)? {
                ring.release_slot(slot);
                self.held.swap_remove(index);
            } else {
                index += 1;
            }
        }
        Ok(())
    }
}
