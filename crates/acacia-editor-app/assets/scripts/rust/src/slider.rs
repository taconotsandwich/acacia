use acacia_core::Entity;
use acacia_ui_api::{UIEvent, UIPointerButton, UIPropertyId};
use acacia_ui_controls::{
    pointer::{Effect, Event, PointerGesture, Policy},
    value_edit::{ValueContext, ValueEdit, ValueEffect, ValueEvent},
};
use acacia_ui_mount::dom::Document;
use acacia_ui_mount::engine::{element_layout_rect, set_element_number};
use acacia_window::{PointerButton, WindowInputFrames};

use crate::{
    presentation::{self, shown},
    ui_event,
};

#[derive(Clone)]
pub struct Slider {
    id: &'static str,
    edit: ValueEdit,
    gesture: PointerGesture,
    capture: Option<(Entity, u64)>,
    clicked: bool,
    cancelled: bool,
    draft: String,
    focus: Option<String>,
    blur: Option<u64>,
    slider_rect: Option<[f32; 4]>,
    hold_value: bool,
    press_point: [f32; 2],
    restore: Option<(Entity, f32)>,
}

impl Slider {
    pub fn new(id: &'static str) -> Self {
        Self {
            id,
            edit: ValueEdit::default(),
            gesture: PointerGesture::default(),
            capture: None,
            clicked: false,
            cancelled: false,
            draft: String::new(),
            focus: None,
            blur: None,
            slider_rect: None,
            hold_value: false,
            press_point: [0.0; 2],
            restore: None,
        }
    }

    pub fn cancel(&mut self, context: &ValueContext<'_>) -> Option<ValueEffect> {
        self.restore = None;
        if !self.edit.dragging && !self.edit.editing {
            return None;
        }
        self.cancelled = self.edit.dragging;
        self.gesture = PointerGesture::default();
        self.focus = None;
        // Slint tears the inline field down on every close and its focus goes
        // with it, so a field closed under the person never keeps the keyboard
        // -- or what they typed -- while it is hidden.
        self.blur = self.capture.filter(|_| self.edit.editing).map(|(_, window)| window);
        Some(self.edit.transition(ValueEvent::Cancel, context))
    }

    pub fn measure(&mut self, doc: &Document<'_>, element: impl Fn(&str) -> Option<Entity>) {
        self.slider_rect = element(self.id)
            .and_then(|entity| doc.get_element(entity))
            .filter(|el| el.check_visibility(shown()))
            .and_then(|el| element_layout_rect(&el))
            .map(|rect| [rect.x, rect.y, rect.width, rect.height]);
    }

    pub fn observe(
        &mut self,
        context: &ValueContext<'_>,
        doc: &Document<'_>,
        frames: &WindowInputFrames,
        element: impl Fn(&str) -> Option<Entity>,
    ) -> Option<ValueEffect> {
        self.measure(doc, &element);
        let (source, window) = self.capture?;
        let frame = frames.get(acacia_core::engine::window_id_from_raw(window));
        if self.cancelled && frame.is_none_or(|frame| !frame.buttons().contains(PointerButton::Left)) {
            self.cancelled = false;
        }
        let hidden = element(&format!("{}-host", self.id))
            .and_then(|entity| doc.get_element(entity))
            .is_none_or(|el| !el.check_visibility(shown()));
        // A drag outlives its window's focus, as Slint's press does, while the
        // inline field closes when the window loses focus, as Slint's field
        // does when it loses the keyboard.
        let cancelled = frame.is_none_or(|frame| {
            self.edit.editing && frame.focus_lost()
                || self.edit.dragging
                    && frame
                        .key_transitions()
                        .iter()
                        .any(|edge| edge.pressed && edge.control_path == "Keyboard/Escape")
        });
        if hidden || cancelled || element(self.id) != Some(source) || self.edit.target != context.target {
            return self.cancel(context);
        }
        None
    }

