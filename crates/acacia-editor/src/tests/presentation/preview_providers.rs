use std::collections::VecDeque;

use acacia_editor_protocol::assets::{AssetPreviewAsset, AssetPreviewRequest};

use crate::presentation::asset_structure::AssetStructurePanel;
use crate::presentation::preview::asset_preview_context;
use crate::presentation::preview::provider::{
    AssetPreviewBackend, AssetPreviewOutcome, AssetPreviewOwner, AssetPreviewProvider, AssetPreviewReply,
    AssetPreviewStatus, AssetPreviewTarget, AssetPreviewToken, asset_preview_provider_for,
};
use crate::state::{AssetEntry, EditorState};

const WAVE: &str = "Acacia.Audio.Wave";
const BANK: &str = "Acacia.Audio.Bank";

#[derive(Default)]
struct FakeBackend {
    open_outcomes: VecDeque<AssetPreviewOutcome>,
    poll_replies: VecDeque<AssetPreviewReply>,
    opened: Vec<(String, AssetPreviewToken, AssetPreviewRequest)>,
    polled: Vec<AssetPreviewToken>,
    released: Vec<AssetPreviewToken>,
}

impl FakeBackend {
    fn opened_assets(&self) -> Vec<&str> {
        self.opened
            .iter()
            .map(|(_, _, request)| request.asset.id.as_str())
            .collect()
    }

    fn token(&self, index: usize) -> AssetPreviewToken {
        self.opened[index].1
    }
}

impl AssetPreviewBackend for FakeBackend {
    fn open(&mut self, provider: &str, request: &AssetPreviewRequest) -> AssetPreviewReply {
        let token = AssetPreviewToken(request.request);
        self.opened.push((provider.to_owned(), token, request.clone()));
        AssetPreviewReply {
            token,
            outcome: self.open_outcomes.pop_front().unwrap_or(AssetPreviewOutcome::Pending),
        }
    }

    fn poll(&mut self, _provider: &str, token: AssetPreviewToken) -> AssetPreviewReply {
        self.polled.push(token);
        self.poll_replies.pop_front().unwrap_or(AssetPreviewReply {
            token,
            outcome: AssetPreviewOutcome::Pending,
        })
    }

    fn release(&mut self, _provider: &str, token: AssetPreviewToken) {
        self.released.push(token);
    }
}

fn provider(id: &str, data_types: &[&str], extensions: &[&str], order: i32) -> AssetPreviewProvider {
    crate::initialize_editor_registry();
    AssetPreviewProvider {
        id: id.to_owned(),
        display_name: id.to_owned(),
        data_types: data_types.iter().map(|name| (*name).to_owned()).collect(),
        extensions: extensions.iter().map(|name| (*name).to_owned()).collect(),
        order,
    }
}

fn typed_asset(id: &str, data_type: &str) -> AssetEntry {
    AssetEntry::new(id, id, "acacia.data", format!("assets/{id}.acaciadata")).with_data_type_name(data_type)
}

fn ready(detail: &str) -> AssetPreviewOutcome {
    AssetPreviewOutcome::Ready {
        detail: detail.to_owned(),
        message: String::new(),
    }
}

fn target<'a>(project: &'a str, asset: Option<&'a AssetEntry>) -> AssetPreviewTarget<'a> {
    AssetPreviewTarget {
        project_path: project,
        asset,
        panel_visible: true,
        renders_3d: false,
    }
}

fn wave_owner(backend: &mut FakeBackend) -> AssetPreviewOwner {
    let mut owner = AssetPreviewOwner::default();
    owner.set_providers(vec![provider("wave", &[WAVE], &[], 0)], backend);
    owner
}

#[test]
fn a_typed_asset_selects_its_provider_by_data_type_alone() {
    let providers = [
        provider("by-extension", &[], &[".acaciadata"], 0),
        provider("bank", &[BANK], &[], 1),
        provider("wave", &[WAVE], &[], 2),
    ];
    let selected =
        |asset: &AssetEntry| asset_preview_provider_for(&providers, asset, false).map(|provider| provider.id.clone());
    assert_eq!(selected(&typed_asset("a", WAVE)).as_deref(), Some("wave"));
    assert_eq!(selected(&typed_asset("b", BANK)).as_deref(), Some("bank"));
    assert_eq!(selected(&typed_asset("c", "Acacia.Other")), None);
}

