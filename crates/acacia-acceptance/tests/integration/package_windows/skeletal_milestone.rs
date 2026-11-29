//! The second acceptance milestone: import a character, author locomotion blending, start a
//! montage from behavior, interrupt it with a defined blend, and inspect both the behavior
//! execution and the resulting pose.
//!
//! The authoring drives session commands, below the UI, as `sprite_milestone` does; the panels'
//! own controls have UI tests in the editor's `graph`, `montage` and `behavior` suites. The game
//! is real: the brain builds through the script generator, and everything after that runs in the
//! compiled play child, held to real keys. Both inspectors read it through the routes their
//! windows dispatch, so what is checked of them is what the windows show, and not how they draw it.
//!
//! The child runs on the wall clock, so what a blend should weigh is worked out from how long the
//! montage replacing it has played, read from the same rows.
//!
//! The rows hold what the pose is made of. They do not hold bone values, which a running game does
//! not report, so those are checked only in the pose preview of the authored graph.

use acacia_graph_editor::session::GraphEditing;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use acacia_animation3d_editor::session::PosePreviewing;
use acacia_core::AssetId;
use acacia_editor::play::ipc_backend::IpcPlayBackend;
use acacia_editor_manifest::build_project_component_manifest;
use acacia_graph::GraphElementId;
use acacia_graph_editor::{
    AnimationInspection, AnimationRow, BehaviorInspection, EntrySelection, RowSelection,
};
use serde_json::Value;

use super::animation_inspection::{play_child, routed, row as animation_row, short};
use super::behavior_inspection::{console, row as behavior_row};
use super::graph_schemas::{GRAPH_EDITOR, project_session};
use acacia_editor_host::editor_services::EditorServices;
use acacia_editor_host::editor_services::fixture::install_linked_editors;

use authoring::{
    BRAIN, author_behavior, author_locomotion, author_montage, author_world, import_character,
    joint_height,
};

mod authoring;

const PACKAGES: [&str; 5] = [
    "acacia-graph",
    "acacia-behavior",
    "acacia-animation3d",
    "acacia-import-gltf",
    "acacia-script-cs",
];
const BRAIN_PATH: &str = "assets/scripts/csharp/HeroBrain.cs";
const SLOT: &str = "FullBody";
const WALK_KEY: &str = "KeyW";
const ATTACK_KEY: &str = "KeyJ";
const HIT_KEY: &str = "KeyK";
/// A child can take this long to load what its world names.
const CHILD_TIMEOUT: Duration = Duration::from_secs(120);

const STRIKE_BLEND_IN: f32 = 0.1;
/// How the interrupted montage leaves, authored on it.
const STRIKE_BLEND_OUT: f32 = 6.0;
/// How the interrupting montage arrives, authored on it.
const FLINCH_BLEND_IN: f32 = 3.0;
const FLINCH_BLEND_OUT: f32 = 0.5;
/// What two decimals in two rows can differ by.
const SHOWN_WITHIN: f32 = 0.02;

/// Both inspectors over one session, as their windows hold them.
struct Inspectors<'a> {
    services: &'a Rc<EditorServices>,
    behavior: BehaviorInspection,
    animation: AnimationInspection,
}

