use super::*;

#[test]
fn interaction_delta_rejects_presentation_but_allows_server_owned_core() {
    let package_inventory = ResolvedFeatureInventory {
        packages: BTreeSet::from(["acacia-render2d".to_string()]),
        features: BTreeMap::from([(
            "acacia-render2d".to_string(),
            BTreeSet::from(["asset-data".to_string()]),
        )]),
    };
    let scripting_inventory = ResolvedFeatureInventory {
        packages: BTreeSet::from(["acacia-script-cs".to_string()]),
        features: BTreeMap::from([(
            "acacia-script-cs".to_string(),
            BTreeSet::from(["acacia-core".to_string()]),
        )]),
    };
    let combined_inventory = ResolvedFeatureInventory {
        packages: BTreeSet::from([
            "acacia-render".to_string(),
            "acacia-render2d".to_string(),
            "acacia-script-cs".to_string(),
        ]),
        features: BTreeMap::from([
            (
                "acacia-render2d".to_string(),
                BTreeSet::from(["asset-data".to_string(), "render".to_string()]),
            ),
            (
                "acacia-script-cs".to_string(),
                BTreeSet::from(["acacia-core".to_string(), "dimension-3d".to_string()]),
            ),
        ]),
    };
    let mut mismatches = BTreeSet::new();

    collect_managed_server_interaction_mismatches(
        "acacia-tilemap",
        &package_inventory,
        &scripting_inventory,
        &combined_inventory,
        &crate_ownership_map(),
        &mut mismatches,
    );

    assert_eq!(mismatches.len(), 2, "{mismatches:#?}");
    assert!(
        mismatches
            .iter()
            .any(|mismatch| { mismatch.contains("activates crate acacia-render ") })
    );
    assert!(
        mismatches
            .iter()
            .any(|mismatch| { mismatch.contains("enables acacia-render2d/render ") })
    );
    assert!(
        mismatches
            .iter()
            .all(|mismatch| !mismatch.contains("acacia-script-cs/dimension-3d")),
        "server-owned core dimension propagation is expected: {mismatches:#?}"
    );
}

/// The renderer's crates and the client crate a tilemap server takes the data
/// of, as their manifests have them.
const RENDER_CRATES: &[(&str, &str)] = &[
    ("acacia-gpu", ""),
    (
        "acacia-render",
        "[dependencies]\nacacia-gpu = { path = \"../acacia-gpu\" }\n",
    ),
    (
        "acacia-render2d",
        r#"
[features]
default = ["render"]
asset-data = []
render = ["asset-data", "dep:acacia-render"]

[dependencies]
acacia-render = { path = "../acacia-render", optional = true }
"#,
    ),
];

const TILEMAP: &str = r#"
[features]
default = ["render"]
tilemap2d = ["dep:acacia-render2d"]
render = ["tilemap2d", "acacia-render2d/render"]

[dependencies]
acacia-render2d = { path = "../acacia-render2d", default-features = false, features = ["asset-data"], optional = true }
"#;

const TILEMAP_DATA: &str = r#""dep:acacia-tilemap", "acacia-tilemap?/tilemap2d""#;