#[test]
fn an_asset_without_a_data_type_selects_by_extension() {
    let providers = [
        provider("typed", &[WAVE], &[], 0),
        provider("dotted", &[], &[".OGG"], 1),
        provider("bare", &[], &["flac"], 2),
    ];
    let selected = |path: &str| {
        let asset = AssetEntry::new("a", "a", "acacia.audio", path);
        asset_preview_provider_for(&providers, &asset, false).map(|provider| provider.id.clone())
    };
    assert_eq!(selected("assets/a.ogg").as_deref(), Some("dotted"));
    assert_eq!(selected("assets/a.FLAC").as_deref(), Some("bare"));
    assert_eq!(selected("assets/a.wav"), None);
    assert_eq!(selected("assets/noextension"), None);
}

#[test]
fn malformed_declared_extensions_never_match_an_asset() {
    let providers = [
        provider("double-dot", &[], &["..ogg"], 0),
        provider("multi-part", &[], &[".tar.gz"], 1),
        provider("padded", &[], &[".ogg "], 2),
    ];
    let ogg = AssetEntry::new("a", "a", "acacia.audio", "assets/a.ogg");
    let gz = AssetEntry::new("b", "b", "acacia.archive", "assets/a.tar.gz");
    assert_eq!(asset_preview_provider_for(&providers, &ogg, false), None);
    assert_eq!(asset_preview_provider_for(&providers, &gz, false), None);
}

#[test]
fn the_lowest_order_then_the_lowest_id_previews_an_asset() {
    let asset = typed_asset("a", WAVE);
    let providers = [
        provider("z-first", &[WAVE], &[], -1),
        provider("a-later", &[WAVE], &[], 5),
        provider("b-tied", &[WAVE], &[], 9),
        provider("a-tied", &[WAVE], &[], 9),
    ];
    assert_eq!(
        asset_preview_provider_for(&providers, &asset, false).unwrap().id,
        "z-first"
    );
    assert_eq!(
        asset_preview_provider_for(&providers[2..], &asset, false).unwrap().id,
        "a-tied"
    );
}

#[test]
fn an_asset_the_panel_renders_itself_opens_no_provider() {
    let image = AssetEntry::new("image", "image", "acacia.image.texture", "assets/a.png");
    let providers = [provider("png", &[], &[".png"], 0)];
    assert_eq!(asset_preview_provider_for(&providers, &image, false), None);

    let mut backend = FakeBackend::default();
    let mut owner = AssetPreviewOwner::default();
    owner.set_providers(providers.to_vec(), &mut backend);
    owner.sync(&target("/p", Some(&image)), &mut backend);
    assert!(backend.opened.is_empty());
    assert_eq!(owner.status(), None);
}

#[test]
fn an_open_request_carries_what_the_provider_needs() {
    let asset = typed_asset("a", WAVE).with_import_action_sha256("digest");
    let mut backend = FakeBackend::default();
    let mut owner = wave_owner(&mut backend);
    owner.sync(&target("/p", Some(&asset)), &mut backend);
    let (provider, _, request) = &backend.opened[0];
    assert_eq!(provider, "wave");
    assert_eq!(
        *request,
        AssetPreviewRequest {
            request: request.request,
            project: "/p".to_owned(),
            asset: AssetPreviewAsset {
                id: "a".to_owned(),
                path: "assets/a.acaciadata".to_owned(),
                kind: "acacia.data".to_owned(),
                data_type: Some(WAVE.to_owned()),
                revision: "digest".to_owned(),
            },
        }
    );
}