impl Inspectors<'_> {
    fn refresh(&mut self) {
        let services = self.services;
        let routes = |route: &str, arguments: Value| {
            routed(route, arguments, &mut services.session().borrow_mut())
        };
        self.behavior.refresh(&routes).unwrap();
        self.animation.refresh(&routes).unwrap();
    }

    fn said(&self) -> String {
        let texts = |rows: Vec<&str>| rows.join("\n  ");
        format!(
            "behavior {} {}:\n  {}\n  {}\nanimation {} {}:\n  {}\n  {}\n  {}\n  {}\nconsole: {:#?}",
            self.behavior.status(),
            self.behavior.notice(),
            texts(
                self.behavior
                    .rows()
                    .iter()
                    .map(|r| r.text.as_str())
                    .collect()
            ),
            texts(
                self.behavior
                    .history()
                    .iter()
                    .map(|r| r.text.as_str())
                    .collect()
            ),
            self.animation.status(),
            self.animation.notice(),
            texts(
                self.animation
                    .playback()
                    .iter()
                    .map(|r| r.text.as_str())
                    .collect()
            ),
            texts(
                self.animation
                    .blending()
                    .iter()
                    .map(|r| r.text.as_str())
                    .collect()
            ),
            texts(
                self.animation
                    .pose_graph()
                    .iter()
                    .map(|r| r.text.as_str())
                    .collect()
            ),
            texts(
                self.animation
                    .history()
                    .iter()
                    .map(|r| r.text.as_str())
                    .collect()
            ),
            console(&self.services.session().borrow()),
        )
    }

    /// Run frames until the inspectors say what `reached` asks.
    fn until(&mut self, what: &str, reached: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + CHILD_TIMEOUT;
        loop {
            self.refresh();
            if reached(self) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "never saw {what}:\n{}",
                self.said()
            );
            self.services
                .session()
                .borrow_mut()
                .step_play_mode(1)
                .unwrap();
        }
    }

    fn blending_holds(&self, holding: &str) -> bool {
        let mut rows = self.animation.blending().iter();
        rows.any(|row| row.text.contains(holding))
    }

    fn behavior_holds(&self, holding: &str) -> bool {
        let mut rows = self.behavior.rows().iter();
        rows.any(|row| row.text.contains(holding))
    }

    fn clip_weight(&self, clip: AssetId) -> f32 {
        let holding = format!("clip {}: weight ", short(clip));
        let row = animation_row(self.animation.blending(), &holding);
        number_after(&row.text, "weight ")
    }

    fn select_animation(&mut self, holding: &str) {
        let services = self.services;
        let routes = |route: &str, arguments: Value| {
            routed(route, arguments, &mut services.session().borrow_mut())
        };
        let row = animation_row(self.animation.blending(), holding).clone();
        assert_eq!(
            self.animation.select(&row, &routes),
            Ok(EntrySelection::Shown)
        );
    }
}

/// The number written after `label` in a row's text.
fn number_after(text: &str, label: &str) -> f32 {
    let (_, rest) = text
        .split_once(label)
        .unwrap_or_else(|| panic!("no {label:?} in {text:?}"));
    let end = rest
        .find(|character: char| !character.is_ascii_digit() && character != '.')
        .unwrap_or(rest.len());
    rest[..end]
        .trim_end_matches('.')
        .parse()
        .unwrap_or_else(|_| panic!("no number after {label:?} in {text:?}"))
}

fn near(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() <= SHOWN_WITHIN,
        "{what}: {actual} is not {expected}"
    );
}

fn hold(services: &Rc<EditorServices>, keys: &[&str]) {
    let keys: Vec<String> = keys.iter().map(|key| (*key).to_string()).collect();
    let sent = services.session().borrow_mut().send_play_input(&keys);
    let sent = sent.unwrap();
    assert!(sent.is_success(), "{}", sent.message);
}

/// What a blend between the two montages weighs at one frame.
struct Fade {
    outgoing: f32,
    incoming: f32,
    seconds: f32,
}

impl Fade {
    fn read(inspectors: &Inspectors, handle: u32, flinch: AssetId, flinch_clip: AssetId) -> Self {
        let blending = inspectors.animation.blending();
        let outgoing = format!("outgoing handle {handle}");
        let incoming = format!("montage {} on {SLOT}", short(flinch));
        let clip = format!("clip {}: weight ", short(flinch_clip));
        Self {
            outgoing: number_after(&animation_row(blending, &outgoing).text, "weight "),
            incoming: number_after(&animation_row(blending, &incoming).text, "weight "),
            seconds: number_after(&animation_row(blending, &clip).text, " at "),
        }
    }

