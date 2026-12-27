/// A dedicated server built with C# scripts and the terrain package lets the
/// scripts reach Terrain3D through acacia-script-cs on the CPU-only terrain
/// runtime, and links none of the client render stack terrain requires.
/// Cargo resolves each graph for a probe crate outside the workspace, so
/// features that other workspace members turn on cannot reach it.
#[test]
fn dedicated_server_terrain_scripts_reach_terrain3d_without_render_crates() {
    let packages = ["acacia-script-cs", "acacia-terrain3d"];
    let render_crates = client_only_crates(&packages);
    let client = isolated_runtime_graph("terrain-client", &build_runtime_features(&packages, false));
    let server = isolated_runtime_graph("terrain-server", &build_runtime_features(&packages, true));

    // The control comes first: the client graph must show the render stack
    // and the terrain FFI crate, or their absence on the server proves
    // nothing.
    let client_render = linked_crates(&client, &render_crates);
    assert!(
        !client_render.is_empty(),
        "the client graph links none of {render_crates:?}, so this test cannot see render crates"
    );
    assert!(client.contains_key("acacia-terrain3d-ffi"));
    assert!(linked_features(&client, "acacia-terrain").contains("render-3d"));

    assert!(
        server.contains_key("acacia-terrain3d-ffi"),
        "dedicated-server scripts must reach Terrain3D through acacia-terrain3d-ffi"
    );
    let terrain = linked_features(&server, "acacia-terrain");
    assert!(
        terrain.contains("terrain3d") && !terrain.contains("render-3d"),
        "a dedicated server runs the CPU-only terrain runtime; acacia-terrain links {terrain:?}"
    );
    assert_eq!(
        linked_crates(&server, &render_crates),
        BTreeSet::new(),
        "a dedicated server with terrain scripts must link no render crate"
    );
}

/// A dedicated server built with C# scripts and 2D terrain takes only the
/// sprite and atlas data (`acacia-render2d/asset-data`), which
/// `Terrain2D.LocalBounds` needs to compute edge and corner extents, and links
/// no drawing code or other render crate.
#[test]
fn dedicated_server_terrain2d_scripts_reach_terrain2d_without_render_crates() {
    let packages = ["acacia-script-cs", "acacia-terrain2d"];
    let render_crates = client_only_crates(&packages);
    let client = isolated_runtime_graph("terrain2d-client", &build_runtime_features(&packages, false));
    let server = isolated_runtime_graph("terrain2d-server", &build_runtime_features(&packages, true));

    let client_render = linked_crates(&client, &render_crates);
    assert!(
        client_render.contains("acacia-render")
            && client_render.contains("acacia-render2d")
            && linked_features(&client, "acacia-render2d").contains("render"),
        "the client graph fails to show the 2D renderer and shared render stack: {client_render:?}"
    );
    assert!(client.contains_key("acacia-terrain2d-ffi"));
    assert!(linked_features(&client, "acacia-terrain2d").contains("render-2d"));
    assert!(!client.contains_key("acacia-terrain"));

    assert!(
        server.contains_key("acacia-terrain2d-ffi"),
        "dedicated-server scripts must reach Terrain2D through acacia-terrain2d-ffi"
    );
    assert!(
        server.contains_key("acacia-terrain2d"),
        "a dedicated server runs the CPU-only 2D terrain runtime"
    );
    let terrain2d = linked_features(&server, "acacia-terrain2d");
    assert!(
        !terrain2d.contains("render-2d"),
        "a dedicated server runs the CPU-only 2D terrain runtime; acacia-terrain2d links {terrain2d:?}"
    );
    assert!(!server.contains_key("acacia-terrain"));
    // Terrain2D builds its local bounds from ShapeProfile sprite frames, so a
    // dedicated server links acacia-render2d's GPU-free asset-data slice and
    // nothing else from any client-only package.
    assert_eq!(
        linked_crates(&server, &render_crates),
        BTreeSet::from(["acacia-render2d"]),
        "a dedicated server with 2D terrain scripts may link only acacia-render2d among client crates"
    );
    assert_eq!(
        linked_features(&server, "acacia-render2d"),
        BTreeSet::from(["asset-data".to_owned()]),
        "a dedicated server with 2D terrain scripts must link only acacia-render2d's asset-data slice"
    );
}

