#[derive(Clone, Debug, PartialEq)]
pub struct AssetBrowserView {
    pub filter: String,
    zoom: f32,
}

impl Default for AssetBrowserView {
    fn default() -> Self {
        Self {
            filter: String::new(),
            zoom: 1.0,
        }
    }
}

impl AssetBrowserView {
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn is_list(&self) -> bool {
        self.zoom <= 0.7
    }

    pub fn set_zoom(&mut self, zoom: f32) {
        if zoom.is_finite() {
            self.zoom = zoom.clamp(0.7, 2.0);
        }
    }

    pub fn set_list(&mut self, list: bool) {
        self.zoom = if list { 0.7 } else { 1.0 };
    }
}
