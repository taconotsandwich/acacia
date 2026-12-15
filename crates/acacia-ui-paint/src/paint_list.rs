use crate::instance::{UIImageInstance, UIRectInstance, UIShadowInstance, UITextInstance};
pub struct PaintList {
    pub rects: Vec<UIRectInstance>,
    pub text: Vec<UITextInstance>,
    pub shadows: Vec<UIShadowInstance>,
    pub images: Vec<UIImageInstance>,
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
#[path = "tests/paint_list/mod.rs"]
mod tests;
