use super::*;
use crate::resource::PackedAlphaInputs;
use acacia_gpu::{TextureAspect, TextureSampleClass};

impl PassBuilder<'_> {
    /// Declare packed material alpha on its first producer, after writing all
    /// three graph-owned attachments and before any readers. Ordinary reads
    /// acquire both raw inputs; RGB keeps its native average resolve.
    pub fn set_packed_alpha(&mut self, color: &str, model: &str, depth: &str) {
        let ids = [
            self.lookup_resource(color),
            self.lookup_resource(model),
            self.lookup_resource(depth),
        ];
        let mut layout = None;
        for (index, id) in ids.iter().enumerate() {
            let resource = &self.graph.resources[id.0 as usize];
            let VirtualResourceDesc::Texture {
                format,
                sizing,
                dimension,
                depth_or_array_layers,
            } = resource.desc
            else {
                panic!(
                    "packed alpha inputs must be graph-owned textures: {}",
                    resource.name
                );
            };
            assert_eq!(
                resource.writers.as_slice(),
                &[self.pass_id],
                "packed alpha inputs must be newly created by this producer: {}",
                resource.name
            );
            assert!(
                resource.readers.is_empty(),
                "packed alpha must be declared before readers: {}",
                resource.name
            );
            let pass = &self.graph.passes[self.pass_id.0 as usize];
            assert!(
                if index == 2 {
                    pass.depth_output == Some(*id)
                } else {
                    pass.color_outputs.contains(id)
                },
                "packed alpha inputs must be attachments of this producer"
            );
            assert!(
                match index {
                    0 => format.sample_class(TextureAspect::All) == Some(TextureSampleClass::Float),
                    1 => format.sample_class(TextureAspect::All) == Some(TextureSampleClass::Uint),
                    _ => format.has_depth_aspect(),
                },
                "packed alpha inputs need float colour, integer model and depth formats"
            );
            let current = (sizing, dimension, depth_or_array_layers);
            if let Some(layout) = layout {
                assert_eq!(
                    current, layout,
                    "packed alpha inputs must share their extent and layers"
                );
            }
            layout = Some(current);
        }
        let inputs = PackedAlphaInputs {
            model: ids[1],
            depth: ids[2],
        };
        let resource = &mut self.graph.resources[ids[0].0 as usize];
        if let Some(existing) = resource.packed_alpha {
            assert_eq!(
                existing, inputs,
                "conflicting packed alpha inputs for {}",
                resource.name
            );
        } else {
            resource.packed_alpha = Some(inputs);
        }
    }
}
