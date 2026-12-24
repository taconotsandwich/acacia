//! The window over [`NetworkModel`]: its document, what a person does in it and
//! what it writes back.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use acacia_editor_rs::ui::{
    UIBindingWrite, UICollectionField, UICollectionKey, UICollectionRecord, UIDocumentInstanceId, UIEvent,
    UIPropertyId, UIValue,
};
use acacia_editor_rs::{
    Document, EditorContext, EditorEventKind, EditorGui, EditorWindow, WindowHandle, editor_window,
};

use super::games::Failure;
use super::link::{COMMON_LINKS, LinkField, describe};
use super::model::{GameDetails, LinkView, NetworkModel, NetworkView};

acacia_editor_rs::package_asset!("network.html");

const DOCUMENT: &str = "package://acacia-networking/network.html";

/// Every capture has each game stop to answer, and the numbers of a table are
/// not read faster than this.
const CAPTURE_INTERVAL: Duration = Duration::from_millis(500);

/// The network session of each game of Play, and the link it simulates.
#[derive(Default)]
pub(crate) struct NetworkWindow {
    gui: Option<EditorGui<Self>>,
    model: NetworkModel,
    /// Whether Play changed since the last capture.
    play_changed: Rc<Cell<bool>>,
    subscription: Option<u64>,
    /// What the document shows. One that is mounted again shows nothing yet.
    shown: Option<(UIDocumentInstanceId, NetworkView)>,
}

#[editor_window(
    id = "acacia.net.network",
    title = "Network",
    category = "Networking",
    dock = "Right"
)]
impl EditorWindow for NetworkWindow {
    fn on_enable(&mut self, window: &WindowHandle) -> Result<(), Failure> {
        window.properties_mut()?.set_update_interval(CAPTURE_INTERVAL)?;
        let changed = Rc::clone(&self.play_changed);
        let subscription =
            EditorContext::current()?.subscribe(EditorEventKind::PlayModeChanged, move |_| changed.set(true))?;
        self.subscription = Some(subscription);
        Ok(())
    }

    fn on_disable(&mut self, _window: &WindowHandle) -> Result<(), Failure> {
        if let Some(subscription) = self.subscription.take() {
            EditorContext::current()?.events.unsubscribe(subscription);
        }
        Ok(())
    }

    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Failure> {
        self.gui = Some(gui.clone());
        gui.load(DOCUMENT)?;
        gui.on_action("network-game", |window, _, action| {
            if is_click(action)
                && let Some(UICollectionKey::Text(name)) = action.collection_key()
            {
                window.model.choose(name);
            }
            window.paint()
        })?;
        gui.on_action("network-all-games", |window, _, action| {
            if is_click(action) {
                window.model.toggle_all_games();
            }
            window.paint()
        })?;
        for (field, id) in LinkField::ALL.into_iter().zip(FIELD_IDS) {
            gui.on_action(id, move |window, _, action| {
                if let Some(text) = typed(action) {
                    window.model.type_link(field, text);
                }
                window.paint()
            })?;
        }
        gui.on_action("network-apply", |window, _, action| {
            if is_click(action) {
                window.ask(|model, routes| model.apply(routes))?;
            }
            window.paint()
        })?;
        gui.on_action("network-common-link", |window, _, action| {
            if is_click(action)
                && let Some(UICollectionKey::Integer(key)) = action.collection_key()
                && let Ok(index) = usize::try_from(*key)
            {
                window.ask(|model, routes| model.apply_common(index, routes))?;
            }
            window.paint()
        })?;
        Ok(())
    }

    fn on_update(&mut self, _window: &WindowHandle) -> Result<(), Failure> {
        if self.play_changed.take() {
            self.model.play_changed();
        }
        self.ask(|model, routes| model.refresh(routes, &Instant::now))??;
        self.paint()
    }
}

/// The inputs of the fields, in the order of [`LinkField::ALL`].
const FIELD_IDS: [&str; LinkField::ALL.len()] = ["network-latency", "network-jitter", "network-loss"];