#[test]
fn switching_the_asset_releases_the_old_preview_before_the_new_one_opens() {
    let (first, second) = (typed_asset("first", WAVE), typed_asset("second", WAVE));
    let mut backend = FakeBackend::default();
    let mut owner = wave_owner(&mut backend);

    owner.sync(&target("/p", Some(&first)), &mut backend);
    assert!(backend.released.is_empty());
    owner.sync(&target("/p", Some(&second)), &mut backend);
    assert_eq!(backend.released, vec![backend.token(0)]);
    assert_eq!(backend.opened_assets(), vec!["first", "second"]);
    assert_ne!(backend.token(0), backend.token(1));
    assert_eq!(owner.status().unwrap().asset_id, "second");

    // Staying on an asset keeps its preview.
    owner.sync(&target("/p", Some(&second)), &mut backend);
    assert_eq!(backend.opened.len(), 2);
    assert_eq!(backend.released.len(), 1);

    // Leaving the provider's assets releases it with nothing to replace it.
    let other = typed_asset("other", "Acacia.Other");
    owner.sync(&target("/p", Some(&other)), &mut backend);
    assert_eq!(backend.released, vec![backend.token(0), backend.token(1)]);
    assert_eq!(owner.status(), None);
}

#[test]
fn closing_or_changing_the_project_releases_the_preview() {
    let asset = typed_asset("a", WAVE);
    let mut backend = FakeBackend::default();
    let mut owner = wave_owner(&mut backend);

    owner.sync(&target("/one", Some(&asset)), &mut backend);
    // The same asset id in another project is another preview.
    owner.sync(&target("/two", Some(&asset)), &mut backend);
    assert_eq!(backend.released, vec![backend.token(0)]);
    assert_eq!(backend.opened.len(), 2);

    owner.sync(&target("", None), &mut backend);
    assert_eq!(backend.released, vec![backend.token(0), backend.token(1)]);
    assert_eq!(backend.opened.len(), 2);
    assert_eq!(owner.status(), None);
}

#[test]
fn reloading_extensions_releases_the_preview_and_opens_from_the_new_declarations() {
    let asset = typed_asset("a", WAVE);
    let mut backend = FakeBackend::default();
    let mut owner = wave_owner(&mut backend);
    owner.sync(&target("/p", Some(&asset)), &mut backend);

    // The code is retired first: nothing may open against it.
    owner.set_providers(Vec::new(), &mut backend);
    assert_eq!(backend.released, vec![backend.token(0)]);
    assert_eq!(owner.status(), None);
    assert!(owner.is_idle());
    owner.sync(&target("/p", Some(&asset)), &mut backend);
    assert_eq!(backend.opened.len(), 1);

    owner.set_providers(vec![provider("reloaded", &[WAVE], &[], 0)], &mut backend);
    assert_eq!(backend.released.len(), 1);
    owner.sync(&target("/p", Some(&asset)), &mut backend);
    assert_eq!(backend.opened[1].0, "reloaded");
    assert_ne!(backend.token(0), backend.token(1));
}

#[test]
fn hiding_the_panel_releases_the_preview_and_showing_it_opens_a_new_one() {
    let asset = typed_asset("a", WAVE);
    let mut backend = FakeBackend::default();
    let mut owner = wave_owner(&mut backend);
    owner.sync(&target("/p", Some(&asset)), &mut backend);

    let hidden = AssetPreviewTarget {
        panel_visible: false,
        ..target("/p", Some(&asset))
    };
    owner.sync(&hidden, &mut backend);
    assert_eq!(backend.released, vec![backend.token(0)]);
    assert_eq!(owner.status(), None);

    owner.sync(&target("/p", Some(&asset)), &mut backend);
    assert_eq!(backend.opened.len(), 2);
}

#[test]
fn a_reimport_or_a_rename_opens_a_new_preview() {
    let asset = typed_asset("a", WAVE).with_import_action_sha256("one");
    let reimported = typed_asset("a", WAVE).with_import_action_sha256("two");
    let renamed = AssetEntry {
        path: "assets/renamed.acaciadata".to_owned(),
        ..reimported.clone()
    };
    let mut backend = FakeBackend::default();
    let mut owner = wave_owner(&mut backend);

    owner.sync(&target("/p", Some(&asset)), &mut backend);
    owner.sync(&target("/p", Some(&reimported)), &mut backend);
    assert_eq!(backend.released, vec![backend.token(0)]);
    owner.sync(&target("/p", Some(&renamed)), &mut backend);
    assert_eq!(backend.released, vec![backend.token(0), backend.token(1)]);
    assert_eq!(backend.opened.len(), 3);
}

