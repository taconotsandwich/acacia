use std::collections::BTreeMap;

use super::groups::{CatalogAsset, ContentGroup, ContentGroupError, DeliveryPlan, GroupClosure, content_groups};
use super::residency::{BankResidencyError, Residency, memory_line, residency_lines};

const MANIFEST: &str = r#"
[project]
name = "forest"

[assets.content_groups.forest]
labels = ["birds", "ambience"]
always_loaded = true

[assets.content_groups.town]
labels = ["bells"]

[assets.content_groups.empty]
labels = ["nothing"]

[assets.labels]
birds = ["event-birds"]
ambience = ["event-birds", "wind"]
bells = ["event-bells", "gone"]
"#;

fn asset(id: &str, dependencies: &[&str]) -> CatalogAsset {
    let extension = if id.starts_with("event") { "acaciadata" } else { "wav" };
    CatalogAsset {
        id: id.to_owned(),
        name: id.to_owned(),
        path: format!("assets/{id}.{extension}"),
        dependencies: dependencies.iter().map(|id| (*id).to_owned()).collect(),
    }
}

/// Two events sharing one clip, an unknown dependency, and a loop of events.
fn catalog() -> BTreeMap<String, CatalogAsset> {
    [
        asset("event-birds", &["chirp", "shared", "event-loop"]),
        asset("event-loop", &["event-birds"]),
        asset("event-bells", &["toll", "shared", "gone-too"]),
        asset("chirp", &[]),
        asset("toll", &[]),
        asset("shared", &[]),
        asset("wind", &[]),
    ]
    .into_iter()
    .map(|asset| (asset.id.clone(), asset))
    .collect()
}

fn plan() -> DeliveryPlan {
    let catalog = catalog();
    DeliveryPlan::resolve(content_groups(MANIFEST).unwrap(), |id| Ok(catalog.get(id).cloned())).unwrap()
}

fn ids(closure: &GroupClosure) -> Vec<&str> {
    closure.assets.iter().map(|asset| asset.id.as_str()).collect()
}

fn wav(frames: u32) -> Vec<u8> {
    let data = frames * 2;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&48_000u32.to_le_bytes());
    bytes.extend_from_slice(&96_000u32.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    bytes.resize(bytes.len() + data as usize, 0);
    bytes
}

fn single_clip_group(name: &str, clip: &str) -> GroupClosure {
    GroupClosure {
        group: ContentGroup {
            name: name.to_owned(),
            always_loaded: false,
            roots: vec![clip.to_owned()],
        },
        assets: vec![asset(clip, &[])],
        missing: Vec::new(),
    }
}

/// The closure's clips at a thousand frames each, and how many reads it took.
fn load(residency: &mut Residency, closure: &GroupClosure) -> usize {
    let mut reads = 0;
    residency
        .load(closure, |_| {
            reads += 1;
            Ok(wav(1_000))
        })
        .unwrap();
    reads
}

/// A thousand frames of mono PCM.
const CLIP_BYTES: u64 = 4_000;

#[test]
fn a_group_closes_over_its_labels_and_their_dependencies_once_each() {
    let groups = content_groups(MANIFEST).unwrap();
    let names: Vec<&str> = groups.iter().map(|group| group.name.as_str()).collect();
    assert_eq!(names, ["empty", "forest", "town"]);
    assert!(groups[1].always_loaded);
    assert_eq!(groups[1].roots, ["event-birds", "wind"]);
    assert!(groups[0].roots.is_empty(), "an undefined label names nothing");

    let plan = plan();
    assert_eq!(
        ids(plan.group("forest").unwrap()),
        ["event-birds", "wind", "chirp", "shared", "event-loop"]
    );
    assert_eq!(ids(plan.group("town").unwrap()), ["event-bells", "toll", "shared"]);
}

#[test]
fn a_manifest_that_does_not_parse_says_why() {
    assert!(matches!(
        content_groups("[assets"),
        Err(ContentGroupError::ParseManifest(_))
    ));
    assert_eq!(content_groups("").unwrap(), Vec::new());
    assert_eq!(
        DeliveryPlan::default().summary(),
        "The project declares no content groups."
    );
}

#[test]
fn a_shared_asset_counts_in_each_group_and_once_in_the_total() {
    let plan = plan();
    assert_eq!(plan.unique_assets(), 7);
    let shared = plan.shared();
    assert_eq!(shared.len(), 1);
    assert_eq!(shared["shared"], ["forest", "town"]);
    assert_eq!(
        plan.summary(),
        "empty: 0 assets, 0 shared\n\
         forest: 5 assets, 1 shared, always loaded\n\
         town: 3 assets, 1 shared\n\
         Total: 7 assets, 1 shared"
    );
    assert!(
        plan.closure_lines("town")
            .contains("assets/shared.wav (shared with forest)")
    );
    assert!(plan.closure_lines("town").contains("assets/toll.wav\n"));
}

#[test]
fn a_missing_dependency_names_who_wanted_it() {
    let plan = plan();
    assert_eq!(
        plan.missing_lines(),
        "town: a label names gone, which the project does not hold\n\
         town: event-bells depends on gone-too, which the project does not hold"
    );
    let mut residency = Residency::default();
    load(&mut residency, plan.group("town").unwrap());
    assert_eq!(
        residency.failure_lines(),
        "town: gone is missing\ntown: gone-too is missing"
    );
}

