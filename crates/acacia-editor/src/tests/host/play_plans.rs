//! The routes that list, choose and start the plans of Play, and the presets
//! this crate's tests register.

use acacia_asset::RuntimeRole;
use acacia_project::manifest::engine_packages_manifest_bytes;
use acacia_project::play_plan::{InstanceSpec, InstanceTarget, PlayPlan};

use crate::package::{PlayPreset, PresetCount, PresetCounts};
use crate::session::CLIENT_PLAN;

use super::*;

/// A preset with a number of every kind. Its clients are given the name of
/// the project's folder, and its bots refer to its server. A project has its
/// package from its own list or from `acacia-http-server`, which requires it.
pub(crate) const MATCH: PlayPreset = PlayPreset {
    package: "acacia-http",
    name: "match",
    counts: PresetCounts {
        servers: PresetCount { default: 0, limit: 1 },
        clients: PresetCount { default: 2, limit: 3 },
        bots: PresetCount { default: 0, limit: 4 },
    },
    plan: match_plan,
};

/// A preset with the name of the editor's own plan.
pub(crate) const NAMESAKE: PlayPreset = PlayPreset {
    package: MATCH.package,
    name: CLIENT_PLAN,
    counts: MATCH.counts,
    plan: match_plan,
};

fn match_plan(
    project_root: &Path,
    counts: PresetCounts<u16>,
) -> Result<PlayPlan, Box<dyn std::error::Error + Send + Sync>> {
    if counts.clients == 0 {
        return Err("a match needs a client".into());
    }
    let folder = project_root.file_name().unwrap_or_default().to_string_lossy();
    let game = |name: &str, count, role, launch: &[(&str, &str)]| InstanceSpec {
        name: name.to_owned(),
        count,
        role,
        target: InstanceTarget::Native,
        world: None,
        view: None,
        essential: false,
        launch: launch
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect(),
    };
    let mut instances = vec![
        game("server", counts.servers, RuntimeRole::Server, &[]),
        game(
            "client",
            counts.clients,
            RuntimeRole::Client,
            &[("player.project", &folder)],
        ),
        game(
            "bot",
            counts.bots,
            RuntimeRole::Client,
            &[("net.connect", "{server:net.address}")],
        ),
    ];
    instances.retain(|game| game.count > 0);
    Ok(PlayPlan { instances })
}

const PLANS: &str = "Acacia.Editor.Session.Play.Plans";
const CHOOSE: &str = "Acacia.Editor.Session.Play.ChoosePlan";
const ENTER: &str = "Acacia.Editor.Session.Application.EnterPlayMode";
const FOCUS: &str = "Acacia.Editor.Session.Play.Focus";
const SNAPSHOT: &str = "Acacia.Editor.Session.Snapshot";

/// A plan of a client, a server without a window and a bot that waits for an
/// address nothing publishes.
const DUEL: &str = "
[[plans.duel.instance]]
name = \"red\"
[[plans.duel.instance]]
name = \"referee\"
role = \"server\"
[[plans.duel.instance]]
name = \"bot\"
launch = { \"net.connect\" = \"{referee:net.address}\" }
";

/// A project whose plan "solo" starts one game, "one", whose plan "duel" is
/// [`DUEL`], and which enables the package of the presets.
fn project() -> (tempfile::TempDir, EditorFixture) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("planned");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.install_play_backend(LogPlayBackend::new(Vec::new())).unwrap();
    let manifest = acacia_project::manifest::find_project_manifest(std::path::Path::new(&project_dir)).unwrap();
    let text = std::fs::read(&manifest).unwrap();
    let mut text = engine_packages_manifest_bytes(&project_dir, &text, &[MATCH.package.to_owned()]).unwrap();
    text.extend(b"\n[[plans.solo.instance]]\nname = \"one\"\n");
    text.extend(DUEL.as_bytes());
    std::fs::write(&manifest, text).unwrap();
    (temp, EditorFixture::with_session(session))
}

fn json(value: EditorHostValue) -> serde_json::Value {
    serde_json::to_value(value).unwrap()
}

fn plans(host: &mut EditorFixture) -> serde_json::Value {
    let response = host.dispatch(EditorHostRequest::new(PLANS));
    assert!(response.is_success(), "{response:?}");
    json(response.value.unwrap())
}

fn choose(host: &mut EditorFixture, plan: &str, counts: &[(&str, EditorHostValue)]) -> EditorHostResponse {
    let request = EditorHostRequest::new(CHOOSE).with_argument("plan", plan.into());
    let request = counts.iter().fold(request, |request, (kind, count)| {
        request.with_argument(*kind, count.clone())
    });
    host.dispatch(request)
}

#[test]
fn the_plans_route_lists_every_plan_with_its_source_and_numbers() {
    let (_temp, mut host) = project();

    assert_eq!(
        plans(&mut host),
        serde_json::json!([
            { "name": "Client", "source": "editor", "package": null, "chosen": true, "counts": null },
            { "name": "duel", "source": "project", "package": null, "chosen": false, "counts": null },
            { "name": "solo", "source": "project", "package": null, "chosen": false, "counts": null },
            {
                "name": "match",
                "source": "package",
                "package": "acacia-http",
                "chosen": false,
                "counts": {
                    "servers": { "value": 0, "default": 0, "limit": 1 },
                    "clients": { "value": 2, "default": 2, "limit": 3 },
                    "bots": { "value": 0, "default": 0, "limit": 4 },
                },
            },
        ])
    );
}