#[test]
fn a_pending_preview_is_polled_until_it_finishes_and_then_left_alone() {
    let asset = typed_asset("a", WAVE);
    let mut backend = FakeBackend::default();
    let mut owner = wave_owner(&mut backend);
    owner.sync(&target("/p", Some(&asset)), &mut backend);
    assert_eq!(owner.status().unwrap().outcome, AssetPreviewOutcome::Pending);
    assert!(backend.polled.is_empty());

    owner.sync(&target("/p", Some(&asset)), &mut backend);
    assert_eq!(backend.polled, vec![backend.token(0)]);
    assert_eq!(owner.status().unwrap().outcome, AssetPreviewOutcome::Pending);

    backend.poll_replies.push_back(AssetPreviewReply {
        token: backend.token(0),
        outcome: ready("Decoded"),
    });
    owner.sync(&target("/p", Some(&asset)), &mut backend);
    assert_eq!(owner.status().unwrap().outcome, ready("Decoded"));
    assert_eq!(backend.polled.len(), 2);

    owner.sync(&target("/p", Some(&asset)), &mut backend);
    assert_eq!(backend.polled.len(), 2);
    assert!(backend.released.is_empty());
}

#[test]
fn a_late_completion_cannot_replace_the_current_preview() {
    let (first, second) = (typed_asset("first", WAVE), typed_asset("second", WAVE));
    let mut backend = FakeBackend::default();
    let mut owner = wave_owner(&mut backend);
    owner.sync(&target("/p", Some(&first)), &mut backend);
    owner.sync(&target("/p", Some(&second)), &mut backend);
    let (old, current) = (backend.token(0), backend.token(1));
    assert_eq!(backend.released, vec![old]);

    // Delivered directly: refused, and what it produced is freed again.
    let late = AssetPreviewReply {
        token: old,
        outcome: ready("First"),
    };
    assert!(!owner.complete("wave", late.clone(), &mut backend));
    assert_eq!(owner.status().unwrap().asset_id, "second");
    assert_eq!(owner.status().unwrap().outcome, AssetPreviewOutcome::Pending);
    assert_eq!(backend.released, vec![old, old]);

    // Answering a poll of the current preview: refused the same way.
    backend.poll_replies.push_back(late.clone());
    owner.sync(&target("/p", Some(&second)), &mut backend);
    assert_eq!(owner.status().unwrap().outcome, AssetPreviewOutcome::Pending);
    assert_eq!(backend.released, vec![old, old, old]);

    // The current preview still completes.
    assert!(owner.complete(
        "wave",
        AssetPreviewReply {
            token: current,
            outcome: ready("Second"),
        },
        &mut backend
    ));
    assert_eq!(owner.status().unwrap().outcome, ready("Second"));

    // It is not replaced once done, and is not released for that.
    assert!(!owner.complete(
        "wave",
        AssetPreviewReply {
            token: current,
            outcome: ready("Again"),
        },
        &mut backend
    ));
    assert!(!owner.complete("wave", late, &mut backend));
    assert_eq!(owner.status().unwrap().outcome, ready("Second"));
    assert!(!backend.released.contains(&current));
}

#[test]
fn a_late_completion_cannot_revive_a_released_preview() {
    let asset = typed_asset("a", WAVE);
    let mut backend = FakeBackend::default();
    let mut owner = wave_owner(&mut backend);
    owner.sync(&target("/p", Some(&asset)), &mut backend);
    let token = backend.token(0);
    owner.sync(&target("", None), &mut backend);

    let applied = owner.complete(
        "wave",
        AssetPreviewReply {
            token,
            outcome: ready("Late"),
        },
        &mut backend,
    );
    assert!(!applied);
    assert_eq!(owner.status(), None);
    assert_eq!(backend.released, vec![token, token]);
}