    pub fn handle(&mut self, event: &UIEvent, context: &ValueContext<'_>) -> Option<ValueEffect> {
        if event.authored_id() == format!("{}-input", self.id) {
            if !self.edit.editing || self.edit.target != context.target {
                return None;
            }
            return Some(match event.event_type() {
                "input" if event.subject() == UIPropertyId::TEXT.value() => {
                    self.draft = ui_event::text(event)?.into();
                    ValueEffect::default()
                }
                "submit" | "blur" => {
                    if event.event_type() == "submit" {
                        self.focus = Some(self.id.into());
                    }
                    self.edit.transition(ValueEvent::Submit(&self.draft), context)
                }
                "cancel" => {
                    self.focus = Some(self.id.into());
                    self.edit.transition(ValueEvent::CloseInput, context)
                }
                _ => return None,
            });
        }
        if event.authored_id() != self.id {
            return None;
        }
        if event.event_type() == "pointercancel" {
            return self.cancel(context);
        }
        if event.event_type() == "input" && event.subject() == UIPropertyId::VALUE.value() {
            if self.cancelled || self.edit.editing {
                return Some(ValueEffect::default());
            }
            let value = ui_event::number(event)? as f32;
            if self.edit.dragging && self.hold_value {
                self.restore = Some((event.target(), context.value));
                return Some(ValueEffect::default());
            }
            return Some(if self.edit.dragging {
                self.edit.transition(ValueEvent::Move(value), context)
            } else {
                ValueEffect {
                    moved: None,
                    commit: Some(value),
                }
            });
        }
        let pointer = event.as_pointer()?;
        let point = [pointer.client_x, pointer.client_y];
        match event.event_type() {
            "pointerdown" if pointer.button == UIPointerButton::Primary => {
                self.cancelled = false;
                self.clicked = false;
                self.capture = Some((event.target(), event.window().value()));
                self.press_point = point;
                let fraction = acacia_ui_controls::fraction_of_value(context.minimum, context.maximum, context.value);
                self.hold_value = self.slider_rect.is_some_and(|[sx, sy, sw, sh]| {
                    let track_x = sx + 6.0;
                    let track_w = (sw - 12.0).max(0.0);
                    let x = track_x + track_w * fraction - 6.0;
                    let y = sy + sh * 0.5 - 6.0;
                    point[0] >= x && point[0] <= x + 12.0 && point[1] >= y && point[1] <= y + 12.0
                });
                self.gesture
                    .transition(Event::Press, context.target, point, true, Policy::DOCK);
                Some(self.edit.transition(ValueEvent::Begin(context.value), context))
            }
            "pointermove" if self.edit.dragging => {
                if point != self.press_point {
                    self.hold_value = false;
                }
                self.gesture
                    .transition(Event::Move, context.target, point, true, Policy::DOCK);
                Some(ValueEffect::default())
            }
            "pointerup" if pointer.button == UIPointerButton::Primary => {
                self.clicked = self
                    .gesture
                    .transition(Event::Release, context.target, point, true, Policy::DOCK)
                    == Effect::Click;
                self.cancelled = false;
                Some(self.edit.transition(ValueEvent::Release, context))
            }
            "click" if self.clicked => {
                self.clicked = false;
                if pointer.click_count >= 2 && pointer.click_count.is_multiple_of(2) {
                    self.draft = acacia_ui_controls::format_display(context.value, 3);
                    self.focus = Some(format!("{}-input", self.id));
                    Some(self.edit.transition(ValueEvent::OpenInput, context))
                } else {
                    Some(ValueEffect::default())
                }
            }
            _ => None,
        }
    }

    pub fn publish(&mut self, doc: &Document<'_>, context: &ValueContext<'_>) {
        let value = self.value(context);
        presentation::number(doc, self.id, value.into());
        presentation::flag(doc, &format!("{}-editing", self.id), self.edit.editing);
        presentation::flag(doc, &format!("{}-sliding", self.id), !self.edit.editing);
        presentation::text(doc, &format!("{}-draft", self.id), &self.draft);
        self.paint(doc, |id| doc.get_element_by_id(id).map(|el| el.entity()));
    }

    pub fn value(&self, context: &ValueContext<'_>) -> f32 {
        if self.edit.dragging {
            self.edit.preview
        } else {
            context.value
        }
    }

    pub fn editing(&self) -> bool {
        self.edit.editing
    }

    pub fn dragging(&self) -> bool {
        self.edit.dragging
    }

    pub fn draft(&self) -> &str {
        &self.draft
    }

    pub fn paint(&mut self, doc: &Document<'_>, element: impl Fn(&str) -> Option<Entity>) {
        if let Some((entity, value)) = self.restore.take()
            && let Some(el) = doc.get_element(entity)
        {
            let _ = set_element_number(&el, value.into());
        }
        if self.blur.take().is_some() {
            let _ = doc.clear_focus();
        }
        if let Some(entity) = self.focus.as_ref().and_then(|id| element(id))
            && let Some(el) = doc.get_element(entity)
        {
            let _ = el.focus();
            self.focus = None;
        }
    }
}
