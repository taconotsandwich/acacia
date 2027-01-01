//! Pure-CPU shelf packer and change-stamp cache backing [`super::CookieAtlas`].

use std::cmp::{Ordering, Reverse};
use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_core::TextureRef;
use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_image::Texture;
use acacia_loader::Handle as AssetHandle;

/// Width and height in texels of the shared light cookie atlas.
///
/// With [`LIGHT_COOKIE_MAX_SLOT_SIZE`] (512) and [`LIGHT_COOKIE_ATLAS_PADDING`]
/// (1), the atlas holds up to 9 full-size 512x512 cookies (a 3x3 grid) plus
/// leftover right and bottom strips for smaller cookies and IES tables.
pub const LIGHT_COOKIE_ATLAS_SIZE: u32 = 2048;

/// Maximum texel width or height granted to a single cookie in the atlas.
/// Cookies larger than this share are scaled down aspect-preservingly.
pub const LIGHT_COOKIE_MAX_SLOT_SIZE: u32 = 512;

/// One-texel gutter separating adjacent shelf entries to avoid bleed.
pub const LIGHT_COOKIE_ATLAS_PADDING: u32 = 1;

/// Idle frames after which an unreferenced atlas entry is evicted.
///
/// Chosen as 120 frames (~2 seconds at 60 fps) so brief light culls or toggles
/// do not thrash GPU copies, while unused asset handles and textures are
/// released promptly.
pub const COOKIE_ATLAS_IDLE_EVICT_FRAMES: u64 = 120;

/// Distinct entry kinds that can occupy shelves in [`super::CookieAtlas`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CookieKey {
    /// A 2D projection cookie sampled in linear RGB*A.
    Cookie(TextureRef),
    /// A decoded 3D IES photometric lookup table sampled in linear R.
    IesProfile(TextureRef),
}

impl CookieKey {
    fn sort_key(self) -> (u8, u8, u128) {
        let (domain, texture) = match self {
            Self::Cookie(tex) => (0u8, tex),
            Self::IesProfile(tex) => (1u8, tex),
        };
        let (kind, id) = match texture_ref_parts(texture) {
            TextureRefParts::Nil => (0u8, 0u128),
            TextureRefParts::Texture(id) => (1u8, id.value().as_u128()),
            TextureRefParts::RenderTexture(id) => (2u8, id.value().as_u128()),
            TextureRefParts::RuntimeTexture(bits) => (3u8, u128::from(bits)),
            TextureRefParts::RuntimeRenderTexture(bits) => (4u8, u128::from(bits)),
        };
        (domain, kind, id)
    }
}

impl Ord for CookieKey {
    fn cmp(&self, other: &Self) -> Ordering {
        self.sort_key().cmp(&other.sort_key())
    }
}

impl PartialOrd for CookieKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Allocated texel rectangle inside the atlas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl AtlasRect {
    /// Normalized `[u_min, v_min, u_size, v_size]` inset by half a texel on
    /// every side so bilinear sampling stays inside this entry.
    pub fn uv_rect(self, atlas_size: u32) -> [f32; 4] {
        let inv = 1.0 / (atlas_size.max(1) as f32);
        let u_min = (self.x as f32 + 0.5) * inv;
        let v_min = (self.y as f32 + 0.5) * inv;
        let u_size = (self.width.saturating_sub(1) as f32) * inv;
        let v_size = (self.height.saturating_sub(1) as f32) * inv;
        [u_min, v_min, u_size, v_size]
    }
}

/// Scale `(width, height)` down aspect-preservingly so neither side exceeds
/// `max_side`, clamping both sides to `1..=max_side`.
pub fn clamped_cookie_extent(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    let max_side = max_side.max(1);
    let w = width.max(1);
    let h = height.max(1);
    if w <= max_side && h <= max_side {
        return (w, h);
    }
    let scale = (max_side as f64) / (w.max(h) as f64);
    (
        ((w as f64 * scale).round() as u32).clamp(1, max_side),
        ((h as f64 * scale).round() as u32).clamp(1, max_side),
    )
}

