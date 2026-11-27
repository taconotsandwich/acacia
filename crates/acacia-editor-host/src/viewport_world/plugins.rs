//! The plugins a package adds to the World View's app, so linking the
//! package's editor crate is all the editor does to draw what it authors.

use acacia_app::App;

/// One package's plugins for the World View's app.
///
/// Linked packages add their plugins in `order`, lowest first, and by package
/// name where two share a value. A package's value is the position its
/// plugins had in the World View's app before they moved out of the editor,
/// counting the 3D renderer's as the first, times ten: the view keeps the
/// order it had, and a package added later takes a value between two others.
pub struct ViewportWorldPlugins {
    pub package: &'static str,
    pub order: u16,
    /// Add the package's plugins. They come after the 3D renderer's and
    /// before the pipeline is routed through the composite.
    pub add: fn(&mut App),
}

#[linkme::distributed_slice]
pub static VIEWPORT_WORLD_PLUGINS: [ViewportWorldPlugins];

/// Add every linked package's plugins, in their order.
pub(super) fn add_linked(app: &mut App) {
    for plugins in in_order(&VIEWPORT_WORLD_PLUGINS) {
        (plugins.add)(app);
    }
}

fn in_order(linked: &[ViewportWorldPlugins]) -> Vec<&ViewportWorldPlugins> {
    let mut linked: Vec<&ViewportWorldPlugins> = linked.iter().collect();
    linked.sort_by_key(|plugins| (plugins.order, plugins.package));
    linked
}

#[cfg(test)]
#[path = "../tests/viewport_world/plugins/mod.rs"]
mod tests;
