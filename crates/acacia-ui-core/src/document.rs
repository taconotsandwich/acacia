use acacia_core::{Asset, Resource};
use acacia_ui_style::Stylesheet;

use crate::dom::DomTree;

#[derive(Clone)]
pub struct UIDocument {
    pub dom: DomTree,
    pub stylesheets: Vec<Stylesheet>,
    /// External stylesheet paths from `<link rel="stylesheet">` tags, for deferred loading.
    pub css_hrefs: Vec<String>,
}

impl Resource for UIDocument {}
impl Asset for UIDocument {
    const TYPE_NAME: &'static str = "acacia.uicore.uidocument";
}
