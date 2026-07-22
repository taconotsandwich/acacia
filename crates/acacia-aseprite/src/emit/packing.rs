use crate::composite::CompositedFrame;
use crate::{AsepriteDocument, AsepriteError, SliceKey};

#[derive(Debug, Clone)]
pub(super) struct SpriteItem {
    pub(super) id_basis: String,
    pub(super) name: String,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) rgba: Vec<u8>,
    pub(super) pivot: [f32; 2],
    pub(super) border: Option<[f32; 4]>,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Placement {
    pub(super) item: usize,
    pub(super) x: u32,
    pub(super) y: u32,
}

#[derive(Debug, Clone)]
pub(super) struct PackedPage {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) placements: Vec<Placement>,
}

#[derive(Debug, Clone, Copy)]
struct Shelf {
    y: u32,
    height: u32,
    next_x: u32,
}

#[derive(Default)]
struct PageBuilder {
    shelves: Vec<Shelf>,
    placements: Vec<Placement>,
    used_width: u32,
    used_height: u32,
}

pub(super) fn sprite_items(
    document: &AsepriteDocument,
    frames: &[CompositedFrame],
) -> Result<Vec<SpriteItem>, AsepriteError> {
    let mut items = Vec::with_capacity(frames.len());
    for (frame, composed) in frames.iter().enumerate() {
        items.push(SpriteItem {
            id_basis: format!("frame/{frame:04}"),
            name: format!("frame_{frame:04}"),
            width: document.header.width,
            height: document.header.height,
            rgba: composed.rgba.clone(),
            pivot: [0.5, 0.5],
            border: None,
        });
    }
    for (slice_index, slice) in document.slices.iter().enumerate() {
        for (frame, composed) in frames.iter().enumerate() {
            let display_name = if slice.name.is_empty() {
                format!("slice_{slice_index:04}")
            } else {
                slice.name.clone()
            };
            let Some(key) = active_slice_key(&slice.keys, frame as u32) else {
                items.push(hidden_slice_item(slice_index, frame, &display_name));
                continue;
            };
            if key.size[0] == 0 || key.size[1] == 0 {
                items.push(hidden_slice_item(slice_index, frame, &display_name));
                continue;
            }
            let rgba = crop_with_transparency(
                &composed.rgba,
                document.header.width,
                document.header.height,
                key.origin,
                key.size,
            )?;
            let pivot = key.pivot.map_or([0.5, 0.5], |pivot| {
                [
                    pivot[0] as f32 / key.size[0] as f32,
                    pivot[1] as f32 / key.size[1] as f32,
                ]
            });
            let border = key.center.map(|center| {
                [
                    center[0].max(0) as f32,
                    center[1].max(0) as f32,
                    (key.size[0] as i64 - i64::from(center[0]) - i64::from(center[2])).max(0)
                        as f32,
                    (key.size[1] as i64 - i64::from(center[1]) - i64::from(center[3])).max(0)
                        as f32,
                ]
            });
            items.push(SpriteItem {
                id_basis: format!("slice/{slice_index:04}/frame/{frame:04}"),
                name: format!("{display_name}@{frame:04}"),
                width: key.size[0],
                height: key.size[1],
                rgba,
                pivot,
                border,
            });
        }
    }
    Ok(items)
}

fn hidden_slice_item(slice_index: usize, frame: usize, display_name: &str) -> SpriteItem {
    SpriteItem {
        id_basis: format!("slice/{slice_index:04}/frame/{frame:04}"),
        name: format!("{display_name}@{frame:04}"),
        width: 1,
        height: 1,
        rgba: vec![0; 4],
        pivot: [0.5, 0.5],
        border: None,
    }
}

pub(super) fn pack_items(
    items: &[SpriteItem],
    max_size: u32,
    padding: u32,
) -> Result<Vec<PackedPage>, AsepriteError> {
    if max_size == 0 {
        return Err(AsepriteError::Import(
            "active profile maximum texture size is zero".to_string(),
        ));
    }
    let mut pages: Vec<PageBuilder> = Vec::new();
    for (item_index, item) in items.iter().enumerate() {
        let outer_width = item
            .width
            .checked_add(padding.saturating_mul(2))
            .ok_or_else(|| AsepriteError::Limit {
                message: format!("sprite '{}' padded width overflow", item.name),
            })?;
        let outer_height = item
            .height
            .checked_add(padding.saturating_mul(2))
            .ok_or_else(|| AsepriteError::Limit {
                message: format!("sprite '{}' padded height overflow", item.name),
            })?;
        if outer_width > max_size || outer_height > max_size {
            return Err(AsepriteError::Import(format!(
                "sprite '{}' padded size {}x{} exceeds profile maximum {max_size}",
                item.name, outer_width, outer_height
            )));
        }
        let mut placed = false;
        for page in &mut pages {
            if let Some((x, y)) = page.place(outer_width, outer_height, max_size, item_index) {
                let _ = (x, y);
                placed = true;
                break;
            }
        }
        if !placed {
            let mut page = PageBuilder::default();
            page.place(outer_width, outer_height, max_size, item_index)
                .expect("validated item must fit an empty page");
            pages.push(page);
        }
    }
    Ok(pages
        .into_iter()
        .map(|page| PackedPage {
            width: page.used_width.max(1),
            height: page.used_height.max(1),
            placements: page.placements,
        })
        .collect())
}

