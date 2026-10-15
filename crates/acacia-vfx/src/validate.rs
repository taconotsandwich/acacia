//! Authoring checks for particle effects.
//!
//! [`validate_effect`] reports everything in an effect that cannot work as
//! written. *Errors* make an effect unusable (a binding to an undeclared
//! parameter, a non-finite number, a reserved expression), and the asset
//! loader refuses to load an effect with any. *Warnings* flag values the
//! runtime clamps or ignores (a negative rate, a burst probability above one)
//! so the author learns about them instead of guessing.
//!
//! Each diagnostic names the offending field by its document path, such as
//! `emission.bursts[0].probability`.
//!
//! [`validate_effect_for`] also checks the effect against the backend and
//! dimension an emitter runs it on: a feature that backend does not run (see
//! [`CAPABILITIES`]) is an error there.

use std::fmt;

use crate::compiled::CompiledEffect;
use crate::effect::{EmitterShapeDesc, ModifierDesc, ParticleEffect};
use crate::emitter::ParticleBackend;
use crate::events::{CollisionMode, ParticleDimension};
use crate::parameters::ParameterDecl;
use crate::value::{ParticleColor, ParticleValue, ValueType};

/// How serious a [`Diagnostic`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Severity {
    /// The runtime clamps or ignores the value; the effect still works.
    Warning,
    /// The effect cannot work as written.
    Error,
}

/// One problem found in an effect.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Diagnostic {
    /// How serious the problem is.
    pub severity: Severity,
    /// The document path of the offending field.
    pub path: String,
    /// What is wrong.
    pub message: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let severity = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(f, "{severity} at `{}`: {}", self.path, self.message)
    }
}

/// Everything [`validate_effect`] or [`validate_effect_for`] found.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EffectReport {
    diagnostics: Vec<Diagnostic>,
}

impl EffectReport {
    /// Every diagnostic, in document order.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// The errors.
    pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == Severity::Error)
    }

    /// The warnings.
    pub fn warnings(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == Severity::Warning)
    }

    /// Whether any error was found.
    pub fn has_errors(&self) -> bool {
        self.errors().next().is_some()
    }

    /// Whether nothing at all was found.
    pub fn is_clean(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

/// Check `effect` for authoring problems.
pub fn validate_effect(effect: &ParticleEffect) -> EffectReport {
    let mut checker = Checker {
        decls: &effect.parameters,
        diagnostics: Vec::new(),
    };
    checker.parameters();
    checker.lifecycle(effect);
    checker.emission(effect);
    checker.shape(effect);
    checker.initial(effect);
    for (index, modifier) in effect.modifiers.iter().enumerate() {
        checker.modifier(&format!("modifiers[{index}]"), modifier);
    }
    checker.render(effect);
    checker.collision(effect);
    checker.lod(effect);
    for (index, sub) in effect.sub_emitters.iter().enumerate() {
        if sub.count == 0 {
            checker.warn(
                format!("sub_emitters[{index}].count"),
                "releases no particles",
            );
        }
    }
    EffectReport {
        diagnostics: checker.diagnostics,
    }
}

struct Checker<'a> {
    decls: &'a [ParameterDecl],
    diagnostics: Vec<Diagnostic>,
}

