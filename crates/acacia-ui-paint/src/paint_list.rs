use crate::instance::{UiImageInstance, UiRectInstance, UiShadowInstance, UiTextInstance};

pub struct PaintList {
    pub rects: Vec<UiRectInstance>,
    pub text: Vec<UiTextInstance>,
    pub shadows: Vec<UiShadowInstance>,
    pub images: Vec<UiImageInstance>,
}

impl PaintList {
    pub fn new() -> Self {
        Self {
            rects: Vec::new(),
            text: Vec::new(),
            shadows: Vec::new(),
            images: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.rects.clear();
        self.text.clear();
        self.shadows.clear();
        self.images.clear();
    }
}

impl Default for PaintList {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_paint_list_is_empty() {
        let list = PaintList::new();
        assert!(list.rects.is_empty());
        assert!(list.text.is_empty());
        assert!(list.shadows.is_empty());
    }

    #[test]
    fn clear_removes_all_entries() {
        let mut list = PaintList::new();
        list.rects.push(UiRectInstance {
            position: [0.0, 0.0],
            size: [100.0, 50.0],
            color: [1.0, 0.0, 0.0, 1.0],
            corner_radius: 0.0,
            _padding: [0.0; 3],
        });
        list.text.push(UiTextInstance {
            position: [10.0, 10.0],
            size: [8.0, 12.0],
            uv_min: [0.0, 0.0],
            uv_max: [0.1, 0.1],
            color: [1.0, 1.0, 1.0, 1.0],
        });
        assert_eq!(list.rects.len(), 1);
        assert_eq!(list.text.len(), 1);

        list.clear();
        assert!(list.rects.is_empty());
        assert!(list.text.is_empty());
        assert!(list.shadows.is_empty());
    }
}
