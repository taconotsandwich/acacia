//! A text edit's identity and commit lifecycle, independent of native focus.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldEdit {
    pub dirty: bool,
    pub target: String,
    pub observed_text: String,
    pub observed_target: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldEvent {
    Focus,
    Edit,
    Change,
    Accept,
    Blur,
    Cancel,
    Accepted,
    Rejected,
}

pub struct FieldContext<'a> {
    pub text: &'a str,
    pub bound: &'a str,
    pub target: &'a str,
    pub focused: bool,
    pub commit_on_blur: bool,
    pub clear_on_accept: bool,
    pub rejected: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct FieldEffect {
    pub edited: bool,
    pub commit: bool,
    pub replacement: Option<String>,
}

impl FieldEdit {
    pub fn transition(&mut self, event: FieldEvent, context: &FieldContext<'_>) -> FieldEffect {
        let mut effect = FieldEffect::default();
        match event {
            FieldEvent::Focus => self.settle(context.text, context.target),
            FieldEvent::Edit | FieldEvent::Change => {
                let changed =
                    self.observed_text != context.text || self.observed_target != context.target;
                let user_edit = event == FieldEvent::Edit
                    || (context.focused
                        && context.text != context.bound
                        && self.observed_target == context.target);
                if changed && user_edit {
                    self.dirty = true;
                    self.target = context.target.to_owned();
                    self.observed_text = context.text.to_owned();
                    self.observed_target = context.target.to_owned();
                    effect.edited = true;
                }
            }
            FieldEvent::Accept => {
                if self.target != context.target {
                    self.replace(context.bound, context.target, &mut effect);
                } else {
                    self.settle(context.text, context.target);
                    effect.commit = true;
                }
            }
            FieldEvent::Blur => {
                if context.commit_on_blur {
                    if self.dirty && self.target == context.target && context.text != context.bound
                    {
                        effect.commit = true;
                        self.settle(context.text, context.target);
                    } else {
                        self.replace(context.bound, context.target, &mut effect);
                    }
                } else {
                    self.settle(context.text, context.target);
                }
            }
            FieldEvent::Cancel | FieldEvent::Rejected => {
                self.replace(context.bound, context.target, &mut effect);
            }
            FieldEvent::Accepted => {
                if context.clear_on_accept {
                    self.replace("", context.target, &mut effect);
                } else if context.rejected {
                    self.replace(context.bound, context.target, &mut effect);
                }
            }
        }
        effect
    }

    fn settle(&mut self, text: &str, target: &str) {
        self.dirty = false;
        self.target = target.to_owned();
        self.observed_text = text.to_owned();
        self.observed_target = target.to_owned();
    }

    fn replace(&mut self, text: &str, target: &str, effect: &mut FieldEffect) {
        self.settle(text, target);
        effect.replacement = Some(text.to_owned());
    }
}

#[cfg(test)]
#[path = "tests/field.rs"]
mod tests;
