//! The node picker for a reference typed by a component group (a parent type
//! such as `ParticleSystem3D`).

use super::*;

#[test]
fn reference_options_list_every_member_of_a_component_group() {
    let particles = |id: &str, label: &str, component: &str, order| {
        let mut node = node(id, label, None, order);
        node.components.insert(
            component.to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
        node
    };
    let mut state = acacia_editor::state::EditorState::default();
    state.set_nodes(vec![
        particles("node-1", "Sparks", "CpuParticleSystem3D", 0),
        particles("node-2", "Smoke", "GpuParticleSystem3D", 1),
        node("node-3", "Empty", None, 2),
    ]);
    let group = acacia_api_desc::DescriptorKey::new("acacia.particles3d.ParticleSystem3D").unwrap();
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    for name in ["CpuParticleSystem3D", "GpuParticleSystem3D"] {
        manifest.components.push(
            acacia_api_desc::component_descriptor!(
                acacia_api_desc::DescriptorKey::new(format!("acacia.particles3d.{name}")).unwrap(),
                name,
                name,
                acacia_api_desc::ComponentCategory::Custom("vfx".to_string()),
                acacia_api_desc::ComponentClassification::authoring(),
                acacia_api_desc::ComponentDimension::Requires3D,
            )
            .in_group(group.clone()),
        );
    }
    state.set_component_manifest(manifest);
    let snapshot = state.snapshot();

    // A field typed by the group lists a node carrying either member.
    assert_eq!(
        ref_option_pairs(&reference_options(
            &snapshot,
            "node",
            group.as_str(),
            "",
            &HashSet::new()
        )),
        vec![
            ("None".to_string(), String::new()),
            ("Sparks".to_string(), "node-1".to_string()),
            ("Smoke".to_string(), "node-2".to_string()),
        ]
    );
    // A field typed by one member lists only nodes carrying that member.
    assert_eq!(
        ref_option_pairs(&reference_options(
            &snapshot,
            "node",
            "acacia.particles3d.GpuParticleSystem3D",
            "",
            &HashSet::new()
        )),
        vec![
            ("None".to_string(), String::new()),
            ("Smoke".to_string(), "node-2".to_string()),
        ]
    );
}