impl Checker<'_> {
    fn push(&mut self, severity: Severity, path: String, message: impl Into<String>) {
        self.diagnostics.push(Diagnostic {
            severity,
            path,
            message: message.into(),
        });
    }

    fn error(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.push(Severity::Error, path.into(), message);
    }

    fn warn(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.push(Severity::Warning, path.into(), message);
    }

    fn numbers(&mut self, path: &str, numbers: &[f32]) {
        if numbers.iter().any(|number| !number.is_finite()) {
            self.error(path, "holds a non-finite number");
        }
    }

    fn binding(&mut self, path: &str, parameter: &str, components: usize) {
        match self.decls.iter().find(|decl| decl.name == parameter) {
            None => self.error(path, format!("binds to undeclared parameter `{parameter}`")),
            Some(decl) if !decl.kind().binds_to(components) => self.error(
                path,
                format!(
                    "binds to parameter `{parameter}` of type {:?}, which cannot drive a value with {components} component(s)",
                    decl.kind()
                ),
            ),
            Some(_) => {}
        }
    }

    fn value<T: ValueType>(&mut self, path: &str, value: &ParticleValue<T>) {
        self.numbers(path, &value.authored_numbers());
        match value {
            ParticleValue::Binding { parameter, .. } => {
                self.binding(path, parameter, T::COMPONENTS);
            }
            ParticleValue::Expression { .. } => self.error(
                path,
                "expression values are reserved for a future release; use a constant, range, curve or binding",
            ),
            ParticleValue::Curve { curve, .. } if curve.is_empty() => {
                self.error(path, "curve has no keys");
            }
            ParticleValue::RangeCurve { min, max, .. } if min.is_empty() || max.is_empty() => {
                self.error(path, "curve has no keys");
            }
            _ => {}
        }
    }

    /// A value that must not go negative, checked where it is a constant.
    fn non_negative(&mut self, path: &str, value: &ParticleValue<f32>, what: &str) {
        self.value(path, value);
        if let Some(constant) = value.as_constant() {
            if constant < 0.0 {
                self.warn(path, format!("negative {what} is treated as zero"));
            }
        }
    }

    fn color(&mut self, path: &str, color: &ParticleColor) {
        self.numbers(path, &color.authored_numbers());
        match color {
            ParticleColor::Binding { parameter, .. } => self.binding(path, parameter, 4),
            ParticleColor::Expression { .. } => self.error(
                path,
                "expression values are reserved for a future release; use a constant, range, gradient or binding",
            ),
            ParticleColor::Gradient { gradient } | ParticleColor::RandomColor { gradient }
                if gradient.is_empty() =>
            {
                self.error(path, "gradient has no keys");
            }
            ParticleColor::TwoGradients { min, max } if min.is_empty() || max.is_empty() => {
                self.error(path, "gradient has no keys");
            }
            _ => {}
        }
    }

    fn parameters(&mut self) {
        for (index, decl) in self.decls.iter().enumerate() {
            let path = format!("parameters[{index}]");
            if decl.name.is_empty() {
                self.error(format!("{path}.name"), "parameter name is empty");
            }
            if self.decls[..index]
                .iter()
                .any(|other| other.name == decl.name)
            {
                self.error(
                    format!("{path}.name"),
                    format!("parameter `{}` is declared twice", decl.name),
                );
            }
            if !decl.default.is_finite() {
                self.error(format!("{path}.default"), "holds a non-finite number");
            }
        }
    }

    fn lifecycle(&mut self, effect: &ParticleEffect) {
        let lifecycle = &effect.lifecycle;
        if let Some(duration) = lifecycle.duration {
            if !duration.is_finite() || duration <= 0.0 {
                self.error(
                    "lifecycle.duration",
                    "must be a positive number of seconds; omit it to emit forever",
                );
            }
        }
        self.non_negative("lifecycle.start_delay", &lifecycle.start_delay, "delay");
        if lifecycle.prewarm && (lifecycle.cycle_length().is_none() || !lifecycle.looping) {
            self.warn(
                "lifecycle.prewarm",
                "prewarm needs a looping emitter with a duration; it is ignored",
            );
        }
        if lifecycle.max_particles == 0 {
            self.warn("lifecycle.max_particles", "a cap of zero spawns nothing");
        } else if lifecycle.max_particles > crate::buffer::MAX_PARTICLE_CAPACITY {
            self.warn(
                "lifecycle.max_particles",
                format!(
                    "is clamped to {} particles per emitter",
                    crate::buffer::MAX_PARTICLE_CAPACITY
                ),
            );
        }
    }

    fn emission(&mut self, effect: &ParticleEffect) {
        let emission = &effect.emission;
        self.non_negative("emission.rate_over_time", &emission.rate_over_time, "rate");
        self.non_negative(
            "emission.rate_over_distance",
            &emission.rate_over_distance,
            "rate",
        );
        for (index, burst) in emission.bursts.iter().enumerate() {
            let path = format!("emission.bursts[{index}]");
            self.numbers(&path, &[burst.time, burst.interval, burst.probability]);
            self.non_negative(&format!("{path}.count"), &burst.count, "count");
            if !(0.0..=1.0).contains(&burst.probability) {
                self.warn(format!("{path}.probability"), "is clamped to [0, 1]");
            }
            if burst.cycles != 1 && burst.interval <= 0.0 {
                self.warn(
                    format!("{path}.interval"),
                    "a repeating burst needs a positive interval; it fires once",
                );
            }
        }
    }

    fn shape(&mut self, effect: &ParticleEffect) {
        self.numbers("shape", &effect.shape.authored_numbers());
        let negative = match &effect.shape {
            EmitterShapeDesc::Sphere { radius }
            | EmitterShapeDesc::Hemisphere { radius }
            | EmitterShapeDesc::Circle { radius }
            | EmitterShapeDesc::Cone { radius, .. } => *radius < 0.0,
            EmitterShapeDesc::Edge { length } => *length < 0.0,
            EmitterShapeDesc::Box { half_extents } => half_extents.min_element() < 0.0,
            EmitterShapeDesc::Rectangle { half_extents } => half_extents.min_element() < 0.0,
            _ => false,
        };
        if negative {
            self.warn("shape", "negative extents are mirrored");
        }
        let options = &effect.shape_options;
        self.numbers("shape_options", &options.authored_numbers());
        if options.arc <= 0.0 {
            self.warn(
                "shape_options.arc",
                "an arc of zero spawns on a single line",
            );
        }
        for (name, blend) in [
            ("randomize_direction", options.randomize_direction),
            ("spherize_direction", options.spherize_direction),
        ] {
            if !(0.0..=1.0).contains(&blend) {
                self.warn(format!("shape_options.{name}"), "is clamped to [0, 1]");
            }
        }
    }

    fn initial(&mut self, effect: &ParticleEffect) {
        let initial = &effect.initial;
        self.value("initial.lifetime", &initial.lifetime);
        if initial
            .lifetime
            .as_constant()
            .is_some_and(|life| life <= 0.0)
        {
            self.warn("initial.lifetime", "particles with no lifetime die at once");
        }
        self.value("initial.speed", &initial.speed);
        self.value("initial.size", &initial.size);
        self.value("initial.rotation", &initial.rotation);
        self.value("initial.angular_velocity", &initial.angular_velocity);
        self.color("initial.color", &initial.color);
    }

    fn modifier(&mut self, path: &str, modifier: &ModifierDesc) {
        let field = |name: &str| format!("{path}.{name}");
        match modifier {
            ModifierDesc::Gravity(m) => self.value(&field("acceleration"), &m.acceleration),
            ModifierDesc::ForceOverLifetime(m) => self.value(&field("force"), &m.force),
            ModifierDesc::VelocityOverLifetime(m) => self.value(&field("velocity"), &m.velocity),
            ModifierDesc::Noise(m) => {
                self.value(&field("amplitude"), &m.amplitude);
                self.numbers(path, &[m.frequency, m.scroll_speed]);
                if !(1..=8).contains(&m.octaves) {
                    self.warn(field("octaves"), "is clamped to 1..=8");
                }
            }
            ModifierDesc::LinearDrag(m) => self.non_negative(&field("drag"), &m.drag, "drag"),
            ModifierDesc::LimitVelocity(m) => {
                self.non_negative(&field("max_speed"), &m.max_speed, "speed limit");
                self.numbers(&field("damping"), &[m.damping]);
                if !(0.0..=1.0).contains(&m.damping) {
                    self.warn(field("damping"), "is clamped to [0, 1]");
                }
            }
            ModifierDesc::InheritVelocity(m) => self.value(&field("factor"), &m.factor),
            ModifierDesc::ColorOverLifetime(m) => self.color(&field("color"), &m.color),
            ModifierDesc::SizeOverLifetime(m) => self.value(&field("size"), &m.size),
            ModifierDesc::RotationOverLifetime(m) => self.value(&field("rotation"), &m.rotation),
            ModifierDesc::TextureSheetAnimation(m) => {
                if m.grid.x == 0 || m.grid.y == 0 {
                    self.error(
                        field("grid"),
                        "a sprite sheet needs at least one column and row",
                    );
                }
                self.value(&field("frame"), &m.frame);
                if m.cycles == 0 {
                    self.warn(field("cycles"), "zero cycles plays the sheet once");
                }
            }
        }
    }

    fn render(&mut self, effect: &ParticleEffect) {
        let render = &effect.render;
        self.numbers(
            "render.stretch",
            &[render.stretch.length_scale, render.stretch.velocity_scale],
        );
        self.numbers("render.trail.lifetime", &[render.trail.lifetime]);
        if render.trail.lifetime <= 0.0 {
            self.warn("render.trail.lifetime", "a trail needs a positive lifetime");
        }
        self.value("render.trail.width", &render.trail.width);
    }

    fn collision(&mut self, effect: &ParticleEffect) {
        let collision = &effect.collision;
        self.numbers(
            "collision",
            &[collision.bounce, collision.dampen, collision.lifetime_loss],
        );
        for (name, value) in [
            ("dampen", collision.dampen),
            ("lifetime_loss", collision.lifetime_loss),
        ] {
            if !(0.0..=1.0).contains(&value) {
                self.warn(format!("collision.{name}"), "is clamped to [0, 1]");
            }
        }
    }

    fn lod(&mut self, effect: &ParticleEffect) {
        if let Some(lod) = &effect.lod {
            self.numbers("lod", &[lod.near, lod.far, lod.factor]);
            if lod.near > lod.far {
                self.warn("lod.near", "is beyond `far`; the reduced band is empty");
            }
        }
    }
}

include!("validate/capability.rs");

#[cfg(test)]
#[path = "tests/validate/mod.rs"]
mod tests;