#[test]
fn a_clip_two_groups_share_is_read_and_charged_once() {
    let plan = plan();
    let mut residency = Residency::default();
    assert_eq!(load(&mut residency, plan.group("forest").unwrap()), 3);
    let alone = residency.memory();
    assert_eq!(alone.pcm_bytes, 3 * CLIP_BYTES);

    assert_eq!(
        load(&mut residency, plan.group("town").unwrap()),
        1,
        "the shared clip comes from the bank that holds it"
    );
    assert_eq!(residency.memory().pcm_bytes, 4 * CLIP_BYTES);

    residency.unload("forest").unwrap();
    assert_eq!(
        residency.memory().pcm_bytes,
        2 * CLIP_BYTES,
        "the shared clip stays for the group still holding it"
    );
    residency.unload("town").unwrap();
    assert_eq!(residency.memory().resident_bytes(), 0);
}

#[test]
fn an_unload_waits_for_every_active_reference() {
    let closure = single_clip_group("forest", "wind");
    let mut residency = Residency::default();
    load(&mut residency, &closure);
    residency.retain("forest").unwrap();
    residency.retain("forest").unwrap();

    residency.unload("forest").unwrap();
    assert_eq!(
        residency_lines(&residency.banks()),
        "forest: 1 assets, pinned, 2 references, unloading"
    );
    assert_eq!(residency.memory().pcm_bytes, CLIP_BYTES);
    let error = residency.retain("forest").unwrap_err();
    assert!(
        matches!(
            error,
            BankResidencyError::Audio(acacia_audio::AudioError::InvalidParameter {
                name: "audio bank",
                reason: "bank unload is pending",
            })
        ),
        "a bank on its way out takes no new reference: {error}"
    );

    residency.release("forest").unwrap();
    assert_eq!(residency.memory().pcm_bytes, CLIP_BYTES);
    assert_eq!(residency.banks().len(), 1);

    residency.release("forest").unwrap();
    assert!(residency.banks().is_empty());
    assert_eq!(residency.memory().resident_bytes(), 0);
    assert!(matches!(
        residency.release("forest"),
        Err(BankResidencyError::NoReference { .. })
    ));
    assert!(matches!(
        residency.unload("forest"),
        Err(BankResidencyError::NotLoaded { .. })
    ));
}

#[test]
fn trim_keeps_what_is_pinned_or_referenced() {
    let mut residency = Residency::default();
    for (group, clip) in [("pinned", "a"), ("held", "b"), ("free", "c")] {
        load(&mut residency, &single_clip_group(group, clip));
    }
    residency.set_pinned("held", false).unwrap();
    residency.set_pinned("free", false).unwrap();
    residency.retain("held").unwrap();

    let left = residency.trim(0);
    assert_eq!(left.pcm_bytes, 2 * CLIP_BYTES);
    assert_eq!(
        residency_lines(&residency.banks()),
        "held: 1 assets, 1 references\npinned: 1 assets, pinned"
    );

    residency.set_pinned("pinned", false).unwrap();
    residency.release("held").unwrap();
    assert_eq!(residency.trim(0).resident_bytes(), 0);
    assert!(residency.banks().is_empty());
}

#[test]
fn a_clip_over_the_memory_limit_is_a_visible_failure() {
    let mut residency = Residency::default();
    residency.set_limit(100).unwrap();
    load(&mut residency, &single_clip_group("forest", "wind"));

    let failures = residency.failure_lines();
    assert!(failures.starts_with("forest: wind: "), "{failures}");
    assert!(failures.contains("memory budget"), "{failures}");
    let memory = residency.memory();
    assert_eq!(memory.resident_bytes(), 0);
    assert!(memory.rejected_allocations > 0);
    let line = memory_line(memory);
    assert!(line.contains("limit 100 B"), "{line}");
    assert!(
        line.ends_with(&format!("{} rejected", memory.rejected_allocations)),
        "{line}"
    );
    assert_eq!(
        residency_lines(&residency.banks()),
        "forest: 0 assets, pinned",
        "the group is resident without the clip that did not fit"
    );

    residency.unload("forest").unwrap();
    assert_eq!(residency.failure_lines(), "");
    residency.set_limit(u64::MAX).unwrap();
    load(&mut residency, &single_clip_group("forest", "wind"));
    assert_eq!(residency.failure_lines(), "");
    assert_eq!(residency.memory().pcm_bytes, CLIP_BYTES);
}

#[test]
fn a_clip_the_project_cannot_read_is_a_failure_of_its_group() {
    let mut residency = Residency::default();
    residency
        .load(&single_clip_group("forest", "wind"), |_| Err("the file is gone".into()))
        .unwrap();
    assert_eq!(residency.failure_lines(), "forest: wind: the file is gone");
}

/// An asset of the catalog carries what its last import found it needs. An
/// id the catalog does not hold is no asset.
#[test]
fn a_catalog_asset_carries_the_dependencies_its_import_found() {
    use acacia_editor_protocol::routes::api;
    use acacia_editor_rs::{EditorContext, json};

    use crate::editor::Editor;

    let editor = Editor::new(|route, arguments| match route {
        api::ASSETS_EDITOR_ASSETS_GET_DEPENDENCIES if arguments["id"] == "event-birds" => {
            Ok(json!({ "directDependencies": ["chirp", "wind"] }))
        }
        _ => Err(format!("No route '{route}' in this editor")),
    });
    let (found, unknown) = editor.inside(|| {
        let context = EditorContext::current().unwrap();
        let assets = [json!({ "id": "event-birds", "name": "Birds", "path": "assets/birds.acaciadata" })];
        (
            super::catalog_asset(&context, &assets, "event-birds"),
            super::catalog_asset(&context, &assets, "gone"),
        )
    });
    assert_eq!(
        found.unwrap(),
        Some(CatalogAsset {
            id: "event-birds".to_owned(),
            name: "Birds".to_owned(),
            path: "assets/birds.acaciadata".to_owned(),
            dependencies: vec!["chirp".to_owned(), "wind".to_owned()],
        })
    );
    assert_eq!(unknown.unwrap(), None);
}