fn panel_text(state: &EditorState, status: Option<AssetPreviewStatus>) -> (String, String, bool) {
    let mut snapshot = state.snapshot();
    snapshot.presentation.asset_preview = status;
    let (_, detail, message, has_preview) =
        asset_preview_context(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
    (detail, message, has_preview)
}

#[test]
fn a_provider_failure_appears_in_the_panel_and_leaves_the_editor_usable() {
    let (broken, working) = (typed_asset("broken", WAVE), typed_asset("working", WAVE));
    let mut state = EditorState::default();
    state.set_assets(vec![broken.clone(), working.clone()]);
    state.select_asset("broken");

    let mut backend = FakeBackend::default();
    backend
        .open_outcomes
        .push_back(AssetPreviewOutcome::Failed("no decoder".to_owned()));
    let mut owner = wave_owner(&mut backend);
    owner.sync(&target("/p", Some(&broken)), &mut backend);

    let (detail, _, has_preview) = panel_text(&state, owner.status());
    assert!(detail.contains("no decoder"), "{detail}");
    assert!(detail.contains("wave"), "{detail}");
    assert!(!has_preview);

    // A failed preview is not asked again, whatever the frame rate.
    owner.sync(&target("/p", Some(&broken)), &mut backend);
    assert_eq!(backend.opened.len(), 1);
    assert!(backend.polled.is_empty());

    // Moving on releases it, and the next asset previews as usual.
    owner.sync(&target("/p", Some(&working)), &mut backend);
    assert_eq!(backend.released, vec![backend.token(0)]);
    assert_eq!(owner.status().unwrap().outcome, AssetPreviewOutcome::Pending);

    // So does a failure while polling.
    backend.poll_replies.push_back(AssetPreviewReply {
        token: backend.token(1),
        outcome: AssetPreviewOutcome::Failed("device lost".to_owned()),
    });
    owner.sync(&target("/p", Some(&working)), &mut backend);
    state.select_asset("working");
    let (detail, _, _) = panel_text(&state, owner.status());
    assert!(detail.contains("device lost"), "{detail}");
}

#[test]
fn the_panel_shows_a_providers_text_only_for_the_asset_it_previews() {
    let (a, b) = (typed_asset("a", WAVE), typed_asset("b", WAVE));
    let mut state = EditorState::default();
    state.set_assets(vec![a, b]);
    state.select_asset("a");
    let status = |asset_id: &str, outcome| AssetPreviewStatus {
        asset_id: asset_id.to_owned(),
        provider: "Wave Preview".to_owned(),
        outcome,
    };

    let (detail, message, has_preview) = panel_text(
        &state,
        Some(status(
            "a",
            AssetPreviewOutcome::Ready {
                detail: "2.5 s, 48 kHz".to_owned(),
                message: "Press play".to_owned(),
            },
        )),
    );
    assert_eq!(detail, "2.5 s, 48 kHz");
    assert_eq!(message, "Press play");
    assert!(!has_preview);

    let (detail, _, _) = panel_text(&state, Some(status("a", ready(""))));
    assert!(detail.contains("Wave Preview"), "{detail}");
    let (detail, _, _) = panel_text(&state, Some(status("a", AssetPreviewOutcome::Pending)));
    assert!(detail.contains("Wave Preview"), "{detail}");

    // What the owner last said about another asset, before it has followed
    // the selection, stays out of the panel.
    let (detail, _, _) = panel_text(
        &state,
        Some(status("b", AssetPreviewOutcome::Failed("no decoder".to_owned()))),
    );
    assert!(!detail.contains("no decoder"), "{detail}");
}

#[test]
fn repeated_open_and_close_returns_every_preview_it_took() {
    let assets: Vec<_> = (0..4).map(|index| typed_asset(&format!("a{index}"), WAVE)).collect();
    let mut backend = FakeBackend::default();
    let mut owner = wave_owner(&mut backend);

    for round in 0..50 {
        owner.sync(&target("/p", Some(&assets[round % assets.len()])), &mut backend);
        if round % 7 == 0 {
            owner.sync(&target("", None), &mut backend);
        }
    }
    owner.release(&mut backend);

    let mut opened: Vec<_> = backend.opened.iter().map(|(_, token, _)| token.0).collect();
    let mut released: Vec<_> = backend.released.iter().map(|token| token.0).collect();
    opened.sort_unstable();
    released.sort_unstable();
    assert_eq!(opened, released);
    opened.dedup();
    assert_eq!(opened.len(), released.len(), "a token was reused");
    assert_eq!(owner.status(), None);
}
