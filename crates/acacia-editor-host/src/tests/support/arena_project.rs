//! A project whose plans start one game in a world of its own: "arena" a
//! client, "dedicated" a server.

use acacia_editor::play::PlayModeBackend;
use acacia_editor::session::EditorSession;
use acacia_node::NodeFile;

pub(crate) struct ArenaProject {
    /// The project on disk, for as long as its session is used.
    pub(crate) folder: tempfile::TempDir,
    /// The world of the game of each plan.
    pub(crate) arena: NodeFile,
    /// The project open in the editor, with no world open.
    pub(crate) session: EditorSession,
}

impl ArenaProject {
    /// The project, whose Play goes through `backend`.
    pub(crate) fn playing_through(backend: impl PlayModeBackend + Send + 'static) -> Self {
        crate::initialize_editor_registry();
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap().join("arena-game");
        std::fs::create_dir_all(root.join("assets/worlds")).unwrap();
        std::fs::write(
            root.join("acacia.toml"),
            "[project]\nname = \"arena-game\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n\
             [[plans.arena.instance]]\nname = \"red\"\nworld = \"assets/worlds/arena.acacia\"\n\
             [[plans.dedicated.instance]]\nname = \"server\"\nrole = \"server\"\n\
             world = \"assets/worlds/arena.acacia\"\n",
        )
        .unwrap();
        let (mut session, _) = EditorSession::open_project(&root, None).unwrap();
        assert!(
            session
                .new_world(Some("assets/worlds/arena.acacia".to_owned()))
                .is_success()
        );
        let arena = session.to_node_file().unwrap();
        acacia_node::write_node_file(&root.join("assets/worlds/arena.acacia"), &arena).unwrap();
        assert!(session.close_world_document().is_success());
        session.install_play_backend(backend).unwrap();
        Self { folder, arena, session }
    }
}
