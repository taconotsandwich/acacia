use acacia_core::Entity;
use acacia_editor::{
    package::PresetCounts,
    session::{PlayPlanSource, PlayPlans},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::{SESSION_THREAD_CLOSED, SessionHandle};
use acacia_ui_api::{UICollectionKey, UIEvent, UIPopupReason, UIPropertyId};
use acacia_ui_mount::dom::{Document, Element, UICollectionRow, UICollectionRows};
use acacia_ui_mount::engine::{set_element_number, show_popover_at};

use crate::{
    actions::{self, ShellActionError},
    presentation::{element_hidden_by_id, flag, number, text},
    ui_event,
};

/// The menu of the plans Play can start, under the button beside Play. It
/// lists the plans, and holds a field for each number of the chosen preset.
#[derive(Clone, Default)]
pub struct PlanMenu {
    /// The button the menu is asked open under.
    asked: Option<Entity>,
    up: Option<OpenMenu>,
    /// Whether a field may hold what was typed in it, not the session's number.
    typed: bool,
}

#[derive(Clone)]
struct OpenMenu {
    button: Entity,
    /// Whether the popup shows its plans and none has the keyboard yet.
    due: bool,
    /// What held the keyboard as the menu took it.
    before: Option<Entity>,
}

/// Whether there is a plan to choose. The menu also shows why the project's
/// plans cannot be read.
pub fn offered(plans: &PlayPlans) -> bool {
    plans.problem.is_some() || plans.options.len() > 1
}

impl PlanMenu {
    /// Ask the menu open under the first button the window shows, and report
    /// whether it shows one.
    pub fn ask(&mut self, doc: &Document<'_>) -> bool {
        self.asked = ["world-transport-plan", "game-transport-plan"]
            .into_iter()
            .filter(|id| !element_hidden_by_id(doc, id))
            .find_map(|id| doc.get_element_by_id(id))
            .map(|button| button.entity());
        self.asked.is_some()
    }

    pub fn handle(
        &mut self,
        event: &UIEvent,
        session: &SessionHandle,
        doc: &Document<'_>,
    ) -> Option<Result<(), ShellActionError>> {
        match (event.authored_id(), event.event_type()) {
            ("world-transport-plan" | "game-transport-plan", "command") => {
                let button = event.target();
                self.asked = (self.asked != Some(button)).then_some(button);
                Some(Ok(()))
            }
            ("play-plan-popup", "toggle") if ui_event::is_popup_open(event) => {
                if let Some(up) = &mut self.up {
                    up.due = true;
                }
                Some(Ok(()))
            }
            ("play-plan-popup", "toggle") if ui_event::is_popup_close(event) => {
                // Escape drops what was typed, which a field commits as it
                // loses the keyboard.
                if event
                    .as_toggle()
                    .is_some_and(|toggle| toggle.reason == UIPopupReason::Escape)
                {
                    self.typed = true;
                    self.publish_counts(doc, &session.read().snapshot.play_plans);
                }
                self.close(doc, true);
                Some(Ok(()))
            }
            ("play-plan-option", "command") => {
                let plan = ui_event::item_text_key(event)?.to_owned();
                // The numbers of a preset show once it is chosen.
                let has_counts = session
                    .read()
                    .snapshot
                    .play_plans
                    .options
                    .iter()
                    .any(|option| option.name == plan && option.counts.is_some());
                if !has_counts {
                    self.asked = None;
                }
                Some(choose(session, plan, PresetCounts::default()))
            }
            (id, "change") if event.changed() == Some(UIPropertyId::VALUE) => {
                let mut counts = PresetCounts::default();
                let count = match id {
                    "play-plan-servers" => &mut counts.servers,
                    "play-plan-clients" => &mut counts.clients,
                    "play-plan-bots" => &mut counts.bots,
                    _ => return None,
                };
                *count = Some(ui_event::number(event)?.round() as u16);
                self.typed = true;
                let plan = session.read().snapshot.play_plans.chosen.clone();
                Some(choose(session, plan, counts))
            }
            _ => None,
        }
    }

    pub fn publish(&mut self, doc: &Document<'_>, snapshot: &EditorPanelSnapshot, rows: &mut UICollectionRows) {
        let plans = &snapshot.play_plans;
        let playing = snapshot.play_session_state.is_active();
        let offered = offered(plans);
        flag(doc, "play-plan-offered", offered);
        flag(doc, "play-plan-enabled", !playing);
        text(doc, "play-plan-label", &plans.chosen);
        text(
            doc,
            "play-plan-tooltip",
            if playing {
                "Stop play mode to choose another plan"
            } else {
                "Choose the play plan"
            },
        );
        flag(doc, "play-plan-has-problem", plans.problem.is_some());
        text(doc, "play-plan-problem", plans.problem.as_deref().unwrap_or_default());
        rows.publish(
            doc,
            "play-plans",
            plans
                .options
                .iter()
                .map(|plan| {
                    UICollectionRow::new(plan.name.as_str())
                        .text("label", &plan.name)
                        .text(
                            "source",
                            match plan.source {
                                PlayPlanSource::Editor => "Editor",
                                PlayPlanSource::Project => "project manifest",
                                PlayPlanSource::Package(package) => package,
                            },
                        )
                        .text("state", if plan.chosen { "current" } else { "" })
                        .flag("chosen", plan.chosen)
                })
                .collect(),
        );
        self.publish_counts(doc, plans);
        if playing || !offered {
            self.asked = None;
        }
        match self.asked {
            // Play gives the keyboard to the game itself.
            None => self.close(doc, !playing),
            Some(button) if self.up.is_none() => self.open(doc, button),
            Some(_) => self.take_keyboard(doc, plans),
        }
    }

    /// Shows the numbers of the chosen preset. One the preset never uses has
    /// no field.
    fn publish_counts(&mut self, doc: &Document<'_>, plans: &PlayPlans) {
        let typed = std::mem::take(&mut self.typed);
        let counts = plans
            .options
            .iter()
            .find(|plan| plan.chosen)
            .and_then(|plan| plan.counts);
        for (id, count) in [
            ("play-plan-servers", counts.map(|counts| counts.servers)),
            ("play-plan-clients", counts.map(|counts| counts.clients)),
            ("play-plan-bots", counts.map(|counts| counts.bots)),
        ] {
            let count = count.filter(|count| count.limit > 0);
            flag(doc, &format!("{id}-shown"), count.is_some());
            let (Some(count), Some(field)) = (count, doc.get_element_by_id(id)) else {
                continue;
            };
            let _ = field.set_attribute("max", &count.limit.to_string());
            number(doc, id, f64::from(count.value));
            text(doc, &format!("{id}-limit"), &format!("max {}", count.limit));
            // The field keeps the words typed in it, which the session may have
            // rounded or refused.
            if typed {
                let _ = set_element_number(&field, f64::from(count.value));
            }
        }
    }

    /// Opens the menu under `button`.
    fn open(&mut self, doc: &Document<'_>, button: Entity) {
        let (Some(popup), Some(anchor)) = (doc.get_element_by_id("play-plan-popup"), doc.get_element(button)) else {
            return;
        };
        self.up = Some(OpenMenu {
            button,
            due: false,
            before: None,
        });
        // The button's hint closes, or it would cover the first plans.
        let _ = anchor.class_list().add("picker-open");
        let _ = show_popover_at(&popup, Some(button));
    }

    /// Puts the keyboard on the chosen plan once the popup shows it, since a
    /// plan takes no focus before.
    fn take_keyboard(&mut self, doc: &Document<'_>, plans: &PlayPlans) {
        let (Some(up), Some(list)) = (
            self.up.as_mut().filter(|up| up.due),
            doc.get_element_by_id("play-plan-options"),
        ) else {
            return;
        };
        up.due = false;
        up.before = doc.active_element().map(|element| element.entity());
        let chosen = plans.options.iter().find(|plan| plan.chosen);
        if let Some(plan) = chosen.or(plans.options.first()) {
            let key = UICollectionKey::Text(plan.name.clone());
            if let Some(option) = doc.find_collection_item(&list, &key, "play-plan-option") {
                let _ = option.focus();
            }
        }
    }

    /// Closes the menu. With `give_back` the keyboard goes back to what held
    /// it, unless a press moved it already.
    fn close(&mut self, doc: &Document<'_>, give_back: bool) {
        self.asked = None;
        let Some(up) = self.up.take() else {
            return;
        };
        if let Some(button) = doc.get_element(up.button) {
            let _ = button.class_list().remove("picker-open");
        }
        let Some(popup) = doc.get_element_by_id("play-plan-popup") else {
            return;
        };
        let _ = popup.close();
        let held = doc
            .active_element()
            .is_none_or(|element| is_within(element, popup.entity()));
        if give_back && held {
            let _ = doc.clear_focus();
            if let Some(before) = up.before.and_then(|entity| doc.get_element(entity)) {
                let _ = before.focus();
            }
        }
    }
}

fn is_within(element: Element<'_, '_>, container: Entity) -> bool {
    std::iter::successors(Some(element), |element| element.parent_element())
        .any(|element| element.entity() == container)
}

fn choose(session: &SessionHandle, plan: String, counts: PresetCounts<Option<u16>>) -> Result<(), ShellActionError> {
    session
        .with_session(move |session| session.choose_play_plan(&plan, counts))
        .ok_or_else(|| ShellActionError::refused(SESSION_THREAD_CLOSED))?
        .map_err(|error| ShellActionError::CommandRejected(error.to_string()))
        .and_then(actions::result)
}

#[cfg(test)]
#[path = "tests/play_presets.rs"]
pub(crate) mod tests;