/// What the contract refuses in a workspace where acacia-runtime has every
/// server feature of the catalog. A feature turns on what `features` gives it
/// and is otherwise empty; the client features are those of a tilemap player.
fn client_only(features: &[(&str, &str)], tilemap: &str) -> Vec<String> {
    let mut runtime = BTreeMap::from([
        ("server", ""),
        (
            "acacia-rendering2d",
            r#""dep:acacia-render2d", "acacia-render2d/render""#,
        ),
        (
            "acacia-tilemap",
            r#""acacia-rendering2d", "dep:acacia-tilemap", "acacia-tilemap/render""#,
        ),
    ]);
    for spec in catalog() {
        runtime.extend(spec.server_runtime_features.iter().map(|feature| (*feature, "")));
    }
    runtime.extend(features.iter().copied());
    let features = runtime
        .iter()
        .map(|(name, entries)| format!("{name} = [{entries}]\n"))
        .collect::<String>();
    let runtime = format!(
        r#"
[features]
{features}
[dependencies]
acacia-render2d = {{ path = "../acacia-render2d", optional = true }}
acacia-tilemap = {{ path = "../acacia-tilemap", default-features = false, optional = true }}
"#
    );
    let mut members = RENDER_CRATES.to_vec();
    members.extend([("acacia-tilemap", tilemap), ("acacia-runtime", runtime.as_str())]);
    let workspace = CargoWorkspace::fixture("", &members).unwrap();
    client_only_mismatches(&workspace, &crate_ownership_map())
        .unwrap()
        .into_iter()
        .map(|mismatch| mismatch.split(';').next().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn a_server_takes_the_data_of_a_client_crate() {
    assert_eq!(
        client_only(&[("internal-server-tilemap", TILEMAP_DATA)], TILEMAP),
        Vec::<String>::new()
    );
}

#[test]
fn a_server_feature_whose_forward_reaches_the_renderer_is_refused_with_its_path() {
    assert_eq!(
        client_only(
            &[(
                "internal-server-tilemap",
                r#""dep:acacia-tilemap", "acacia-tilemap?/render""#
            )],
            TILEMAP
        ),
        [concat!(
            "dedicated-server package acacia-tilemap turns on acacia-render2d/render, which only a client has: ",
            "acacia-runtime/internal-server-tilemap -> acacia-tilemap/render -> acacia-render2d/render"
        )]
    );
}

#[test]
fn a_strong_forward_that_turns_on_the_client_feature_of_its_dependency_is_refused() {
    // Without the `?`, Cargo also turns on the feature an optional dependency
    // shares its name with: here the tilemap player, renderer and all.
    assert_eq!(
        client_only(
            &[(
                "internal-server-tilemap",
                r#""dep:acacia-tilemap", "acacia-tilemap/tilemap2d""#
            )],
            TILEMAP
        ),
        [concat!(
            "dedicated-server package acacia-tilemap turns on acacia-runtime/acacia-tilemap, which only a client has: ",
            "acacia-runtime/internal-server-tilemap -> acacia-runtime/acacia-tilemap"
        )]
    );
}

#[test]
fn a_client_crate_a_server_links_whole_is_refused() {
    let with_default_features = TILEMAP.replace("default-features = false, ", "");
    assert_eq!(
        client_only(&[("internal-server-tilemap", TILEMAP_DATA)], &with_default_features),
        [concat!(
            "dedicated-server package acacia-tilemap turns on acacia-render2d/default, which only a client has: ",
            "acacia-runtime/internal-server-tilemap -> acacia-tilemap/tilemap2d -> acacia-render2d/default"
        )]
    );

    let linked = "[features]\ntilemap2d = []\n[dependencies]\nacacia-render = { path = \"../acacia-render\" }\n";
    assert_eq!(
        client_only(&[("internal-server-tilemap", TILEMAP_DATA)], linked),
        [concat!(
            "dedicated-server package acacia-tilemap turns on acacia-render, which only a client has: ",
            "acacia-runtime/internal-server-tilemap -> acacia-tilemap -> acacia-render"
        )]
    );
}

#[test]
fn a_client_feature_only_two_server_packages_together_turn_on_is_refused() {
    // Neither package has the fault alone: physics forwards weakly to a crate
    // that only the tilemap package links.
    let physics = ("acacia-physics2d", r#""acacia-tilemap?/render""#);
    assert_eq!(client_only(&[physics], TILEMAP), Vec::<String>::new());
    assert_eq!(
        client_only(&[physics, ("internal-server-tilemap", TILEMAP_DATA)], TILEMAP),
        [concat!(
            "dedicated-server package acacia-physics2d turns on acacia-render2d/render, which only a client has: ",
            "acacia-runtime/acacia-physics2d -> acacia-tilemap/render -> acacia-render2d/render"
        )]
    );
}

#[test]
fn every_server_package_with_a_client_feature_is_refused() {
    let faulty = r#""dep:acacia-tilemap", "acacia-tilemap?/render""#;
    assert_eq!(
        client_only(
            &[("internal-server-tilemap", faulty), ("acacia-networking", faulty)],
            TILEMAP
        ),
        [
            concat!(
                "dedicated-server package acacia-networking turns on acacia-render2d/render, which only a client has: ",
                "acacia-runtime/acacia-networking -> acacia-tilemap/render -> acacia-render2d/render"
            ),
            concat!(
                "dedicated-server package acacia-tilemap turns on acacia-render2d/render, which only a client has: ",
                "acacia-runtime/internal-server-tilemap -> acacia-tilemap/render -> acacia-render2d/render"
            ),
        ]
    );
}
