use super::DebuggerRow;
use crate::state::EditorPanelSnapshot;

pub fn input_debugger_status(snapshot: &EditorPanelSnapshot) -> String {
    if let Some(error) = &snapshot.play_input_error {
        return error.clone();
    }
    if !snapshot.play_session_state.is_active() {
        return "No active play session".into();
    }
    let input = &snapshot.play_input_state;
    format!(
        "{} users · {} devices · {} actions",
        input.users.len(),
        input.devices.len(),
        input.actions.len()
    )
}

pub fn input_debugger_rows(snapshot: &EditorPanelSnapshot) -> Vec<DebuggerRow> {
    let input = &snapshot.play_input_state;
    let mut rows = Vec::new();
    for scheme in &input.schemes {
        rows.push(row(
            "Scheme".into(),
            scheme.name.clone(),
            if scheme.default { "Default" } else { "" }.into(),
            scheme.requires.join(", "),
        ));
    }
    for device in &input.devices {
        let owners: Vec<_> = input
            .users
            .iter()
            .filter(|user| user.devices.contains(&device.id))
            .map(|user| format!("User {}", user.index))
            .collect();
        rows.push(row(
            device.kind.clone(),
            device.name.clone(),
            device.id.to_string(),
            if owners.is_empty() {
                "Unpaired".into()
            } else {
                owners.join(", ")
            },
        ));
    }
    for user in &input.users {
        let label = format!("User {}", user.index);
        rows.push(row(
            label.clone(),
            "Control scheme".into(),
            user.scheme.clone().unwrap_or_else(|| "None".into()),
            format!("{} paired devices", user.devices.len()),
        ));
        for context in &user.contexts {
            rows.push(row(
                label.clone(),
                context.name.clone(),
                if context.blocked { "Blocked" } else { "Active" }.into(),
                format!(
                    "{} · priority {} · {}",
                    context.map, context.priority, context.blocking
                ),
            ));
        }
        for action in input
            .actions
            .iter()
            .filter(|action| action.user == user.index)
        {
            rows.push(row(
                label.clone(),
                format!("{}/{}", action.map, action.action),
                action.phase.clone(),
                action.value.clone(),
            ));
            for handler in &action.handlers {
                rows.push(row(
                    format!("  {}", handler.event),
                    handler.method.clone(),
                    if handler.enabled {
                        "Enabled"
                    } else {
                        "Disabled"
                    }
                    .into(),
                    format!("{} · order {}", handler.owner, handler.execution_order),
                ));
            }
        }
    }
    rows
}

pub fn input_trace_rows(snapshot: &EditorPanelSnapshot) -> Vec<DebuggerRow> {
    snapshot
        .play_input_state
        .trace
        .iter()
        .map(|entry| {
            row(
                format!("User {}", entry.user),
                if entry.map.is_empty() {
                    entry.action.clone()
                } else {
                    format!("{}/{}", entry.map, entry.action)
                },
                entry.phase.clone(),
                format!(
                    "{:.3}s · {} · {}",
                    entry.timestamp,
                    entry
                        .device
                        .map_or_else(|| "No device".into(), |id| format!("Device {id}")),
                    entry.value
                ),
            )
        })
        .collect()
}

fn row(section: String, label: String, value: String, detail: String) -> DebuggerRow {
    DebuggerRow {
        section,
        label,
        value,
        detail,
        severity: "Info".into(),
    }
}

#[cfg(test)]
#[path = "../../tests/presentation/input_debugger.rs"]
mod tests;