/// Why a cookie or IES profile could not be placed in [`super::CookieAtlas`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CookieAtlasError {
    #[error("cookie texture asset is not loaded yet")]
    NotReady,
    #[error("cookie atlas is full for this frame")]
    AtlasFull,
    #[error("cookie texture format or contents are not supported")]
    Unsupported,
    #[error("GPU resources are unavailable for cookie atlas upload")]
    GpuUnavailable,
}

/// Diagnostic counters for tests and profiling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CookieAtlasStats {
    /// Total GPU copies/uploads performed across all frames.
    pub copy_count: u64,
    /// Number of shelf repacks triggered to reclaim stale entries.
    pub repack_count: u64,
    /// Number of entries currently resident in the atlas.
    pub resident_count: usize,
}

/// Change stamp identifying one concrete revision of a cookie source.
#[derive(Clone, Debug)]
pub enum CookieStamp {
    /// Imported texture asset: keeps the asset handle resident and compares
    /// loaded `Arc<Texture>` identity with `Arc::ptr_eq`.
    Asset {
        _handle: AssetHandle<Texture>,
        image: Arc<Texture>,
    },
    /// Runtime texture revision bumped on `set_pixel` / `set_pixels`.
    Runtime { handle_bits: u64, revision: u64 },
    /// Render texture (or resolved render texture asset) revision bumped on
    /// render-pass or blit writes.
    Render { handle_bits: u64, revision: u64 },
    /// Synthetic revision for pure-CPU packer tests.
    Manual(u64),
}

