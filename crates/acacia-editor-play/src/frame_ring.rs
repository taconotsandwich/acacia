//! The shared-memory ring that carries rendered frames from the play child to
//! the editor, beside the line-framed control wire rather than through it.
//!
//! The editor creates the ring file, readable by its user alone, and both
//! processes map it; the file goes once both have, so a crash leaves none
//! behind. The header -- identity, frame shape, where the slots' pixels live
//! and one atomic state and sequence per slot -- sits on its own page. The
//! pixels follow it in the file, or live in one shared GPU texture per slot
//! that both processes map; either way the handshake is the same. Neither
//! side ever waits on the other: the child skips a frame when no slot is free,
//! and the editor shows the newest frame it has not shown yet.
//!
//! Each side changes a slot's state only once its own work on the slot is
//! done: the child marks a slot Ready once its GPU has finished copying or
//! reading the frame into it, and the editor marks it Free once its own
//! sampling of it has finished.

use std::fs::OpenOptions;
use std::io;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use memmap2::MmapRaw;
use serde::{Deserialize, Serialize};

/// Slots in every ring: one the editor reads, one holding the newest frame,
/// and one the child writes.
pub const FRAME_RING_SLOTS: usize = 3;

const MAGIC: [u8; 8] = *b"ACAFRING";
const VERSION: u32 = 2;
// Rows start where a GPU buffer copy wants them, so a readback lands in a slot
// as one copy with no repacking.
const ROW_ALIGNMENT: u32 = 256;
const BYTES_PER_PIXEL: u32 = 4;
const STORAGE_OFFSET: usize = 4096;

const FREE: u32 = 0;
const WRITING: u32 = 1;
const READY: u32 = 2;
const READING: u32 = 3;

/// Pixel layout of every slot in a ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameFormat {
    Rgba8UnormSrgb,
}

impl FrameFormat {
    fn code(self) -> u32 {
        match self {
            Self::Rgba8UnormSrgb => 1,
        }
    }

    fn from_code(code: u32) -> Option<Self> {
        (code == 1).then_some(Self::Rgba8UnormSrgb)
    }
}

/// Where the pixels of a ring's slots live.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum FrameStorage {
    /// In the ring file, after the header: the child reads each frame back
    /// into its slot, and the editor uploads it.
    Memory,
    /// In one GPU texture per slot that both processes map; the ring file
    /// holds the header alone. The child copies each frame into its slot on
    /// its GPU, and the editor samples it there.
    Gpu,
}

impl FrameStorage {
    fn code(self) -> u32 {
        match self {
            Self::Memory => 1,
            Self::Gpu => 2,
        }
    }

