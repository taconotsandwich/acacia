use super::*;
use crate::resource::{PackedColorInputs, PackedColorKind};

impl PassBuilder<'_> {
    /// Resolve continuous carrier fields by averaging, exact metadata by nearest depth.
    pub fn set_packed_color(&mut self, color: &str, depth: &str, kind: PackedColorKind) {
        let color = self.lookup_resource(color);
        let depth = self.lookup_resource(depth);
        let resource = &mut self.graph.resources[color.0 as usize];
        if let Some(existing) = resource.packed_color {
            assert_eq!(
                existing.kind, kind,
                "a carrier keeps its field semantics across geometry writers"
            );
            assert_eq!(
                existing.depth, depth,
                "a carrier keeps its sample selection depth"
            );
            return;
        }
        let expected = match kind {
            PackedColorKind::Albedo | PackedColorKind::Normal => TextureFormat::Rgba16Uint,
            PackedColorKind::MetallicRoughness => TextureFormat::Rg16Uint,
        };
        assert!(
            matches!(resource.desc, VirtualResourceDesc::Texture { format, .. } if format == expected)
        );
        assert_eq!(resource.writers.as_slice(), &[self.pass_id]);
        assert!(resource.readers.is_empty());
        assert!(resource.packed_alpha.is_none());
        let inputs = PackedColorInputs {
            kind,
            depth,
            normal: None,
        };
        assert!(
            resource
                .packed_color
                .is_none_or(|existing| existing == inputs)
        );
        resource.packed_color = Some(inputs);
    }

    /// Preserve the decal blend's unnormalized vectors until the canonical resolve.
    pub fn set_packed_normal_source(&mut self, color: &str, normal: &str) {
        let color = self.lookup_resource(color);
        let normal = self.lookup_resource(normal);
        let inputs = self.graph.resources[color.0 as usize]
            .packed_color
            .as_mut()
            .expect("normal carrier must declare its resolve before decals");
        assert_eq!(inputs.kind, PackedColorKind::Normal);
        inputs.normal = Some(normal);
    }
}
