use super::super::{action, ActionSpec, CaseKind};

pub(super) const ACTIONS: &[ActionSpec] = &[
    action(
        "project",
        "create project",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "project",
        "reject invalid project path/name",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "project",
        "open existing project",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "project",
        "open missing or invalid project",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "project",
        "register recent project",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "project",
        "remove recent project",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "project",
        "save all",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "project",
        "dirty state transitions",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action("world", "new world", &[CaseKind::Success, CaseKind::State]),
    action(
        "world",
        "open world",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "world",
        "save world",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "world",
        "save world as",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "world",
        "close world",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "world",
        "reject path traversal",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "world",
        "reload after save",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "hierarchy",
        "create 3D node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "create 2D node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "create general node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "reject mixed-dimension parenting",
        &[CaseKind::Failure, CaseKind::State],
    ),
    action(
        "hierarchy",
        "rename node",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "duplicate node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "delete node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "reparent node",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "reorder node",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "enable or disable node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "multi-select and clear selection",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "hierarchy",
        "find node by name",
        &[CaseKind::Success, CaseKind::Failure],
    ),
    action(
        "transform",
        "get transform",
        &[CaseKind::Success, CaseKind::Failure],
    ),
    action(
        "transform",
        "set 3D transform",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "transform",
        "set 2D transform through route",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "transform",
        "reject transform on general node",
        &[CaseKind::Failure, CaseKind::State],
    ),
    action(
        "transform",
        "reject malformed transform",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "inspector",
        "list attachable components",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "inspector",
        "attach component",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "remove component",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "reject unknown or dimension-mismatched component",
        &[CaseKind::Failure, CaseKind::State],
    ),
    action(
        "inspector",
        "set primitive field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "set enum field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "set bool field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "set vector color or reference field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "clear reference",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "edit array field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "reset and revert component properties",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "scripts",
        "create script",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "scripts",
        "build scripts",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "scripts",
        "attach or detach script",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "scripts",
        "set script field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "scripts",
        "reload scripts with lock and pending states",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "scripts",
        "contain script exceptions",
        &[CaseKind::Failure, CaseKind::Artifact, CaseKind::State],
    ),
    action(
        "assets",
        "refresh assets",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "assets",
        "create or delete folder",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "assets",
        "reject asset path traversal",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "assets",
        "import or reimport asset",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "assets",
        "create primitive mesh material data asset UI document animation clip",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "assets",
        "rename move or delete asset",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "assets",
        "search labels dependencies and preview metadata",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "ui-document",
        "prepare authoring IDs",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "ui-document",
        "insert panel label and button templates",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "reject duplicate missing IDs and malformed HTML",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "ui-document",
        "set element field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "set linked stylesheet selector or declaration field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "set element CSS property across inline embedded and linked sources",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "reject non-local non-CSS or missing stylesheet href",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "ui-document",
        "reject missing element unsupported field and invalid CSS property",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "ui-document",
        "undo and redo markup stylesheet and style-property edits",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "console-jobs",
        "get clear pause collapse and clear-on-play console",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "console-jobs",
        "execute known and unknown console commands",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "console-jobs",
        "enqueue and run jobs",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "enter pause step and exit play",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "read play state snapshot",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "send command keyboard and pointer input",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "reject keyboard input without a runtime backend",
        &[CaseKind::Failure, CaseKind::State],
    ),
];