    fn from_code(code: u32) -> Option<Self> {
        match code {
            1 => Some(Self::Memory),
            2 => Some(Self::Gpu),
            _ => None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FrameRingError {
    #[error("frame ring io failed: {0}")]
    Io(#[from] io::Error),
    #[error("file is not a frame ring")]
    NotARing,
    #[error("frame ring version {found} is not {VERSION}")]
    Version { found: u32 },
    #[error("frame ring format {found} is unknown")]
    Format { found: u32 },
    #[error("frame ring storage {found} is unknown")]
    Storage { found: u32 },
    #[error("frame ring is generation {found}, expected {expected}")]
    Generation { expected: u64, found: u64 },
    #[error("frame ring of {width}x{height} pixels cannot be laid out")]
    Size { width: u32, height: u32 },
    #[error("frame ring is {found} bytes, its layout needs {expected}")]
    Truncated { expected: u64, found: u64 },
}

#[repr(C)]
struct SlotHeader {
    state: AtomicU32,
    reserved: u32,
    sequence: AtomicU64,
}

// Everything but the atomics is written once, before the child learns the
// ring's path, and never again.
#[repr(C)]
struct RingHeader {
    magic: [u8; 8],
    version: u32,
    format: u32,
    generation: u64,
    width: u32,
    height: u32,
    row_stride: u32,
    slot_count: u32,
    storage: u32,
    reserved: u32,
    newest_ready: AtomicU64,
    slots: [SlotHeader; FRAME_RING_SLOTS],
}

const _: () = assert!(size_of::<RingHeader>() <= STORAGE_OFFSET);

/// The directory the editor makes rings in: on Linux the user's runtime
/// directory when the session has one, which only the user can enter and
/// which lives in memory, and the temporary directory otherwise.
pub fn ring_directory() -> PathBuf {
    #[cfg(target_os = "linux")]
    if let Some(directory) = runtime_directory(std::env::var_os("XDG_RUNTIME_DIR")) {
        return directory;
    }
    std::env::temp_dir()
}

/// The runtime directory `XDG_RUNTIME_DIR` names. The spec has a relative
/// one ignored.
#[cfg(target_os = "linux")]
pub(crate) fn runtime_directory(value: Option<std::ffi::OsString>) -> Option<PathBuf> {
    value
        .map(PathBuf::from)
        .filter(|directory| directory.is_absolute())
}

/// One side's mapping of a ring.
///
/// Exactly one producer (the child) and one consumer (the editor) use a ring.
/// The mapping that created the file removes it once the peer maps the ring
/// too, or when dropped; a peer that still maps it keeps its pages until it
/// drops its own mapping.
#[derive(Debug)]
pub struct FrameRing {
    map: MmapRaw,
    generation: u64,
    width: u32,
    height: u32,
    row_stride: u32,
    storage: FrameStorage,
    slot_len: usize,
    created: Option<PathBuf>,
}

impl FrameRing {
    /// Creates a new ring file at `path` and maps it. An existing file is never
    /// replaced. A ring whose pixels live in GPU textures holds no slot
    /// bytes.
    pub fn create(
        path: &Path,
        generation: u64,
        width: u32,
        height: u32,
        storage: FrameStorage,
    ) -> Result<Self, FrameRingError> {
        let (row_stride, slot_len) = layout(width, height, storage)?;
        let len = STORAGE_OFFSET + slot_len * FRAME_RING_SLOTS;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        // Only the user the editor runs as may read the frames or write them.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(path)?;
        file.set_len(len as u64)?;
        let map = MmapRaw::map_raw(&file)?;
        let header = RingHeader {
            magic: MAGIC,
            version: VERSION,
            format: FrameFormat::Rgba8UnormSrgb.code(),
            generation,
            width,
            height,
            row_stride,
            slot_count: FRAME_RING_SLOTS as u32,
            storage: storage.code(),
            reserved: 0,
            newest_ready: AtomicU64::new(0),
            slots: std::array::from_fn(|_| SlotHeader {
                state: AtomicU32::new(FREE),
                reserved: 0,
                sequence: AtomicU64::new(0),
            }),
        };
        // SAFETY: the mapping is at least STORAGE_OFFSET bytes, page aligned,
        // and no other process maps a file this call just created.
        unsafe { map.as_mut_ptr().cast::<RingHeader>().write(header) };
        Ok(Self {
            map,
            generation,
            width,
            height,
            row_stride,
            storage,
            slot_len,
            created: Some(path.to_path_buf()),
        })
    }

    /// Maps the ring the editor created at `path`, refusing any file that is
    /// not a ring of this version and of the expected generation.
    pub fn open(path: &Path, generation: u64) -> Result<Self, FrameRingError> {
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        let found = file.metadata()?.len();
        if found < STORAGE_OFFSET as u64 {
            return Err(FrameRingError::NotARing);
        }
        let map = MmapRaw::map_raw(&file)?;
        // SAFETY: the mapping holds at least STORAGE_OFFSET bytes and is page
        // aligned, and only the header's atomics change after creation.
        let header = unsafe { &*map.as_ptr().cast::<RingHeader>() };
        if header.magic != MAGIC {
            return Err(FrameRingError::NotARing);
        }
        if header.version != VERSION {
            return Err(FrameRingError::Version {
                found: header.version,
            });
        }
        if FrameFormat::from_code(header.format).is_none() {
            return Err(FrameRingError::Format {
                found: header.format,
            });
        }
        if header.slot_count as usize != FRAME_RING_SLOTS {
            return Err(FrameRingError::NotARing);
        }
        if header.generation != generation {
            return Err(FrameRingError::Generation {
                expected: generation,
                found: header.generation,
            });
        }
        let storage = FrameStorage::from_code(header.storage).ok_or(FrameRingError::Storage {
            found: header.storage,
        })?;
        let (row_stride, slot_len) = layout(header.width, header.height, storage)?;
        if header.row_stride != row_stride {
            return Err(FrameRingError::NotARing);
        }
        let expected = (STORAGE_OFFSET + slot_len * FRAME_RING_SLOTS) as u64;
        if found < expected {
            return Err(FrameRingError::Truncated { expected, found });
        }
        Ok(Self {
            generation,
            width: header.width,
            height: header.height,
            row_stride,
            storage,
            slot_len,
            map,
            created: None,
        })
    }

    /// Removes the file of a ring this mapping created, once the peer maps
    /// the ring too. Both mappings keep the ring. A file that cannot go now
    /// goes when this mapping drops.
    pub fn unlink(&mut self) -> io::Result<()> {
        if let Some(path) = &self.created {
            std::fs::remove_file(path)?;
            self.created = None;
        }
        Ok(())
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Bytes from the start of one row to the start of the next.
    pub fn row_stride(&self) -> u32 {
        self.row_stride
    }

    pub fn format(&self) -> FrameFormat {
        FrameFormat::Rgba8UnormSrgb
    }

    /// Where the pixels of this ring's slots live.
    pub fn storage(&self) -> FrameStorage {
        self.storage
    }

    /// The sequence of the newest Ready frame, 0 before the first one.
    pub fn newest_sequence(&self) -> u64 {
        self.header().newest_ready.load(Ordering::Acquire)
    }

    /// Producer side: a Free slot, else the older Ready one. `None` means the
    /// consumer holds every other slot, and the producer skips this frame.
    pub fn begin_write(&self) -> Option<FrameWrite<'_>> {
        self.claim_write().map(|slot| FrameWrite {
            ring: self,
            slot,
            committed: false,
        })
    }

    /// Consumer side: the newest Ready frame with a sequence above `shown`.
    pub fn begin_read(&self, shown: u64) -> Option<FrameRead<'_>> {
        self.claim_read(shown).map(|(slot, sequence)| FrameRead {
            ring: self,
            slot,
            sequence,
        })
    }

    /// Producer side, for work that outlives a borrow of the ring: claims a
    /// slot as [`Self::begin_write`] does and returns its index. The slot is
    /// the caller's until it passes the index to [`Self::commit_slot`] or
    /// [`Self::abandon_slot`].
    pub fn claim_write(&self) -> Option<usize> {
        let header = self.header();
        let newest = header.newest_ready.load(Ordering::Acquire);
        if let Some(index) = header
            .slots
            .iter()
            .position(|slot| claim(slot, FREE, WRITING))
        {
            return Some(index);
        }
        for _ in 0..FRAME_RING_SLOTS {
            let (_, index) = header
                .slots
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.state.load(Ordering::Acquire) == READY)
                .map(|(index, slot)| (slot.sequence.load(Ordering::Acquire), index))
                .filter(|(sequence, _)| *sequence != newest)
                .min()?;
            if claim(&header.slots[index], READY, WRITING) {
                return Some(index);
            }
        }
        None
    }

    /// Marks a slot [`Self::claim_write`] returned Ready as the newest frame
    /// and returns its sequence.
    pub fn commit_slot(&self, slot: usize) -> u64 {
        let header = self.header();
        let sequence = header.newest_ready.load(Ordering::Acquire) + 1;
        let state = &header.slots[slot];
        state.sequence.store(sequence, Ordering::Release);
        state.state.store(READY, Ordering::Release);
        header.newest_ready.store(sequence, Ordering::Release);
        sequence
    }

    /// Hands back a slot [`Self::claim_write`] returned without a frame.
    pub fn abandon_slot(&self, slot: usize) {
        self.header().slots[slot]
            .state
            .store(FREE, Ordering::Release);
    }

    /// Consumer side, for sampling that outlives a borrow of the ring: claims
    /// the newest Ready frame above `shown` as [`Self::begin_read`] does and
    /// returns its slot and sequence. The slot is the caller's until it passes
    /// the index to [`Self::release_slot`].
    pub fn claim_read(&self, shown: u64) -> Option<(usize, u64)> {
        let header = self.header();
        for _ in 0..=FRAME_RING_SLOTS {
            if header.newest_ready.load(Ordering::Acquire) <= shown {
                return None;
            }
            let (_, index) = header
                .slots
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.state.load(Ordering::Acquire) == READY)
                .map(|(index, slot)| (slot.sequence.load(Ordering::Acquire), index))
                .filter(|(sequence, _)| *sequence > shown)
                .max()?;
            // The producer only ever raises a slot's sequence, so a slot won
            // here still holds a frame newer than `shown`.
            let slot = &header.slots[index];
            if claim(slot, READY, READING) {
                return Some((index, slot.sequence.load(Ordering::Acquire)));
            }
        }
        None
    }

    /// Frees a slot [`Self::claim_read`] returned, once the consumer's work
    /// on it is done.
    pub fn release_slot(&self, slot: usize) {
        self.header().slots[slot]
            .state
            .store(FREE, Ordering::Release);
    }

    fn header(&self) -> &RingHeader {
        // SAFETY: both constructors checked the mapping holds a header, and
        // only its atomics change while the ring is shared.
        unsafe { &*self.map.as_ptr().cast::<RingHeader>() }
    }

    fn slot_ptr(&self, slot: usize) -> *mut u8 {
        // SAFETY: both constructors checked the mapping holds every slot.
        unsafe {
            self.map
                .as_mut_ptr()
                .add(STORAGE_OFFSET + slot * self.slot_len)
        }
    }
}

impl Drop for FrameRing {
    fn drop(&mut self) {
        if let Some(path) = self.created.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A slot the producer owns until it commits or drops it.
#[derive(Debug)]
pub struct FrameWrite<'a> {
    ring: &'a FrameRing,
    slot: usize,
    committed: bool,
}

impl FrameWrite<'_> {
    pub fn slot(&self) -> usize {
        self.slot
    }