/// The acacia-runtime features acacia-build enables for `packages`: every
/// enabled package's client runtime features, or its server runtime features
/// and `server` for a dedicated server.
fn build_runtime_features(packages: &[&str], server: bool) -> Vec<String> {
    let resolved = resolve_engine_packages(packages.iter().copied()).unwrap();
    let mut features = resolved
        .enabled()
        .iter()
        .flat_map(|package| {
            if server {
                server_runtime_cargo_features_for_package(package)
            } else {
                runtime_cargo_features_for_package(package)
            }
        })
        .map(|feature| (*feature).to_owned())
        .collect::<BTreeSet<_>>();
    if server {
        features.insert("server".to_owned());
    }
    features.into_iter().collect()
}

/// The crates of the packages `packages` enable that a dedicated server never
/// links: those of packages without a server runtime feature, except crates a
/// server package owns too.
fn client_only_crates(packages: &[&str]) -> BTreeSet<&'static str> {
    let server_owned = catalog()
        .iter()
        .filter(|spec| !spec.server_runtime_features.is_empty())
        .flat_map(|spec| spec.crates.iter().copied())
        .collect::<BTreeSet<_>>();
    resolve_engine_packages(packages.iter().copied())
        .unwrap()
        .enabled()
        .iter()
        .filter_map(|package| package_spec(package))
        .filter(|spec| spec.server_runtime_features.is_empty())
        .flat_map(|spec| spec.crates.iter().copied())
        .filter(|name| !server_owned.contains(name))
        .collect()
}

/// Every package Cargo links into a crate that depends on acacia-runtime with
/// `features`, on any target, with the features it enables on each. The probe
/// resolves from a copy of the workspace lock file.
fn isolated_runtime_graph(probe: &str, features: &[String]) -> BTreeMap<String, BTreeSet<String>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let dir = std::env::temp_dir().join(format!("acacia-{probe}-probe-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{probe}-probe\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
             [workspace]\n[dependencies.acacia-runtime]\npath = {:?}\n\
             default-features = false\nfeatures = {features:?}\n",
            root.join("crates/acacia-runtime")
        ),
    )
    .unwrap();
    std::fs::copy(root.join("Cargo.lock"), dir.join("Cargo.lock")).unwrap();
    // Development and build dependencies are not linked into the executable.
    // Other targets' crates may be absent from this host's cache, so Cargo may
    // download them.
    let output = std::process::Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args(["tree", "--edges", "normal", "--prefix", "none"])
        .args(["--format", "{p}\t{f}", "--target", "all", "--manifest-path"])
        .arg(dir.join("Cargo.toml"))
        .output();
    std::fs::remove_dir_all(&dir).unwrap();
    let output = output.unwrap();
    assert!(
        output.status.success(),
        "cargo tree for the {probe} probe failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let mut graph = BTreeMap::<String, BTreeSet<String>>::new();
    for line in String::from_utf8(output.stdout).unwrap().lines() {
        let line = line.strip_suffix(" (*)").unwrap_or(line);
        let Some((package, features)) = line.split_once('\t') else {
            continue;
        };
        let name = package.split_whitespace().next().unwrap_or_default();
        graph.entry(name.to_owned()).or_default().extend(
            features
                .split(',')
                .filter(|feature| !feature.is_empty())
                .map(str::to_owned),
        );
    }
    graph
}

fn linked_features(graph: &BTreeMap<String, BTreeSet<String>>, package: &str) -> BTreeSet<String> {
    graph.get(package).cloned().unwrap_or_default()
}

fn linked_crates<'a>(graph: &BTreeMap<String, BTreeSet<String>>, crates: &BTreeSet<&'a str>) -> BTreeSet<&'a str> {
    crates
        .iter()
        .copied()
        .filter(|name| graph.contains_key(*name))
        .collect()
}