#[test]
fn the_choose_route_sets_the_plan_and_its_numbers() {
    let (_temp, mut host) = project();

    let numbers = [
        ("servers", 1_u64.into()),
        ("clients", 3_u64.into()),
        ("bots", 4_u64.into()),
    ];
    let chosen = choose(&mut host, "match", &numbers);

    assert!(chosen.is_success(), "{chosen:?}");
    let listed = plans(&mut host);
    assert_eq!(listed[0]["chosen"], false);
    assert_eq!(listed[3]["chosen"], true);
    let value = |kind: &str| listed[3]["counts"][kind]["value"].clone();
    assert_eq!([value("servers"), value("clients"), value("bots")], [1, 3, 4]);
}

#[test]
fn the_choose_route_refuses_what_it_cannot_read() {
    let (_temp, mut host) = project();

    let unnamed = host.dispatch(EditorHostRequest::new(CHOOSE));
    assert_eq!(unnamed.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
    for kind in ["servers", "clients", "bots"] {
        for count in [EditorHostValue::from("many"), 65_536_u64.into()] {
            let refusal = choose(&mut host, "match", &[(kind, count)]);
            assert_eq!(refusal.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
        }
    }
    let unknown = choose(&mut host, "duo", &[]);
    assert_eq!(unknown.error.unwrap().kind, EditorHostErrorKind::State);
    assert_eq!(plans(&mut host)[0]["chosen"], true);
}

#[test]
fn a_manifest_that_cannot_be_read_fails_the_plans_route() {
    let (temp, mut host) = project();
    std::fs::write(temp.path().join("planned/planned.acaprj"), "[").unwrap();

    let refusal = host.dispatch(EditorHostRequest::new(PLANS));

    assert_eq!(refusal.error.unwrap().kind, EditorHostErrorKind::State);
}

#[test]
fn the_enter_route_starts_the_plan_it_names_and_keeps_the_choice() {
    let (_temp, mut host) = project();

    let refusal = host.dispatch(EditorHostRequest::new(ENTER).with_argument("plan", "duo".into()));
    assert_eq!(refusal.error.unwrap().kind, EditorHostErrorKind::State);
    let entered = host.dispatch(EditorHostRequest::new(ENTER).with_argument("plan", "solo".into()));

    assert!(entered.is_success(), "{entered:?}");
    assert_eq!(host.session.play_instances()[0].name, "one");
    assert_eq!(plans(&mut host)[0]["chosen"], true);
}

/// What the whole snapshot says of Play.
fn snapshot(host: &mut EditorFixture) -> serde_json::Value {
    let response = host.dispatch(EditorHostRequest::new(SNAPSHOT));
    assert!(response.is_success(), "{response:?}");
    json(response.value.unwrap())
}

fn enter_the_duel(host: &mut EditorFixture) {
    let entered = host.dispatch(EditorHostRequest::new(ENTER).with_argument("plan", "duel".into()));
    assert!(entered.is_success(), "{entered:?}");
}

fn focus(host: &mut EditorFixture, name: &str) -> EditorHostResponse {
    host.dispatch(EditorHostRequest::new(FOCUS).with_argument("name", name.into()))
}

#[test]
fn the_snapshot_lists_the_games_of_play_and_the_one_the_panels_show() {
    let (_temp, mut host) = project();
    let outside = snapshot(&mut host);
    assert_eq!(
        (&outside["playInstances"], &outside["playFocus"]),
        (&serde_json::json!([]), &serde_json::Value::Null)
    );

    enter_the_duel(&mut host);

    let playing = snapshot(&mut host);
    assert_eq!(playing["playFocus"], 0);
    assert_eq!(
        playing["playInstances"],
        serde_json::json!([
            { "name": "red", "role": "client", "state": "Playing", "frame": 0, "view": "window", "waitsFor": [] },
            {
                "name": "referee",
                "role": "server",
                "state": "Playing",
                "frame": 0,
                "view": "headless",
                "waitsFor": [],
            },
            {
                "name": "bot",
                "role": "client",
                "state": "Starting",
                "frame": 0,
                "view": "window",
                "waitsFor": [{ "instance": "referee", "key": "net.address" }],
            },
        ])
    );
}

#[test]
fn the_focus_route_shows_the_game_it_names() {
    let (_temp, mut host) = project();
    enter_the_duel(&mut host);

    let focused = focus(&mut host, "referee");

    assert!(focused.is_success(), "{focused:?}");
    assert_eq!(snapshot(&mut host)["playFocus"], 1);
}

#[test]
fn the_focus_route_refuses_what_it_cannot_show() {
    let (_temp, mut host) = project();
    let kind = |response: EditorHostResponse| response.error.unwrap().kind;
    assert_eq!(kind(focus(&mut host, "red")), EditorHostErrorKind::State);
    enter_the_duel(&mut host);

    let unnamed = host.dispatch(EditorHostRequest::new(FOCUS));

    assert_eq!(kind(unnamed), EditorHostErrorKind::InvalidArguments);
    for name in ["blue", "bot"] {
        assert_eq!(kind(focus(&mut host, name)), EditorHostErrorKind::State);
    }
    assert_eq!(snapshot(&mut host)["playFocus"], 0);
}
