#[derive(Debug, Clone, Copy)]
pub struct PackedRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug)]
struct Shelf {
    y: u32,
    height: u32,
    next_x: u32,
}

#[derive(Debug)]
pub struct ShelfPacker {
    width: u32,
    height: u32,
    shelves: Vec<Shelf>,
    next_y: u32,
}

impl ShelfPacker {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            shelves: Vec::new(),
            next_y: 0,
        }
    }

    pub fn pack(&mut self, rect_width: u32, rect_height: u32) -> Option<PackedRect> {
        if rect_width > self.width || rect_height > self.height {
            return None;
        }

        // Find best-fit shelf: smallest shelf tall enough that has horizontal room
        let mut best_idx = None;
        let mut best_waste = u32::MAX;

        for (i, shelf) in self.shelves.iter().enumerate() {
            if shelf.height >= rect_height && shelf.next_x + rect_width <= self.width {
                let waste = shelf.height - rect_height;
                if waste < best_waste {
                    best_waste = waste;
                    best_idx = Some(i);
                }
            }
        }

        if let Some(idx) = best_idx {
            let shelf = &mut self.shelves[idx];
            let result = PackedRect {
                x: shelf.next_x,
                y: shelf.y,
                width: rect_width,
                height: rect_height,
            };
            shelf.next_x += rect_width;
            return Some(result);
        }

        // No suitable shelf found; create a new one
        if self.next_y + rect_height > self.height {
            return None;
        }

        let result = PackedRect {
            x: 0,
            y: self.next_y,
            width: rect_width,
            height: rect_height,
        };

        self.shelves.push(Shelf {
            y: self.next_y,
            height: rect_height,
            next_x: rect_width,
        });
        self.next_y += rect_height;

        Some(result)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn reset(&mut self) {
        self.shelves.clear();
        self.next_y = 0;
    }

    pub fn resize(&mut self, new_width: u32, new_height: u32) {
        self.width = new_width;
        self.height = new_height;
        self.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_single_rect() {
        let mut packer = ShelfPacker::new(256, 256);
        let result = packer.pack(32, 32);
        assert!(result.is_some());
        let r = result.unwrap();
        assert_eq!(r.x, 0);
        assert_eq!(r.y, 0);
        assert_eq!(r.width, 32);
        assert_eq!(r.height, 32);
    }

    #[test]
    fn pack_fills_shelf_horizontally() {
        let mut packer = ShelfPacker::new(128, 128);
        let r1 = packer.pack(32, 16).unwrap();
        let r2 = packer.pack(32, 16).unwrap();
        assert_eq!(r1.x, 0);
        assert_eq!(r1.y, 0);
        assert_eq!(r2.x, 32);
        assert_eq!(r2.y, 0);
    }

    #[test]
    fn pack_creates_new_shelf_when_row_full() {
        let mut packer = ShelfPacker::new(64, 128);
        let _r1 = packer.pack(64, 20).unwrap();
        let r2 = packer.pack(32, 10).unwrap();
        assert_eq!(r2.y, 20);
    }

    #[test]
    fn pack_returns_none_when_full() {
        let mut packer = ShelfPacker::new(32, 32);
        let _ = packer.pack(32, 32).unwrap();
        assert!(packer.pack(1, 1).is_none());
    }

    #[test]
    fn pack_rejects_oversized_rect() {
        let mut packer = ShelfPacker::new(64, 64);
        assert!(packer.pack(65, 10).is_none());
        assert!(packer.pack(10, 65).is_none());
    }

    #[test]
    fn packed_rects_do_not_overlap() {
        let mut packer = ShelfPacker::new(256, 256);
        let mut rects = Vec::new();

        let sizes = [(16, 20), (24, 12), (32, 20), (8, 30), (48, 12), (16, 20)];
        for (w, h) in sizes {
            if let Some(r) = packer.pack(w, h) {
                rects.push(r);
            }
        }

        for (i, a) in rects.iter().enumerate() {
            for b in rects.iter().skip(i + 1) {
                let no_overlap = a.x + a.width <= b.x
                    || b.x + b.width <= a.x
                    || a.y + a.height <= b.y
                    || b.y + b.height <= a.y;
                assert!(
                    no_overlap,
                    "rects overlap: ({},{} {}x{}) vs ({},{} {}x{})",
                    a.x, a.y, a.width, a.height, b.x, b.y, b.width, b.height
                );
            }
        }
    }

    #[test]
    fn all_packed_rects_within_bounds() {
        let mut packer = ShelfPacker::new(128, 128);
        let sizes = [(16, 20), (24, 12), (32, 20), (8, 30), (48, 12)];
        for (w, h) in sizes {
            if let Some(r) = packer.pack(w, h) {
                assert!(r.x + r.width <= 128);
                assert!(r.y + r.height <= 128);
            }
        }
    }

    #[test]
    fn best_fit_shelf_selection() {
        let mut packer = ShelfPacker::new(256, 256);
        let _ = packer.pack(256, 30).unwrap(); // shelf 0: height 30, full width
        let _ = packer.pack(256, 10).unwrap(); // shelf 1: height 10, full width (forced to new shelf)

        // A rect of height 8 should go into shelf 1 (height 10, waste=2)
        // rather than shelf 0 (height 30, waste=22).
        // Shelf 0 at y=0 is full (next_x=256), shelf 1 at y=30 is full too.
        // So this must create a new shelf at y=40.
        // To properly test best-fit, we need shelves with remaining space.
        let mut packer = ShelfPacker::new(256, 256);
        let _ = packer.pack(200, 30).unwrap(); // shelf 0: y=0, h=30, next_x=200
        let _ = packer.pack(200, 10).unwrap(); // shelf 0 has room (200+200 > 256), so new shelf 1: y=30, h=10, next_x=200

        // Rect of height 8: shelf 0 fits (h=30>=8, waste=22), shelf 1 fits (h=10>=8, waste=2)
        // Best fit picks shelf 1 (less waste)
        let r = packer.pack(50, 8).unwrap();
        assert_eq!(r.y, 30);
    }

    #[test]
    fn reset_clears_state() {
        let mut packer = ShelfPacker::new(64, 64);
        let _ = packer.pack(64, 64).unwrap();
        assert!(packer.pack(1, 1).is_none());

        packer.reset();
        let r = packer.pack(1, 1);
        assert!(r.is_some());
        assert_eq!(r.unwrap().x, 0);
        assert_eq!(r.unwrap().y, 0);
    }
}
