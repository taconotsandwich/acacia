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
#[path = "tests/shelf_packer/mod.rs"]
mod tests;
