// The runtime's node decoder is configured from the content the build packs,
// not from a hand-written declaration. These tests pin both halves: what the
// pack step reads out of the trees it ships, and how far a declaration is
// allowed to argue with it.

fn plain_world() -> String {
    format!(
        r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "plain"
format_version = {node_format}

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "camera"
order = 0
dimension = "2d"
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

fn reference_world() -> String {
    format!(
        r#"[node_file]
id = "10000000-0000-0000-0000-000000000002"
name = "references"
format_version = {node_format}

[[node]]
id = "20000000-0000-0000-0000-000000000002"
name = "camera"
order = 0
dimension = "2d"

[node.refs.1]
type_id = "7"
fixed = [1, 2, 3, 4]
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

fn pack_world_for_capabilities(project_dir: &Path, world: &str, profile: BuildProfile) -> PackedNodeCapabilities {
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "capabilities"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    std::fs::write(project_dir.join("assets/worlds/main.acacia"), world).unwrap();
    let ctx = BuildContext::new(project_dir, profile, TargetPlatform::Linux, RuntimeRole::Client, None).unwrap();
    step_pack_nodes(&ctx).unwrap()
}

#[test]
fn a_world_without_references_never_links_the_decoder() {
    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        let dir = tempfile::tempdir().unwrap();
        let capabilities = pack_world_for_capabilities(dir.path(), &plain_world(), profile);
        assert_eq!(capabilities.references(), None);
        assert_eq!(node_reference_cargo_feature(None, &capabilities).unwrap(), None);
        assert_eq!(node_reference_cargo_feature(Some(false), &capabilities).unwrap(), None);
    }
}

#[test]
fn a_world_with_references_links_the_decoder() {
    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        let dir = tempfile::tempdir().unwrap();
        let capabilities = pack_world_for_capabilities(dir.path(), &reference_world(), profile);
        let world = capabilities
            .references()
            .expect("a packed reference table is what the decoder is for");
        assert!(
            world.ends_with("assets/worlds/main.acacia"),
            "derivation names the world so a conflicting declaration can point at it: {}",
            world.display()
        );
        assert_eq!(
            node_reference_cargo_feature(None, &capabilities).unwrap(),
            Some("node-references".to_string())
        );
    }
}

#[test]
fn declaring_the_decoder_off_under_reference_content_is_a_hard_error() {
    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        let dir = tempfile::tempdir().unwrap();
        let capabilities = pack_world_for_capabilities(dir.path(), &reference_world(), profile);
        let error = node_reference_cargo_feature(Some(false), &capabilities)
            .expect_err("content that needs the decoder must not be silently overridden");
        assert!(
            matches!(
                error,
                BuildError::Assets(ref inner)
                    if matches!(
                        inner.as_ref(),
                        crate::error::AssetBuildError::NodeReferencesDisabledButPresent { world }
                            if world.ends_with("main.acacia")
                    )
            ),
            "unexpected error: {error:?}"
        );
    }
}

#[test]
fn a_declaration_can_force_the_decoder_in_without_content() {
    let capabilities = PackedNodeCapabilities::default();
    assert_eq!(
        node_reference_cargo_feature(Some(true), &capabilities).unwrap(),
        Some("node-references".to_string())
    );
}