impl PartialEq for CookieStamp {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Asset { image: a, .. }, Self::Asset { image: b, .. }) => Arc::ptr_eq(a, b),
            (
                Self::Runtime {
                    handle_bits: ha,
                    revision: ra,
                },
                Self::Runtime {
                    handle_bits: hb,
                    revision: rb,
                },
            ) => ha == hb && ra == rb,
            (
                Self::Render {
                    handle_bits: ha,
                    revision: ra,
                },
                Self::Render {
                    handle_bits: hb,
                    revision: rb,
                },
            ) => ha == hb && ra == rb,
            (Self::Manual(a), Self::Manual(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for CookieStamp {}

#[derive(Clone, Copy, Debug)]
struct Shelf {
    y: u32,
    height: u32,
    cursor_x: u32,
}

#[derive(Clone, Debug)]
struct EntryRecord {
    rect: AtlasRect,
    stamp: CookieStamp,
    last_used_frame: u64,
    needs_recopy: bool,
}

/// Result of querying or placing an entry in [`CookieAtlasPacker`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub rect: AtlasRect,
    pub uv_rect: [f32; 4],
    /// `true` when the caller must copy pixels into `rect` this frame.
    pub needs_copy: bool,
    /// `true` when stale entries were evicted and the shelves repacked,
    /// marking every moved resident entry to be re-copied.
    pub repacked: bool,
}

/// Pure-CPU shelf packer and change-stamp cache backing [`super::CookieAtlas`].
pub struct CookieAtlasPacker {
    atlas_size: u32,
    max_slot_size: u32,
    frame_index: u64,
    next_y: u32,
    shelves: Vec<Shelf>,
    entries: BTreeMap<CookieKey, EntryRecord>,
    stats: CookieAtlasStats,
}

impl CookieAtlasPacker {
    pub fn new(atlas_size: u32, max_slot_size: u32) -> Self {
        let atlas_size = atlas_size.max(1);
        let max_slot_size = max_slot_size.clamp(1, atlas_size);
        Self {
            atlas_size,
            max_slot_size,
            frame_index: 0,
            next_y: 0,
            shelves: Vec::new(),
            entries: BTreeMap::new(),
            stats: CookieAtlasStats::default(),
        }
    }

    pub fn atlas_size(&self) -> u32 {
        self.atlas_size
    }

    pub fn max_slot_size(&self) -> u32 {
        self.max_slot_size
    }

    pub fn begin_frame(&mut self) {
        self.frame_index = self.frame_index.wrapping_add(1);
    }

    pub fn stats(&self) -> CookieAtlasStats {
        CookieAtlasStats {
            resident_count: self.entries.len(),
            ..self.stats
        }
    }

    /// Mark `key` as used in the current frame so a repack triggered by an
    /// earlier placement cannot evict an active entry scheduled later in the
    /// same pass.
    pub fn mark_active(&mut self, key: CookieKey) {
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_used_frame = self.frame_index;
        }
    }

    pub fn contains_key(&self, key: CookieKey) -> bool {
        self.entries.contains_key(&key)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn rect_of(&self, key: CookieKey) -> Option<AtlasRect> {
        self.entries.get(&key).map(|entry| entry.rect)
    }

    pub fn needs_recopy(&self, key: CookieKey) -> bool {
        self.entries.get(&key).is_some_and(|entry| entry.needs_recopy)
    }

    /// Evict entries unused for at least `max_idle_frames` frames.
    /// Returns the number of evicted entries.
    pub fn evict_idle(&mut self, max_idle_frames: u64) -> usize {
        let before = self.entries.len();
        let current = self.frame_index;
        self.entries
            .retain(|_, entry| current.saturating_sub(entry.last_used_frame) < max_idle_frames);
        if self.entries.is_empty() {
            self.shelves.clear();
            self.next_y = 0;
        }
        before - self.entries.len()
    }

    /// Drop every resident entry and reset shelf geometry.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.shelves.clear();
        self.next_y = 0;
    }

    /// Mark a resident entry as needing a GPU copy on its next lookup (used
    /// when a copy fails after an existing entry's stamp changed).
    pub(crate) fn mark_needs_recopy(&mut self, key: CookieKey) {
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.needs_recopy = true;
        }
    }

    /// Remove an entry whose initial GPU copy failed so it is never reported
    /// as resident or unchanged on a later frame.
    pub(crate) fn remove_entry(&mut self, key: CookieKey) {
        self.entries.remove(&key);
        if self.entries.is_empty() {
            self.shelves.clear();
            self.next_y = 0;
        }
    }

    /// Check whether `key` is already resident with an unchanged `stamp` and
    /// valid pixels, touching its frame timestamp. Returns its UV rect when no
    /// upload is needed.
    pub fn touch_if_unchanged(&mut self, key: CookieKey, stamp: &CookieStamp) -> Option<[f32; 4]> {
        let entry = self.entries.get_mut(&key)?;
        if entry.needs_recopy || &entry.stamp != stamp {
            return None;
        }
        entry.last_used_frame = self.frame_index;
        Some(entry.rect.uv_rect(self.atlas_size))
    }

    /// Record that a GPU copy occurred for an entry.
    pub fn record_copy(&mut self) {
        self.stats.copy_count += 1;
    }

    /// Ensure `key` has a slot for `(raw_width, raw_height)` (clamped to
    /// `max_slot_size`) and `stamp`.
    ///
    /// If the atlas has no room for a new or resized entry, a transactional
    /// trial repack tries packing every entry active in the current frame (in
    /// deterministic order) alongside the new entry. Only when every active
    /// entry and the new entry fit are shelves replaced; moved entries are
    /// marked `needs_recopy` so they re-copy before reuse. On failure,
    /// [`CookieAtlasError::AtlasFull`] is returned and nothing is evicted,
    /// moved, or counted as a repack.
    pub fn place(
        &mut self,
        key: CookieKey,
        raw_width: u32,
        raw_height: u32,
        stamp: CookieStamp,
    ) -> Result<Placement, CookieAtlasError> {
        let (width, height) = clamped_cookie_extent(raw_width, raw_height, self.max_slot_size);
        if let Some(entry) = self.entries.get_mut(&key)
            && entry.rect.width == width
            && entry.rect.height == height
        {
            entry.last_used_frame = self.frame_index;
            let needs_copy = entry.needs_recopy || entry.stamp != stamp;
            if needs_copy {
                entry.stamp = stamp;
                entry.needs_recopy = false;
            }
            return Ok(Placement {
                rect: entry.rect,
                uv_rect: entry.rect.uv_rect(self.atlas_size),
                needs_copy,
                repacked: false,
            });
        }

        if let Some(rect) = allocate_rect_in(self.atlas_size, &mut self.shelves, &mut self.next_y, width, height) {
            self.entries.insert(
                key,
                EntryRecord {
                    rect,
                    stamp,
                    last_used_frame: self.frame_index,
                    needs_recopy: false,
                },
            );
            return Ok(Placement {
                rect,
                uv_rect: rect.uv_rect(self.atlas_size),
                needs_copy: true,
                repacked: false,
            });
        }

        let current_frame = self.frame_index;
        let existed = self.entries.contains_key(&key);
        let has_reclaimable = existed
            || self
                .entries
                .values()
                .any(|entry| entry.last_used_frame != current_frame);
        if !has_reclaimable {
            return Err(CookieAtlasError::AtlasFull);
        }

        let mut active: Vec<(CookieKey, &EntryRecord)> = self
            .entries
            .iter()
            .filter(|&(&k, entry)| k != key && entry.last_used_frame == current_frame)
            .map(|(&k, entry)| (k, entry))
            .collect();
        active.sort_by_key(|&(k, entry)| (Reverse(entry.rect.height), Reverse(entry.rect.width), k));

        let mut trial_shelves = Vec::new();
        let mut trial_next_y = 0u32;
        let mut trial_entries = BTreeMap::new();

        for (active_key, entry) in active {
            let Some(new_rect) = allocate_rect_in(
                self.atlas_size,
                &mut trial_shelves,
                &mut trial_next_y,
                entry.rect.width,
                entry.rect.height,
            ) else {
                return Err(CookieAtlasError::AtlasFull);
            };
            trial_entries.insert(
                active_key,
                EntryRecord {
                    rect: new_rect,
                    stamp: entry.stamp.clone(),
                    last_used_frame: current_frame,
                    needs_recopy: entry.needs_recopy || new_rect != entry.rect,
                },
            );
        }

        let Some(rect) = allocate_rect_in(self.atlas_size, &mut trial_shelves, &mut trial_next_y, width, height) else {
            return Err(CookieAtlasError::AtlasFull);
        };
        trial_entries.insert(
            key,
            EntryRecord {
                rect,
                stamp,
                last_used_frame: current_frame,
                needs_recopy: false,
            },
        );

        self.shelves = trial_shelves;
        self.next_y = trial_next_y;
        self.entries = trial_entries;
        self.stats.repack_count += 1;

        Ok(Placement {
            rect,
            uv_rect: rect.uv_rect(self.atlas_size),
            needs_copy: true,
            repacked: true,
        })
    }
}

