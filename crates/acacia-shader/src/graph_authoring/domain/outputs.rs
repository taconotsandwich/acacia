use super::Keys;
use super::builders::{input, kind};
use acacia_graph::{DynamicPortPolicy, NodeKindDescriptor, PortFlags};

pub(super) fn unlit() -> NodeKindDescriptor {
    kind(
        Keys::NODE_OUTPUT_UNLIT,
        "Unlit Output",
        "Output",
        vec![
            input(Keys::PORT_UNLIT_COLOR, "Color", Keys::TYPE_COLOR),
            input(Keys::PORT_UNLIT_ALPHA, "Alpha", Keys::TYPE_FLOAT),
        ],
        Vec::new(),
    )
}

/// The PBR output: the base surface, then each extension lobe's inputs as
/// the built-in PBR material names them, in its lobe order.
pub(super) fn pbr() -> NodeKindDescriptor {
    kind(
        Keys::NODE_OUTPUT_PBR,
        "PBR Output",
        "Output",
        vec![
            input(Keys::PORT_PBR_ALBEDO, "Albedo", Keys::TYPE_COLOR),
            input(Keys::PORT_PBR_NORMAL, "Normal", Keys::TYPE_VEC3),
            input(Keys::PORT_PBR_METALLIC, "Metallic", Keys::TYPE_FLOAT),
            input(Keys::PORT_PBR_ROUGHNESS, "Roughness", Keys::TYPE_FLOAT),
            input(Keys::PORT_PBR_EMISSION, "Emission", Keys::TYPE_COLOR),
            input(Keys::PORT_PBR_AO, "AO", Keys::TYPE_FLOAT),
            input(Keys::PORT_PBR_ALPHA, "Alpha", Keys::TYPE_FLOAT),
            input(Keys::PORT_PBR_CLEARCOAT_FACTOR, "Clearcoat Factor", Keys::TYPE_FLOAT),
            input(
                Keys::PORT_PBR_CLEARCOAT_ROUGHNESS,
                "Clearcoat Roughness",
                Keys::TYPE_FLOAT,
            ),
            input(Keys::PORT_PBR_CLEARCOAT_NORMAL, "Clearcoat Normal", Keys::TYPE_VEC3),
            input(Keys::PORT_PBR_SHEEN_COLOR, "Sheen Color", Keys::TYPE_COLOR),
            input(Keys::PORT_PBR_SHEEN_ROUGHNESS, "Sheen Roughness", Keys::TYPE_FLOAT),
            input(Keys::PORT_PBR_SPECULAR_FACTOR, "Specular Factor", Keys::TYPE_FLOAT),
            input(Keys::PORT_PBR_SPECULAR_COLOR, "Specular Color", Keys::TYPE_COLOR),
            input(
                Keys::PORT_PBR_ANISOTROPY_STRENGTH,
                "Anisotropy Strength",
                Keys::TYPE_FLOAT,
            ),
            input(
                Keys::PORT_PBR_ANISOTROPY_ROTATION,
                "Anisotropy Rotation",
                Keys::TYPE_FLOAT,
            ),
            input(
                Keys::PORT_PBR_ANISOTROPY_DIRECTION,
                "Anisotropy Direction",
                Keys::TYPE_VEC2,
            ),
            input(
                Keys::PORT_PBR_TRANSMISSION_FACTOR,
                "Transmission Factor",
                Keys::TYPE_FLOAT,
            ),
            input(
                Keys::PORT_PBR_TRANSMISSION_THICKNESS,
                "Transmission Thickness",
                Keys::TYPE_FLOAT,
            ),
        ],
        Vec::new(),
    )
}

pub(super) fn subgraph() -> NodeKindDescriptor {
    let mut definition = kind(
        Keys::NODE_OUTPUT_SUBGRAPH,
        "Subgraph Output",
        "Output",
        vec![input(
            &format!("{}.Out", Keys::PORT_SUBGRAPH_OUTPUT_PREFIX),
            "Out",
            Keys::TYPE_FLOAT,
        )],
        Vec::new(),
    );
    definition.dynamic_ports = DynamicPortPolicy::Inputs;
    for port in &mut definition.ports {
        port.flags |= PortFlags::DYNAMIC;
    }
    definition
}
