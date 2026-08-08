use std::collections::HashMap;

use acacia_core::AssetId;

use crate::document::{
    ColorSpace, ModelDocument, ModelNode, ModelTexture, ModelTransform, NodeAttachment,
    TextureBinding, TextureSource,
};

impl ModelDocument {
    pub fn bind_resolved(
        &mut self,
        texture_by_asset: &mut HashMap<AssetId, usize>,
        id: AssetId,
    ) -> TextureBinding {
        TextureBinding::Texture(self.intern_resolved(texture_by_asset, id))
    }

    pub fn intern_resolved(
        &mut self,
        texture_by_asset: &mut HashMap<AssetId, usize>,
        id: AssetId,
    ) -> usize {
        if let Some(&index) = texture_by_asset.get(&id) {
            return index;
        }
        let index = self.textures.len();
        self.textures.push(ModelTexture {
            source: TextureSource::Asset { asset_id: id },
            sampler: None,
            color_space: ColorSpace::Srgb,
        });
        texture_by_asset.insert(id, index);
        index
    }

    pub fn push_node(
        &mut self,
        name: String,
        stable_key: String,
        transform: ModelTransform,
        parent: Option<usize>,
        attachment: NodeAttachment,
    ) -> usize {
        let index = self.nodes.len();
        self.nodes.push(ModelNode {
            name,
            stable_key,
            transform,
            parent,
            attachment,
        });
        index
    }
}