fn allocate_rect_in(
    atlas_size: u32,
    shelves: &mut Vec<Shelf>,
    next_y: &mut u32,
    width: u32,
    height: u32,
) -> Option<AtlasRect> {
    let padded_w = width.checked_add(LIGHT_COOKIE_ATLAS_PADDING)?;
    let padded_h = height.checked_add(LIGHT_COOKIE_ATLAS_PADDING)?;
    if width > atlas_size || height > atlas_size {
        return None;
    }

    // First-fit shelf whose height accommodates `height` (within 2x to keep
    // packing tight).
    for shelf in shelves.iter_mut() {
        if shelf.height >= height
            && shelf.height <= height.saturating_mul(2).max(height)
            && shelf.cursor_x.saturating_add(width) <= atlas_size
        {
            let rect = AtlasRect {
                x: shelf.cursor_x,
                y: shelf.y,
                width,
                height,
            };
            shelf.cursor_x = shelf.cursor_x.saturating_add(padded_w);
            return Some(rect);
        }
    }

    if next_y.saturating_add(height) > atlas_size {
        return None;
    }
    let y = *next_y;
    *next_y = next_y.saturating_add(padded_h);
    shelves.push(Shelf {
        y,
        height,
        cursor_x: padded_w,
    });
    Some(AtlasRect { x: 0, y, width, height })
}
