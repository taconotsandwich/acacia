//! What a game does not load because of its role: what the editor tells it as
//! it starts, and the edits that stay in the document.

use acacia_api_desc::RoleScope;
use acacia_binary::Value;
use acacia_node::{NodeComponentDescriptor, UnloadedComponent};
use uuid::Uuid;

use crate::presentation::role_view::AUTHORING;
use crate::state::{Node, NodeDimension};

use super::*;

const TEXT: &str = "TextRenderer";
const CANVAS: &str = "UICanvas";
/// A component of the core package, which every project enables.
const TAGS: &str = "Tags";

fn component(name: &str) -> &'static NodeComponentDescriptor {
    AUTHORING.registry().get_by_name(name).unwrap()
}

/// How the game at `index` was told of the component `name`: `None` when it
/// loads the component.
fn told(play: &Play, index: usize, name: &str) -> Option<UnloadedComponent> {
    // An identity of a component names it alone, whether it is refused or not.
    let identity = |unloaded: &UnloadedComponent| serde_json::to_value(unloaded).unwrap()["id"].clone();
    let asked = identity(&UnloadedComponent::left_out(component(name)));
    play.read(index, |game| {
        game.unloaded_components
            .iter()
            .find(|unloaded| identity(unloaded) == asked)
            .cloned()
    })
}

fn left_out(name: &str) -> Option<UnloadedComponent> {
    Some(UnloadedComponent::left_out(component(name)))
}

fn refused(name: &str, package: &str) -> Option<UnloadedComponent> {
    let reason = format!(
        "requires the disabled engine package '{package}'; add it to [engine.packages] enabled in the project manifest"
    );
    Some(UnloadedComponent::refused(component(name), reason))
}

fn server() -> Game {
    Game {
        role: RuntimeRole::Server,
        ..Game::default()
    }
}

/// A project that enables `packages`.
fn project(packages: &str) -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("test-project.acaprj"),
        format!("[engine.packages]\nenabled = [{packages}]\n"),
    )
    .unwrap();
    project
}

#[test]
fn each_game_is_told_which_components_its_role_does_not_load() {
    let project = project("\"acacia-rendering\"");
    let mut play = Play::of_project(project.path(), [Game::default(), server()]);
    play.enter().unwrap();

    assert_eq!(told(&play, 0, TEXT), None);
    assert_eq!(told(&play, 1, TEXT), left_out(TEXT));
    for game in [0, 1] {
        assert_eq!(told(&play, game, TAGS), None);
        assert_eq!(told(&play, game, CANVAS), refused(CANVAS, "acacia-ui"));
    }
}

#[test]
fn a_component_whose_package_is_not_enabled_is_refused_by_every_game() {
    let project = project("");
    let mut play = Play::of_project(project.path(), [Game::default(), server()]);
    play.enter().unwrap();

    for game in [0, 1] {
        assert_eq!(told(&play, game, TAGS), None);
        assert_eq!(told(&play, game, TEXT), refused(TEXT, "acacia-rendering"));
    }
}

#[test]
fn a_project_without_a_manifest_counts_every_package_as_enabled() {
    let play = Play::running([Game::default(), server()]);
    let unloaded = |game| play.read(game, |game| game.unloaded_components.clone());
    // A component made for the other role stays out whatever the packages are.
    let made_for_the_other_role = |role: RoleScope| {
        AUTHORING
            .registry()
            .descriptors()
            .filter(|component| !component.component_descriptor.role.includes(role))
            .map(UnloadedComponent::left_out)
            .collect::<Vec<_>>()
    };
    assert_eq!(unloaded(0), made_for_the_other_role(RoleScope::Client));
    assert_eq!(unloaded(1), made_for_the_other_role(RoleScope::Server));
}

#[test]
fn a_game_that_starts_later_is_told_what_play_began_with() {
    let project = project("\"acacia-rendering\"");
    let waiting = Game {
        role: RuntimeRole::Server,
        ..Game::given("net.seed", "{client:net.seed}")
    };
    let mut play = Play::of_project(project.path(), [Game::default(), waiting]);
    play.enter().unwrap();
    std::fs::write(
        project.path().join("test-project.acaprj"),
        "[engine.packages]\nenabled = []\n",
    )
    .unwrap();

    play.publish(0, "net.seed", "7");
    play.step().unwrap();

    assert_eq!(play.states(), [Playing, Playing]);
    assert_eq!(told(&play, 1, TEXT), left_out(TEXT));
}

#[test]
fn a_manifest_that_cannot_be_read_starts_no_game() {
    for unreadable in ["[engine", "[engine.packages]\nenabled = [\"acacia-missing\"]\n"] {
        let project = project("");
        std::fs::write(project.path().join("test-project.acaprj"), unreadable).unwrap();
        let mut play = Play::of_project(project.path(), [Game::default()]);

        let refusal = play.enter().unwrap_err().to_string();

        assert!(
            refusal.contains("failed to load project manifest for play: "),
            "{refusal}"
        );
        assert_eq!(play.calls_to("enter"), [""; 0]);
    }
}

/// Lamp, which both roles hold, has a text and a canvas that Board, which only
/// the server holds, places. Marker is below Board.
struct Edited {
    play: Play,
    _project: tempfile::TempDir,
}

const LAMP: Uuid = Uuid::from_u128(1);
const BOARD: Uuid = Uuid::from_u128(2);
const MARKER: Uuid = Uuid::from_u128(3);