impl NetworkWindow {
    fn ask<R>(&mut self, task: impl FnOnce(&mut NetworkModel, super::games::Routes<'_>) -> R) -> Result<R, Failure> {
        let context = EditorContext::current()?;
        Ok(task(&mut self.model, &|route, arguments| {
            Ok(context.invoke(route, arguments)?)
        }))
    }

    /// Write what changed since the last time to the document, once it is
    /// mounted.
    fn paint(&mut self) -> Result<(), Failure> {
        let Some(gui) = &self.gui else {
            return Ok(());
        };
        let Some(document) = gui.document()? else {
            return Ok(());
        };
        let Some(instance) = document.document_instance()? else {
            return Ok(());
        };
        let shown = (instance, self.model.view());
        if self.shown.as_ref() == Some(&shown) {
            return Ok(());
        }
        show(&document, &shown.1)?;
        gui.request_repaint()?;
        self.shown = Some(shown);
        Ok(())
    }
}

fn show(document: &Document, view: &NetworkView) -> Result<(), Failure> {
    document.apply_bindings(&[
        UIBindingWrite::new("network_note", view.note.as_str()),
        UIBindingWrite::new("network_games_hidden", view.games.is_empty()),
        UIBindingWrite::new("network_details_hidden", view.details.is_none()),
        UIBindingWrite::new("network_link_hidden", view.link.is_none()),
    ])?;
    let games: Vec<_> = view
        .games
        .iter()
        .map(|game| {
            let class = match (game.chosen, game.trouble) {
                (true, true) => "chosen trouble",
                (true, false) => "chosen",
                (false, true) => "trouble",
                (false, false) => "",
            };
            record(
                UICollectionKey::Text(game.name.clone()),
                &[
                    ("name", &game.name),
                    ("role", game.role),
                    ("state", &game.state),
                    ("peers", &game.peers),
                    ("received", &game.received),
                    ("sent", &game.sent),
                    ("link", &game.link),
                    ("mark", mark(game.trouble)),
                    ("class", class),
                ],
            )
        })
        .collect();
    document.replace_collection("network-games", &games)?;
    if let Some(details) = &view.details {
        show_details(document, details)?;
    }
    if let Some(link) = &view.link {
        show_link(document, link)?;
    }
    Ok(())
}

fn show_details(document: &Document, details: &GameDetails) -> Result<(), Failure> {
    document.apply_bindings(&[
        UIBindingWrite::new("network_details_game", details.game.as_str()),
        UIBindingWrite::new("network_connections_hidden", details.connections.is_empty()),
        UIBindingWrite::new("network_counters_hidden", details.counters.is_empty()),
    ])?;
    let connections: Vec<_> = details
        .connections
        .iter()
        .map(|connection| {
            record(
                UICollectionKey::Text(connection.id.clone()),
                &[
                    ("id", &connection.id),
                    ("address", &connection.address),
                    ("transport", connection.transport),
                ],
            )
        })
        .collect();
    document.replace_collection("network-connections", &connections)?;
    let counters: Vec<_> = details
        .counters
        .iter()
        .map(|counter| {
            record(
                UICollectionKey::Text(counter.name.to_owned()),
                &[
                    ("name", counter.name),
                    ("value", &counter.value.to_string()),
                    ("mark", mark(counter.trouble)),
                    ("class", if counter.trouble { "trouble" } else { "" }),
                ],
            )
        })
        .collect();
    document.replace_collection("network-counters", &counters)?;
    Ok(())
}

fn show_link(document: &Document, link: &LinkView) -> Result<(), Failure> {
    document.apply_bindings(&[
        UIBindingWrite::new("network_target", link.target.as_str()),
        UIBindingWrite::new("network_all_games", link.all_games),
    ])?;
    for (field, [text, note, class]) in link.fields.iter().zip(FIELD_BINDINGS) {
        document.apply_bindings(&[
            UIBindingWrite::new(text, field.text.as_str()),
            UIBindingWrite::new(note, field.note.as_str()),
            UIBindingWrite::new(class, if field.refused { "refused" } else { "" }),
        ])?;
    }
    let common: Vec<_> = COMMON_LINKS
        .iter()
        .zip(0..)
        .map(|(common, index)| {
            record(
                UICollectionKey::Integer(index),
                &[("name", common.name), ("numbers", &describe(&common.conditions))],
            )
        })
        .collect();
    document.replace_collection("network-common-links", &common)?;
    let answers: Vec<_> = link
        .answers
        .iter()
        .map(|answer| {
            record(
                UICollectionKey::Text(answer.game.clone()),
                &[
                    ("game", &answer.game),
                    ("text", &answer.text),
                    ("class", if answer.refused { "refused" } else { "" }),
                ],
            )
        })
        .collect();
    document.replace_collection("network-answers", &answers)?;
    Ok(())
}

/// The bindings of the text, the note and the class of each field, in the order
/// of [`LinkField::ALL`].
const FIELD_BINDINGS: [[&str; 3]; LinkField::ALL.len()] = [
    ["network_latency", "network_latency_note", "network_latency_class"],
    ["network_jitter", "network_jitter_note", "network_jitter_class"],
    ["network_loss", "network_loss_note", "network_loss_class"],
];

fn record(key: UICollectionKey, fields: &[(&str, &str)]) -> UICollectionRecord {
    UICollectionRecord::new(
        key,
        fields
            .iter()
            .map(|(name, value)| UICollectionField::new(name, *value))
            .collect(),
    )
}

/// Trouble is told by a sign as well as by a color.
fn mark(trouble: bool) -> &'static str {
    if trouble { "!" } else { "" }
}

fn is_click(action: &UIEvent) -> bool {
    action.event_type() == "click"
}

/// The text a person typed into an input.
fn typed(action: &UIEvent) -> Option<String> {
    if action.event_type() != "input" || action.subject() != UIPropertyId::TEXT.value() {
        return None;
    }
    match &action.as_input()?.value {
        UIValue::Text(text) => Some(text.clone()),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../tests/network/window.rs"]
mod tests;