impl PageBuilder {
    fn place(&mut self, width: u32, height: u32, max_size: u32, item: usize) -> Option<(u32, u32)> {
        for shelf in &mut self.shelves {
            if height <= shelf.height && shelf.next_x.checked_add(width)? <= max_size {
                let x = shelf.next_x;
                shelf.next_x += width;
                self.used_width = self.used_width.max(shelf.next_x);
                self.placements.push(Placement {
                    item,
                    x,
                    y: shelf.y,
                });
                return Some((x, shelf.y));
            }
        }
        if self.used_height.checked_add(height)? > max_size {
            return None;
        }
        let y = self.used_height;
        self.shelves.push(Shelf {
            y,
            height,
            next_x: width,
        });
        self.used_width = self.used_width.max(width);
        self.used_height += height;
        self.placements.push(Placement { item, x: 0, y });
        Some((0, y))
    }
}

pub(super) fn render_page(page: &PackedPage, items: &[SpriteItem], padding: u32) -> Vec<u8> {
    let mut rgba = vec![0; (page.width * page.height * 4) as usize];
    for placement in &page.placements {
        let item = &items[placement.item];
        let outer_width = item.width + padding * 2;
        let outer_height = item.height + padding * 2;
        for outer_y in 0..outer_height {
            for outer_x in 0..outer_width {
                let source_x = outer_x.saturating_sub(padding).min(item.width - 1);
                let source_y = outer_y.saturating_sub(padding).min(item.height - 1);
                let source = ((source_y * item.width + source_x) * 4) as usize;
                let destination_x = placement.x + outer_x;
                let destination_y = placement.y + outer_y;
                let destination = ((destination_y * page.width + destination_x) * 4) as usize;
                rgba[destination..destination + 4].copy_from_slice(&item.rgba[source..source + 4]);
            }
        }
    }
    rgba
}

fn active_slice_key(keys: &[SliceKey], frame: u32) -> Option<&SliceKey> {
    keys.iter().rev().find(|key| key.frame <= frame)
}

fn crop_with_transparency(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    origin: [i32; 2],
    size: [u32; 2],
) -> Result<Vec<u8>, AsepriteError> {
    let length = u64::from(size[0])
        .checked_mul(u64::from(size[1]))
        .and_then(|pixels| pixels.checked_mul(4))
        .and_then(|bytes| usize::try_from(bytes).ok())
        .ok_or_else(|| AsepriteError::Limit {
            message: "slice byte count overflow".to_string(),
        })?;
    let mut cropped = vec![0; length];
    for y in 0..size[1] {
        for x in 0..size[0] {
            let source_x = i64::from(origin[0]) + i64::from(x);
            let source_y = i64::from(origin[1]) + i64::from(y);
            if source_x < 0
                || source_y < 0
                || source_x >= i64::from(source_width)
                || source_y >= i64::from(source_height)
            {
                continue;
            }
            let source_index = ((source_y as u32 * source_width + source_x as u32) * 4) as usize;
            let destination_index = ((y * size[0] + x) * 4) as usize;
            cropped[destination_index..destination_index + 4]
                .copy_from_slice(&source[source_index..source_index + 4]);
        }
    }
    Ok(cropped)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, width: u32, height: u32) -> SpriteItem {
        SpriteItem {
            id_basis: name.to_string(),
            name: name.to_string(),
            width,
            height,
            rgba: vec![255; (width * height * 4) as usize],
            pivot: [0.5, 0.5],
            border: None,
        }
    }

    #[test]
    fn packing_is_deterministic_and_spills_to_pages() {
        let items = vec![
            item("a", 2, 2),
            item("b", 2, 2),
            item("c", 2, 2),
            item("d", 2, 2),
            item("e", 2, 2),
        ];
        let pages = pack_items(&items, 8, 1).unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].placements.len(), 4);
        assert_eq!(pages[1].placements.len(), 1);
        assert_eq!(pages[0].placements[0].item, 0);
        assert_eq!(pages[0].placements[1].item, 1);
    }
}
