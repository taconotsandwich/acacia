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

/// Writes a project that enables `packages` and whose startup world has one
/// node of each of `dimensions`, and packs it for `role`.
fn dimension_project(
    project_dir: &Path,
    packages: &[&str],
    dimensions: &[&str],
    role: RuntimeRole,
) -> (BuildContext, PackedNodeCapabilities) {
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    acacia_project::cargo_workspace::write_default(project_dir, &[]).unwrap();
    std::fs::write(
        project_dir.join("dimensions.acaprj"),
        format!("[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = {packages:?}\n"),
    )
    .unwrap();
    let mut world = format!(
        "[node_file]\nid = \"10000000-0000-0000-0000-000000000003\"\nname = \"main\"\nformat_version = {}\n",
        acacia_node::NODE_FILE_FORMAT
    );
    for (index, dimension) in dimensions.iter().enumerate() {
        world.push_str(&format!(
            "\n[[node]]\nid = \"20000000-0000-0000-0000-00000000000{index}\"\nname = \"{dimension}\"\n\
             order = 0\ndimension = \"{dimension}\"\n"
        ));
    }
    std::fs::write(project_dir.join("assets/worlds/main.acacia"), world).unwrap();
    let ctx = BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::detect_host(), role, None).unwrap();
    std::fs::create_dir_all(ctx.paths.data_dir()).unwrap();
    std::fs::write(
        ctx.paths.data_dir().join("catalog.bin"),
        BinaryCatalog::encode(&[], &[]).unwrap(),
    )
    .unwrap();
    let packed = step_pack_nodes(&ctx).unwrap();
    (ctx, packed)
}

/// The dimension features of the runtime host a build writes, among them the
/// ones its packages turn on by themselves.
fn host_dimensions(ctx: &BuildContext, packed: &PackedNodeCapabilities) -> Vec<String> {
    let mut features = embedded_host::generate_checked_host(ctx, &ctx.paths.runtime_host_dir(), &[], packed).unwrap();
    assert_eq!(features.iter().any(|feature| feature == "server"), ctx.role.is_server());
    assert!(
        !ctx.role.is_server() || !features.iter().any(|feature| feature.starts_with("acacia-rendering")),
        "a server links no renderer: {features:?}"
    );
    features.retain(|feature| feature.starts_with("dimension-"));
    features
}

#[test]
fn a_runtime_has_the_dimensions_of_its_worlds_and_no_other() {
    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        for (dimensions, expected) in [
            (&["general"][..], &[][..]),
            (&["general", "2d"], &["dimension-2d"]),
            (&["general", "3d"], &["dimension-3d"]),
            (&["2d", "3d"], &["dimension-2d", "dimension-3d"]),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let (ctx, packed) = dimension_project(dir.path(), &[], dimensions, role);
            assert_eq!(host_dimensions(&ctx, &packed), expected, "{role:?} {dimensions:?}");
        }
    }
}

/// Scripts create nodes no world holds, so an enabled renderer gives a server
/// its dimension too.
#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-rendering3d"))]
#[test]
fn a_server_has_the_dimensions_of_the_enabled_packages() {
    for (packages, expected) in [
        (&["acacia-rendering2d"][..], &["dimension-2d"][..]),
        (&["acacia-rendering3d"], &["dimension-3d"]),
        (
            &["acacia-rendering2d", "acacia-rendering3d"],
            &["dimension-2d", "dimension-3d"],
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, packed) = dimension_project(dir.path(), packages, &["general"], RuntimeRole::Server);
        assert_eq!(host_dimensions(&ctx, &packed), expected, "{packages:?}");
    }
}

/// A node asset outside every world still ships, for a script to instantiate.
#[test]
fn a_packed_node_asset_adds_its_dimension() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, mut packed) = dimension_project(dir.path(), &[], &["general"], RuntimeRole::Server);
    let asset = AssetId::new();
    let node = acacia_node::parse_node_file(&plain_world()).unwrap();
    write_node_import_output(
        dir.path(),
        &ctx.import_target().unwrap(),
        asset,
        asset,
        "bullet.bin",
        &acacia_node::binary::write::write_binary(&node).unwrap(),
    );
    write_project_registry(dir.path(), &write_registry_toml(&[(asset, "nodes/bullet.acacia")]));

    packed.add_dimensions(step_pack_content_groups(&ctx).unwrap());

    assert_eq!(host_dimensions(&ctx, &packed), ["dimension-2d"]);
}

fn pack_world_for_capabilities(project_dir: &Path, world: &str, profile: BuildProfile) -> PackedNodeCapabilities {
    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("capabilities.acaprj"),
        r#"
[project]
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
