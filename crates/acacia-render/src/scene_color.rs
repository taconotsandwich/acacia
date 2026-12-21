//! The latest scene colour, which each post pass reads and replaces.
//!
//! The scene passes draw into [`SCENE_COLOR_GRAPH_TEXTURE`]. A post pass
//! reads the latest scene colour, writes its result into a texture of its
//! own and publishes that texture, so the passes after it read the result
//! without naming the passes before them. Nothing is copied back.

use crate::builder::PassBuilder;
use crate::capture::SCENE_COLOR_GRAPH_TEXTURE;
use crate::graph::RhiRenderGraph;
use crate::resource::VirtualResourceId;

impl RhiRenderGraph {
    /// Name of the latest scene colour: the texture a pass last published
    /// with [`PassBuilder::publish_scene_color`], else
    /// [`SCENE_COLOR_GRAPH_TEXTURE`], which the scene passes draw into.
    pub fn scene_color(&self) -> &str {
        self.scene_color.map_or(SCENE_COLOR_GRAPH_TEXTURE, |id| {
            self.resources[id.0 as usize].name.as_str()
        })
    }
}

impl PassBuilder<'_> {
    /// Read the latest scene colour, and return its resource handle for the
    /// execute callback to look the texture up by.
    pub fn read_scene_color(&mut self) -> VirtualResourceId {
        let name = self.graph.scene_color().to_owned();
        self.read(&name)
    }

    /// Publish `name`, a colour texture this pass writes, as the latest
    /// scene colour: the passes after this one read it.
    pub fn publish_scene_color(&mut self, name: &str) {
        let written = self
            .graph
            .resource_id(name)
            .filter(|id| self.graph.passes[self.pass_id.0 as usize].color_outputs.contains(id));
        let Some(id) = written else {
            panic!("a pass publishes only a colour texture it writes, not \"{name}\"");
        };
        self.graph.scene_color = Some(id);
    }
}

#[cfg(test)]
#[path = "tests/scene_color/mod.rs"]
mod tests;
