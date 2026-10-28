use super::{
    contract::{
        CallbackStateProjection, DirtyProjection, HistoryProjection, NodeDimensionProjection,
        NodeTransformProjection, SelectionProjection, UiHierarchyRowProjection,
        WorldNodeProjection, WorldProjection,
    },
    fixture::{CAMERA_ID, SPRITE_ID, WORLD_CHILD_ID, WORLD_ID, WORLD_ROOT_ID},
};

#[must_use]
pub(super) fn initial_state() -> CallbackStateProjection {
    CallbackStateProjection {
        world: initial_world(),
        selection: empty_selection(),
        history: empty_history(),
        dirty: clean_dirty(),
    }
}

#[must_use]
pub(super) fn selected_sprite_state() -> CallbackStateProjection {
    CallbackStateProjection {
        world: initial_world(),
        selection: node_selection(SPRITE_ID, "Sprite"),
        history: HistoryProjection {
            can_undo: true,
            can_redo: false,
            undo_label: "Select node Sprite".to_owned(),
            redo_label: String::new(),
        },
        dirty: clean_dirty(),
    }
}

#[must_use]
pub(super) fn moved_camera_state() -> CallbackStateProjection {
    let mut state = initial_state();
    let camera = state
        .world
        .nodes
        .iter_mut()
        .find(|node| node.id == CAMERA_ID)
        .expect("expected Camera projection");
    camera.parent_id = None;
    camera.order = 0;
    state
        .world
        .nodes
        .iter_mut()
        .find(|node| node.id == WORLD_ROOT_ID)
        .expect("expected World projection")
        .order = 1;
    state
        .world
        .nodes
        .iter_mut()
        .find(|node| node.id == SPRITE_ID)
        .expect("expected Sprite projection")
        .order = 2;
    state.selection = node_selection(CAMERA_ID, "Camera");
    state.history = HistoryProjection {
        can_undo: true,
        can_redo: false,
        undo_label: "Move Camera".to_owned(),
        redo_label: String::new(),
    };
    state.dirty = DirtyProjection {
        world: true,
        asset_registry: false,
        project_settings: false,
        scripts: false,
        project: true,
    };
    state
}

#[must_use]
pub(super) fn initial_rows(selected_id: Option<&str>) -> Vec<UiHierarchyRowProjection> {
    vec![
        hierarchy_row(WORLD_ROOT_ID, "World", 0, 0, selected_id, true),
        hierarchy_row(CAMERA_ID, "Camera", 1, 1, selected_id, false),
        hierarchy_row(WORLD_CHILD_ID, "World Child", 1, 2, selected_id, false),
        hierarchy_row(SPRITE_ID, "Sprite", 0, 3, selected_id, false),
    ]
}

#[must_use]
pub(super) fn moved_camera_rows() -> Vec<UiHierarchyRowProjection> {
    vec![
        hierarchy_row(CAMERA_ID, "Camera", 0, 0, Some(CAMERA_ID), false),
        hierarchy_row(WORLD_ROOT_ID, "World", 0, 1, Some(CAMERA_ID), true),
        hierarchy_row(WORLD_CHILD_ID, "World Child", 1, 2, Some(CAMERA_ID), false),
        hierarchy_row(SPRITE_ID, "Sprite", 0, 3, Some(CAMERA_ID), false),
    ]
}

fn initial_world() -> WorldProjection {
    WorldProjection {
        id: WORLD_ID.to_owned(),
        name: "main".to_owned(),
        format_version: 1,
        setting_keys: Vec::new(),
        nodes: vec![
            three_d_node(WORLD_ROOT_ID, "World", None, 0, [0.0, 0.0, 0.0]),
            two_d_node(SPRITE_ID, "Sprite", None, 1, [32.0, 16.0]),
            three_d_node(
                CAMERA_ID,
                "Camera",
                Some(WORLD_ROOT_ID),
                0,
                [0.0, 2.0, -6.0],
            ),
            three_d_node(
                WORLD_CHILD_ID,
                "World Child",
                Some(WORLD_ROOT_ID),
                1,
                [1.0, 0.0, 0.0],
            ),
        ],
    }
}

