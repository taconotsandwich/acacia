use super::*;
use acacia_asset::ImportExecuteRequest;
use acacia_core::AssetId;

fn make_ctx(cache_dir: &Path, source: &Path) -> ImportExecuteRequest {
    acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy(),
        cache_dir.to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
    )
}

fn temp() -> crate::test_dir::TestDir {
    crate::test_dir::TestDir::new("node-importer-test-")
}

#[test]
fn packs_acacia_source_and_tags_node() {
    let asset_dir = temp();
    let cache_dir = temp();
    let source = asset_dir.join("player.acacia");
    let toml = format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-000000000000"
name = "fixture"
format_version = {node_format}

[[node]]
id = "00000000-0000-0000-0000-000000000001"
name = "Root"
dimension = "2d"

[node.refs.1]
type_id = "7"
fixed = [1, 2, 3, 4]
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    );
    fs::write(&source, toml).expect("write source");

    let ctx = make_ctx(&cache_dir, &source);
    let result = match NodeImporter.execute(&ctx, &mut ()) {
        Ok(r) => r,
        Err(err) => panic!("import failed: {err}"),
    };
    let output = &result.outputs[0];

    assert_eq!(output.type_name, "acacia.node.nodeasset");
    let cached = fs::read(&output.output_path).expect("read cache");
    let packed = acacia_node::binary::read::read_binary(&cached).expect("read packed node");
    assert_eq!(packed.header.id, uuid::Uuid::nil());
    let references = &packed.nodes[0].refs;
    assert_eq!(references.len(), 1);
    let reference = references.get(1).unwrap();
    assert_eq!(reference.type_id(), 7);
    assert_eq!(reference.fixed(), [1, 2, 3, 4]);
}

#[test]
fn declares_acacia_extension() {
    let importer = NodeImporter;
    assert_eq!(importer.metadata().extensions, &["acacia"]);
}

/// One root node of `dimension` carrying `components`, an authored TOML
/// fragment of `[node.components.<Name>]` tables.
fn authored_node(dimension: &str, transform: &str, components: &str) -> String {
    format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-000000000000"
name = "fixture"
format_version = {node_format}

[[node]]
id = "00000000-0000-0000-0000-000000000001"
name = "Root"
dimension = "{dimension}"

{transform}
{components}"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

/// One import of an authored source, its directories kept alive for as long
/// as the test reads the output.
struct Imported {
    _asset_dir: crate::test_dir::TestDir,
    _cache_dir: crate::test_dir::TestDir,
    ctx: ImportExecuteRequest,
    result: Result<ImportResult, AssetRegistryError>,
}

impl Imported {
    fn run(source_text: &str) -> Self {
        let asset_dir = temp();
        let cache_dir = temp();
        let source = asset_dir.join("world.acacia");
        fs::write(&source, source_text).expect("write source");
        let ctx = make_ctx(&cache_dir, &source);
        let result = NodeImporter.execute(&ctx, &mut ());
        Self {
            _asset_dir: asset_dir,
            _cache_dir: cache_dir,
            ctx,
            result,
        }
    }

    /// The packed node a player loads: what the runtime's strict reference
    /// walk and component decoders read.
    fn packed_node(&self) -> acacia_node::NodeFile {
        let result = self.result.as_ref().expect("import succeeds");
        let cached = fs::read(&result.outputs[0].output_path).expect("read cache");
        acacia_node::binary::read::read_binary(&cached).expect("read packed node")
    }
}

#[test]
fn rewrites_component_names_to_descriptor_ids() {
    let source = authored_node(
        "2d",
        "[node.transform_2d]\nposition = [0.0, 0.0]\nrotation = 0.0\nscale = [1.0, 1.0]\n",
        "[node.components.RenderLayers]\nmask = 5\n",
    );
    let packed = Imported::run(&source).packed_node();

    let authoring = crate::authoring_components();
    let render_layers = authoring.registry().get_by_name("RenderLayers").unwrap();
    let components = &packed.nodes[0].components;
    assert_eq!(components.len(), 1, "{components:?}");
    let (key, value) = components.iter().next().unwrap();
    assert_eq!(
        key.parse::<acacia_api_desc::DescriptorId>().ok(),
        Some(render_layers.descriptor.id),
        "the packed key is the RenderLayers descriptor id, not its name"
    );
    let payload = acacia_node::file::try_decode_component_payload(key, value).expect("the runtime decodes the key");
    let fields =
        acacia_node::file::decode_component_fields(&render_layers.component_descriptor, &payload.fields).unwrap();
    assert_eq!(fields.get("mask"), Some(&acacia_binary::Value::Integer(5)));

    acacia_node::collect_node_asset_references(authoring.registry(), &packed)
        .expect("the player's strict reference walk reads the packed node");
}

/// A component an engine package owns resolves when acacia-import is built
/// with that package, which is how `acacia test run` imports 2D worlds.
#[cfg(feature = "acacia-rendering2d")]
#[test]
fn rewrites_package_component_names_to_descriptor_ids() {
    let source = authored_node(
        "2d",
        "[node.transform_2d]\nposition = [0.0, 0.0]\nrotation = 0.0\nscale = [1.0, 1.0]\n",
        "[node.components.Camera2D]\nZoom = 2.0\nBackgroundR = 0.1\nBackgroundG = 0.1\nBackgroundB = 0.1\n\
         BackgroundA = 1.0\nPriority = 0\n",
    );
    let packed = Imported::run(&source).packed_node();

    let authoring = crate::authoring_components();
    let camera = authoring.registry().get_by_name("Camera2D").unwrap();
    let (key, value) = packed.nodes[0].components.iter().next().unwrap();
    assert_eq!(
        key.parse::<acacia_api_desc::DescriptorId>().ok(),
        Some(camera.descriptor.id)
    );
    let payload = acacia_node::file::try_decode_component_payload(key, value).unwrap();
    let fields = acacia_node::file::decode_component_fields(&camera.component_descriptor, &payload.fields).unwrap();
    assert_eq!(fields.get("Zoom").and_then(acacia_binary::Value::as_float), Some(2.0));
    acacia_node::collect_node_asset_references(authoring.registry(), &packed).unwrap();
}

#[test]
fn unknown_component_fails_the_import() {
    let source = authored_node("general", "", "[node.components.NoSuchComponent]\nvalue = 1\n");
    let imported = Imported::run(&source);
    let ctx = &imported.ctx;
    let Err(AssetRegistryError::Import(message)) = &imported.result else {
        panic!("an unknown component must fail the import, got {:?}", imported.result);
    };
    assert!(message.contains(ctx.source_path()), "names the source: {message}");
    assert!(
        message.contains("NoSuchComponent") && message.contains("no runtime descriptor registered"),
        "names the component: {message}"
    );
    assert!(
        !Path::new(&ctx.output_path(ctx.asset_id())).exists(),
        "a failed import writes no output"
    );
}