    /// The slot's pixels; empty when they live in a GPU texture.
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: the Writing state gives this guard the slot alone; a peer
        // that keeps to the states never touches it until commit or drop.
        unsafe { std::slice::from_raw_parts_mut(self.ring.slot_ptr(self.slot), self.ring.slot_len) }
    }

    /// Marks the slot Ready as the newest frame and returns its sequence.
    pub fn commit(mut self) -> u64 {
        self.committed = true;
        self.ring.commit_slot(self.slot)
    }
}

impl Drop for FrameWrite<'_> {
    fn drop(&mut self) {
        if !self.committed {
            self.ring.abandon_slot(self.slot);
        }
    }
}

/// A Ready frame the consumer holds; dropping it frees the slot.
#[derive(Debug)]
pub struct FrameRead<'a> {
    ring: &'a FrameRing,
    slot: usize,
    sequence: u64,
}

impl FrameRead<'_> {
    pub fn slot(&self) -> usize {
        self.slot
    }

    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    /// The frame's pixels; empty when they live in a GPU texture.
    pub fn bytes(&self) -> &[u8] {
        // SAFETY: the Reading state keeps the producer off this slot until the
        // guard drops.
        unsafe { std::slice::from_raw_parts(self.ring.slot_ptr(self.slot), self.ring.slot_len) }
    }
}

impl Drop for FrameRead<'_> {
    fn drop(&mut self) {
        self.ring.release_slot(self.slot);
    }
}

fn claim(slot: &SlotHeader, from: u32, to: u32) -> bool {
    slot.state
        .compare_exchange(from, to, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

fn layout(width: u32, height: u32, storage: FrameStorage) -> Result<(u32, usize), FrameRingError> {
    let invalid = || FrameRingError::Size { width, height };
    if width == 0 || height == 0 {
        return Err(invalid());
    }
    let row_stride = width
        .checked_mul(BYTES_PER_PIXEL)
        .and_then(|row| row.checked_next_multiple_of(ROW_ALIGNMENT))
        .ok_or_else(invalid)?;
    let slot_len = (row_stride as usize)
        .checked_mul(height as usize)
        .filter(|len| len.checked_mul(FRAME_RING_SLOTS).is_some())
        .ok_or_else(invalid)?;
    match storage {
        FrameStorage::Memory => Ok((row_stride, slot_len)),
        FrameStorage::Gpu => Ok((row_stride, 0)),
    }
}