fn node(id: Uuid, name: &str, components: &[(&str, &[(&str, &str)])]) -> Node {
    let mut node = Node::new_with_dimension(id.to_string(), name, NodeDimension::D3);
    for (component, fields) in components {
        let fields = fields
            .iter()
            .map(|(field, value)| ((*field).to_owned(), Value::String((*value).to_owned())));
        node.components
            .insert((*component).to_owned(), Value::Table(fields.collect()));
    }
    node
}

impl Edited {
    /// A client and a server run, the game at `focused` with the focus.
    fn in_game(focused: usize) -> Self {
        let project = project("\"acacia-rendering\", \"acacia-ui\"");
        let mut play = Play::of_project(project.path(), [Game::default(), server()]);
        play.session.edit_context().state().set_nodes(vec![
            node(
                LAMP,
                "Lamp",
                &[(TEXT, &[]), (CANVAS, &[("WorldPlacement", &BOARD.to_string())])],
            ),
            node(BOARD, "Board", &[("NodeRole", &[("role", "server")])]),
            node(MARKER, "Marker", &[]).with_parent_id(Some(BOARD.to_string())),
        ]);
        play.enter().unwrap();
        play.session.focus_play_instance(focused).unwrap();
        play.calls();
        Self {
            play,
            _project: project,
        }
    }

    /// Whether the focused game took `edit` of the node `id`.
    fn takes(&mut self, id: Uuid, edit: LiveNodeEdit) -> bool {
        self.play.session.apply_live_node_edit(&id.to_string(), &edit).unwrap()
    }

    /// Rename the node `id`, and return the edits that reached a game and what
    /// the Console says of Play.
    fn rename(&mut self, id: Uuid, name: &str) -> (Vec<String>, Vec<String>) {
        let result = self.play.session.rename_node(&id.to_string(), name);
        assert!(result.is_success(), "{result:?}");
        let mut document = self.play.session.edit_context();
        let nodes = document.state().expanded_nodes();
        assert!(nodes.iter().any(|node| node.id == id.to_string() && node.name == name));
        let said = self.play.session.snapshot().console_entries;
        (
            self.play.calls_to("apply_node"),
            said.iter()
                .filter(|entry| entry.source == "play")
                .map(|entry| entry.message.clone())
                .collect(),
        )
    }
}

#[test]
fn an_edit_of_a_node_the_focused_game_lacks_stays_in_the_document() {
    let mut client = Edited::in_game(0);
    let (sent, said) = client.rename(LAMP, "Light");
    assert_eq!(sent, ["0 apply_node Light"]);
    for (id, name) in [(BOARD, "Table"), (MARKER, "Pin")] {
        assert_eq!(client.rename(id, name), (Vec::new(), said.clone()));
        assert!(!client.takes(id, LiveNodeEdit::Transform));
    }

    let mut server = Edited::in_game(1);
    assert_eq!(server.rename(BOARD, "Table").0, ["1 apply_node Table"]);
    assert_eq!(server.rename(MARKER, "Pin").0, ["1 apply_node Pin"]);
}

#[test]
fn an_edit_of_a_component_the_focused_game_lacks_stays_in_the_document() {
    let edits = |name: &str| {
        [
            LiveNodeEdit::ComponentFields(name.to_owned()),
            LiveNodeEdit::ComponentEnabled(name.to_owned()),
            LiveNodeEdit::ComponentRemoved(name.to_owned()),
        ]
    };
    for (focused, takes_text) in [(0, true), (1, false)] {
        let mut edited = Edited::in_game(focused);
        for edit in edits(TEXT) {
            assert_eq!(edited.takes(LAMP, edit), takes_text);
        }
        for edit in edits(TAGS) {
            assert!(edited.takes(LAMP, edit));
        }
        for edit in [LiveNodeEdit::Name, LiveNodeEdit::Active, LiveNodeEdit::Scripts] {
            assert!(edited.takes(LAMP, edit));
        }
        let taken = if takes_text { 9 } else { 6 };
        assert_eq!(edited.play.calls_to("apply_node").len(), taken);
    }
}

/// The game that lacks the node would fail to resolve the reference.
#[test]
fn an_edited_node_names_no_node_the_focused_game_lacks() {
    for (focused, placed_at) in [(0, String::new()), (1, BOARD.to_string())] {
        let mut edited = Edited::in_game(focused);
        assert!(edited.takes(LAMP, LiveNodeEdit::Name));

        let sent = edited.play.read(focused, |game| game.applied.clone());
        assert_eq!(sent.len(), 1);
        let canvas = sent[0].components[CANVAS].as_table().unwrap();
        assert_eq!(canvas["WorldPlacement"], Value::String(placed_at));
    }
}

/// A game holds the world it started from, whatever role a node is given
/// since.
#[test]
fn a_role_edited_during_play_changes_nothing_the_games_hold() {
    let mut edited = Edited::in_game(0);
    let mut nodes = edited
        .play
        .session
        .edit_context()
        .state()
        .expanded_nodes()
        .iter()
        .map(|node| (**node).clone())
        .collect::<Vec<_>>();
    let role = nodes[1].components.remove("NodeRole").unwrap();
    nodes[0].components.insert("NodeRole".to_owned(), role);
    edited.play.session.edit_context().state().set_nodes(nodes);

    assert!(edited.takes(LAMP, LiveNodeEdit::Name));
    assert!(!edited.takes(BOARD, LiveNodeEdit::Name));

    edited.play.session.exit_play_mode().unwrap();
    edited.play.enter().unwrap();
    edited.play.session.focus_play_instance(0).unwrap();
    assert!(!edited.takes(LAMP, LiveNodeEdit::Name));
    assert!(edited.takes(BOARD, LiveNodeEdit::Name));
}