fn three_d_node(
    id: &str,
    name: &str,
    parent_id: Option<&str>,
    order: i32,
    position: [f32; 3],
) -> WorldNodeProjection {
    WorldNodeProjection {
        id: id.to_owned(),
        name: name.to_owned(),
        active: true,
        parent_id: parent_id.map(str::to_owned),
        order,
        dimension: NodeDimensionProjection::ThreeD,
        transform: NodeTransformProjection::ThreeD {
            position_bits: bits3(position),
            rotation_bits: bits4([0.0, 0.0, 0.0, 1.0]),
            scale_bits: bits3([1.0, 1.0, 1.0]),
        },
        component_keys: Vec::new(),
        script_keys: Vec::new(),
        reference_count: 0,
        instance: None,
        has_overrides: false,
    }
}

fn two_d_node(
    id: &str,
    name: &str,
    parent_id: Option<&str>,
    order: i32,
    position: [f32; 2],
) -> WorldNodeProjection {
    WorldNodeProjection {
        id: id.to_owned(),
        name: name.to_owned(),
        active: true,
        parent_id: parent_id.map(str::to_owned),
        order,
        dimension: NodeDimensionProjection::TwoD,
        transform: NodeTransformProjection::TwoD {
            position_bits: bits2(position),
            rotation_bits: 0.0_f32.to_bits(),
            scale_bits: bits2([1.0, 1.0]),
        },
        component_keys: Vec::new(),
        script_keys: Vec::new(),
        reference_count: 0,
        instance: None,
        has_overrides: false,
    }
}

fn hierarchy_row(
    id: &str,
    name: &str,
    depth: i32,
    index: i32,
    selected_id: Option<&str>,
    has_children: bool,
) -> UiHierarchyRowProjection {
    let icon_token = match id {
        WORLD_ROOT_ID | CAMERA_ID | WORLD_CHILD_ID => "editor:cube",
        SPRITE_ID => "editor:squares-2x2",
        _ => unreachable!("unknown reviewed hierarchy fixture node {id}"),
    };
    UiHierarchyRowProjection {
        id: id.to_owned(),
        name: name.to_owned(),
        depth,
        selected: selected_id == Some(id),
        index,
        has_children,
        expanded: true,
        active: true,
        script_count: 0,
        issue_count: 0,
        issue_tooltip: String::new(),
        icon_token: icon_token.to_owned(),
    }
}

fn node_selection(id: &str, name: &str) -> SelectionProjection {
    SelectionProjection {
        node_id: id.to_owned(),
        node_ids: vec![id.to_owned()],
        node_name: name.to_owned(),
        asset_id: String::new(),
        inspector_target_id: id.to_owned(),
        inspector_target_type: "node".to_owned(),
        inspector_selection_count: 1,
    }
}

fn empty_selection() -> SelectionProjection {
    SelectionProjection {
        node_id: String::new(),
        node_ids: Vec::new(),
        node_name: String::new(),
        asset_id: String::new(),
        inspector_target_id: String::new(),
        inspector_target_type: "none".to_owned(),
        inspector_selection_count: 0,
    }
}

fn empty_history() -> HistoryProjection {
    HistoryProjection {
        can_undo: false,
        can_redo: false,
        undo_label: String::new(),
        redo_label: String::new(),
    }
}

const fn clean_dirty() -> DirtyProjection {
    DirtyProjection {
        world: false,
        asset_registry: false,
        project_settings: false,
        scripts: false,
        project: false,
    }
}

const fn bits2(values: [f32; 2]) -> [u32; 2] {
    [values[0].to_bits(), values[1].to_bits()]
}

const fn bits3(values: [f32; 3]) -> [u32; 3] {
    [
        values[0].to_bits(),
        values[1].to_bits(),
        values[2].to_bits(),
    ]
}

const fn bits4(values: [f32; 4]) -> [u32; 4] {
    [
        values[0].to_bits(),
        values[1].to_bits(),
        values[2].to_bits(),
        values[3].to_bits(),
    ]
}