    /// Both weights, as what was authored on the two montages says they should be by now.
    fn is_as_authored(&self) {
        near(
            self.outgoing,
            (1.0 - self.seconds / STRIKE_BLEND_OUT).max(0.0),
            "the interrupted montage's authored blend out",
        );
        near(
            self.incoming,
            (self.seconds / FLINCH_BLEND_IN).min(1.0),
            "the interrupting montage's authored blend in",
        );
    }
}

#[test]
#[ignore = "builds C# scripts and runs them in the compiled play child"]
fn an_imported_character_blends_runs_its_behavior_and_shows_an_interrupted_montage() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("hero-project");
    let session = project_session(&project, &PACKAGES);
    acacia_gpu_test_support::play_project_on_linked_gpu(&project);
    let services = acacia_editor_host::editor_services::fixture::services_for_session(session);

    // The brain, through the real generator. The palette holds the leaves of the build it reads.
    std::fs::create_dir_all(project.join("assets/scripts/csharp")).unwrap();
    std::fs::write(project.join(BRAIN_PATH), BRAIN).unwrap();
    {
        let mut session = services.session().borrow_mut();
        let built = session.build_scripts();
        assert!(built.is_success(), "{}", built.message);
    }
    install_linked_editors(&services, &project, &[GRAPH_EDITOR]);

    let (character, locomotion, behavior, strike, flinch) = {
        let mut session = services.session().borrow_mut();
        // What the editor's startup gives a session it opens, and `services` does not.
        session.set_component_manifest_resolver(build_project_component_manifest);
        session.set_component_manifest(build_project_component_manifest(&project).unwrap());
        let character = import_character(&mut session, &project);

        // Locomotion blending: the authored graph's bones follow its parameter.
        let locomotion = author_locomotion(&mut session, &character);
        let opened = session.open_pose_preview(locomotion.graph);
        assert!(opened.is_success(), "{}", opened.message);
        near(joint_height(&mut session, "0"), 1.0, "standing");
        near(joint_height(&mut session, "1"), 3.0, "walking");
        near(joint_height(&mut session, "0.5"), 2.0, "half way between");
        let closed = session.close_pose_preview();
        assert!(closed.is_success(), "{}", closed.message);

        let strike = author_montage(
            &mut session,
            "Strike",
            character.strike,
            STRIKE_BLEND_IN,
            STRIKE_BLEND_OUT,
        );
        let flinch = author_montage(
            &mut session,
            "Flinch",
            character.flinch,
            FLINCH_BLEND_IN,
            FLINCH_BLEND_OUT,
        );

        let behavior = author_behavior(&mut session);
        author_world(
            &mut session,
            &character,
            locomotion.graph,
            &behavior,
            [strike, flinch],
        );

        session
            .install_play_backend(
                IpcPlayBackend::spawn_with_timeout(&play_child(), CHILD_TIMEOUT).unwrap(),
            )
            .unwrap();
        let entered = session.enter_play_mode().unwrap();
        assert!(entered.is_success(), "{}", entered.message);
        // A playing child runs frames on its own loop; only a paused one steps when told.
        session.pause_play_mode().unwrap();
        (character, locomotion, behavior, strike, flinch)
    };
    let routes = |route: &str, arguments: Value| {
        routed(route, arguments, &mut services.session().borrow_mut())
    };
    let selection = || {
        let snapshot = services
            .session()
            .borrow()
            .graphs()
            .graph_snapshot()
            .unwrap();
        snapshot.view.selection
    };
    let selected_asset = || services.session().borrow().snapshot().selected_asset_id;
    let mut inspectors = Inspectors {
        services: &services,
        behavior: BehaviorInspection::default(),
        animation: AnimationInspection::default(),
    };

    // Standing still: the brain runs its walking leaf, and the pose is all idle.
    let idle_clip = short(character.idle);
    let walk_clip = short(character.walk);
    let strike_clip = short(character.strike);
    let full_idle = format!("clip {idle_clip}: weight 1.00");
    inspectors.until(
        "the idle clip at full weight and the walking leaf",
        |seen| seen.blending_holds(&full_idle) && seen.behavior_holds("Walk running"),
    );
    let walking = behavior_row(inspectors.behavior.rows(), "Walk running").clone();
    assert_eq!(
        walking.source_node(),
        Some(behavior.walk.to_string().as_str())
    );
    animation_row(inspectors.animation.pose_graph(), "speed = 0.00");
    assert!(inspectors.animation.status().starts_with("Playing"));

    // The authored blend answers to the leaf: a held key sets the graph's parameter.
    hold(&services, &[WALK_KEY]);
    let half_idle = format!("clip {idle_clip}: weight 0.50");
    let half_walk = format!("clip {walk_clip}: weight 0.50");
    inspectors.until("the locomotion blend at half speed", |seen| {
        seen.blending_holds(&half_idle) && seen.blending_holds(&half_walk)
    });
    animation_row(inspectors.animation.pose_graph(), "speed = 0.50");

    // The pose rows lead to what was authored: the blend's node, and the clips it holds.
    let nodes: Vec<AnimationRow> = inspectors.animation.pose_graph().to_vec();
    let leads_to_the_blend = nodes
        .iter()
        .filter(|row| row.text.contains(" node "))
        .any(|row| {
            inspectors.animation.select(row, &routes) == Ok(EntrySelection::Shown)
                && selection() == BTreeSet::from([GraphElementId::Node(locomotion.blend)])
        });
    assert!(leads_to_the_blend, "{}", inspectors.said());
    inspectors.select_animation(&half_walk);
    assert_eq!(selected_asset(), character.walk.to_string());

    // A key makes the gameplay machine attack, and the state's leaf starts the montage through
    // `Animator3D.Of`. It takes over the slot under its authored blend in.
    hold(&services, &[WALK_KEY, ATTACK_KEY]);
    let strike_montage = short(strike);
    let holding = format!("montage {strike_montage} on {SLOT}, handle");
    inspectors.until("the strike montage at full weight", |seen| {
        let mut rows = seen.animation.blending().iter();
        rows.any(|row| row.text.contains(&holding) && row.text.ends_with("weight 1.00"))
    });
    let held = animation_row(inspectors.animation.blending(), &holding).clone();
    let strike_handle = number_after(&held.text, "handle ") as u32;
    let attacking = behavior_row(inspectors.behavior.rows(), "Gameplay: Attacking").clone();
    assert_eq!(
        attacking.source_node(),
        Some(behavior.attacking.to_string().as_str())
    );
    let striking = behavior_row(inspectors.behavior.rows(), "Strike running").clone();
    assert_eq!(
        striking.source_node(),
        Some(behavior.strike.to_string().as_str())
    );
    behavior_row(
        inspectors.behavior.history(),
        "transition Gameplay: Idle -> Attacking",
    );
    animation_row(
        inspectors.animation.history(),
        &format!("started handle {strike_handle}, owner 0, {strike_montage}"),
    );
    let playing = animation_row(
        inspectors.animation.playback(),
        &format!("handle {strike_handle},"),
    );
    assert!(playing.text.contains("Active"), "{}", playing.text);
    // A full-body slot at full weight covers what is beneath it.
    near(
        inspectors.clip_weight(character.strike),
        1.0,
        "the strike clip",
    );
    assert!(
        !inspectors.blending_holds(&format!("clip {idle_clip}:")),
        "{}",
        inspectors.said()
    );
    // The montage's row leads to the montage.
    inspectors.select_animation(&holding);
    assert_eq!(selected_asset(), strike.to_string());

    // Another key takes the transition out of attacking. The state's task leaves, the flinch's
    // leaf plays its montage over the same slot, and its policy fades the strike out.
    hold(&services, &[WALK_KEY, HIT_KEY]);
    let outgoing = format!("outgoing handle {strike_handle}");
    let flinch_clip_row = format!("clip {}: weight ", short(character.flinch));
    inspectors.until("the strike fading under the flinch", |seen| {
        seen.blending_holds(&outgoing) && seen.blending_holds(&flinch_clip_row)
    });

    // The behavior side of it.
    let flinching = behavior_row(inspectors.behavior.rows(), "Gameplay: Flinching").clone();
    assert_eq!(
        flinching.source_node(),
        Some(behavior.flinching.to_string().as_str())
    );
    let replacing = behavior_row(inspectors.behavior.rows(), "Flinch running").clone();
    assert_eq!(
        replacing.source_node(),
        Some(behavior.flinch.to_string().as_str())
    );
    behavior_row(
        inspectors.behavior.history(),
        "transition Gameplay: Attacking -> Flinching",
    );
    let left = behavior_row(
        inspectors.behavior.history(),
        "task_exited StrikeTree: Strike",
    )
    .clone();
    assert!(left.text.contains("Preempted"), "{}", left.text);
    assert_eq!(
        left.source_node(),
        Some(behavior.strike.to_string().as_str())
    );
    assert_eq!(
        behavior_row(inspectors.behavior.rows(), "Walk running").execution,
        walking.execution,
        "the other machine goes on undisturbed"
    );
    assert_eq!(
        inspectors.behavior.select(&left, &routes),
        Ok(RowSelection::Shown)
    );
    assert_eq!(
        selection(),
        BTreeSet::from([GraphElementId::Node(behavior.strike)])
    );

    // The animation side of it.
    animation_row(
        inspectors.animation.history(),
        &format!("ended handle {strike_handle}: Interrupted"),
    );
    let fading = animation_row(
        inspectors.animation.playback(),
        &format!("handle {strike_handle},"),
    );
    assert!(fading.text.contains("BlendOut"), "{}", fading.text);
    assert!(
        fading.text.contains("Interrupted, outgoing"),
        "{}",
        fading.text
    );

    // The blend is the one authored: its weights follow its durations, and the clips it leaves
    // showing are what lerping one montage over the other makes.
    let early = Fade::read(&inspectors, strike_handle, flinch, character.flinch);
    early.is_as_authored();
    inspectors.until("the flinch a second in", |seen| {
        let row = animation_row(seen.animation.blending(), &flinch_clip_row);
        number_after(&row.text, " at ") >= 1.0
    });
    let late = Fade::read(&inspectors, strike_handle, flinch, character.flinch);
    late.is_as_authored();
    assert!(late.outgoing < early.outgoing, "{}", inspectors.said());
    assert!(late.incoming > early.incoming, "{}", inspectors.said());
    let beneath = (1.0 - late.outgoing) * (1.0 - late.incoming);
    near(
        inspectors.clip_weight(character.flinch),
        late.incoming,
        "the flinch clip",
    );
    near(
        inspectors.clip_weight(character.strike),
        late.outgoing * (1.0 - late.incoming),
        "the strike clip under the flinch",
    );
    near(
        inspectors.clip_weight(character.idle),
        0.5 * beneath,
        "idle beneath both",
    );
    near(
        inspectors.clip_weight(character.walk),
        0.5 * beneath,
        "walk beneath both",
    );

    // It ends when its duration says, and leaves the pose to the flinch alone.
    inspectors.until("the strike faded out", |seen| {
        !seen.blending_holds(&outgoing)
    });
    let seconds = number_after(
        &animation_row(inspectors.animation.blending(), &flinch_clip_row).text,
        " at ",
    );
    assert!(
        seconds + SHOWN_WITHIN >= STRIKE_BLEND_OUT,
        "the strike left after {seconds}s:\n{}",
        inspectors.said()
    );
    near(
        inspectors.clip_weight(character.flinch),
        1.0,
        "the flinch clip",
    );
    assert!(
        !inspectors.blending_holds(&format!("clip {strike_clip}:")),
        "{}",
        inspectors.said()
    );
    assert!(
        !inspectors.blending_holds(&format!("clip {idle_clip}:")),
        "{}",
        inspectors.said()
    );

    let exited = services.session().borrow_mut().exit_play_mode().unwrap();
    assert!(exited.is_success(), "{}", exited.message);
    services.shutdown_with_host();
}
