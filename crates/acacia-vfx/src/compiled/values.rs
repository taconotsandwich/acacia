// ---------------------------------------------------------------------------
// Compiled values
// ---------------------------------------------------------------------------

/// What a value evaluates against besides its own data.
#[derive(Clone, Copy)]
pub(crate) struct EvalContext<'a> {
    /// The effect's baked curves.
    pub luts: &'a LutAtlas,
    /// This instance's resolved parameters, in declaration order.
    pub parameters: &'a [Vec4],
}

/// A [`ParticleValue`] lowered for evaluation: curves are baked into the
/// effect's [`LutAtlas`] and bindings point at a parameter slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum CompiledValue<T> {
    Constant(T),
    Range {
        min: T,
        max: T,
        per_component: bool,
    },
    Curve {
        row: u32,
        multiplier: f32,
    },
    RangeCurve {
        min_row: u32,
        max_row: u32,
        multiplier: f32,
        per_component: bool,
    },
    Parameter {
        slot: u32,
        multiplier: f32,
    },
}

/// Lerp `a` toward `b` with a random blend from `random` on `channel` (one
/// draw, or one per component).
fn random_blend(
    a: [f32; 4],
    b: [f32; 4],
    components: usize,
    per_component: bool,
    random: ParticleRandom,
    channel: u32,
) -> [f32; 4] {
    let mut out = a;
    let shared = random.unit(channel);
    for component in 0..components {
        let t = if per_component {
            random.unit(channel.wrapping_add(component as u32))
        } else {
            shared
        };
        out[component] = a[component] + (b[component] - a[component]) * t;
    }
    out
}

fn scaled(values: [f32; 4], k: f32) -> [f32; 4] {
    values.map(|value| value * k)
}

impl<T: ValueType> CompiledValue<T> {
    /// Lower `value`. A binding to an unknown or mistyped parameter and a
    /// reserved expression fall back to `fallback`; the validator has already
    /// reported them as errors.
    pub(crate) fn compile(
        value: &ParticleValue<T>,
        luts: &mut LutAtlas,
        params: &[ParameterDecl],
        fallback: T,
    ) -> Self {
        match value {
            ParticleValue::Constant(value) => Self::Constant(*value),
            ParticleValue::Range { min, max, random } => Self::Range {
                min: *min,
                max: *max,
                per_component: *random == RandomMode::PerComponent,
            },
            ParticleValue::Curve { curve, multiplier } => Self::Curve {
                row: luts.add_curve(curve),
                multiplier: *multiplier,
            },
            ParticleValue::RangeCurve {
                min,
                max,
                multiplier,
                random,
            } => Self::RangeCurve {
                min_row: luts.add_curve(min),
                max_row: luts.add_curve(max),
                multiplier: *multiplier,
                per_component: *random == RandomMode::PerComponent,
            },
            ParticleValue::Binding {
                parameter,
                multiplier,
            } => match parameter_slot(params, parameter, T::COMPONENTS) {
                Some(slot) => Self::Parameter {
                    slot,
                    multiplier: *multiplier,
                },
                None => Self::Constant(fallback),
            },
            _ => Self::Constant(fallback),
        }
    }

    /// Evaluate at `x` for the particle (or decision) drawing from `random`
    /// on `channel`.
    pub(crate) fn eval(
        &self,
        x: f32,
        random: ParticleRandom,
        channel: u32,
        ctx: EvalContext<'_>,
    ) -> T {
        let n = T::COMPONENTS;
        match *self {
            Self::Constant(value) => value,
            Self::Range {
                min,
                max,
                per_component,
            } => T::from_array(random_blend(
                min.to_array(),
                max.to_array(),
                n,
                per_component,
                random,
                channel,
            )),
            Self::Curve { row, multiplier } => {
                T::from_array(scaled(ctx.luts.sample(row, x).to_array(), multiplier))
            }
            Self::RangeCurve {
                min_row,
                max_row,
                multiplier,
                per_component,
            } => {
                let a = ctx.luts.sample(min_row, x).to_array();
                let b = ctx.luts.sample(max_row, x).to_array();
                T::from_array(scaled(
                    random_blend(a, b, n, per_component, random, channel),
                    multiplier,
                ))
            }
            Self::Parameter { slot, multiplier } => {
                let value = ctx
                    .parameters
                    .get(slot as usize)
                    .copied()
                    .unwrap_or(Vec4::ZERO);
                T::from_array(scaled(value.to_array(), multiplier))
            }
        }
    }

    /// The value when it does not depend on `x`, the particle, or a parameter.
    pub(crate) fn as_constant(&self) -> Option<T> {
        match self {
            Self::Constant(value) => Some(*value),
            _ => None,
        }
    }

    /// The largest absolute component this value can take, or `None` when it
    /// is unbounded (a parameter can be set to anything).
    pub(crate) fn max_abs(&self, luts: &LutAtlas) -> Option<f32> {
        let n = T::COMPONENTS;
        let abs = |value: T| {
            value.to_array()[..n]
                .iter()
                .fold(0.0f32, |acc, component| acc.max(component.abs()))
        };
        match *self {
            Self::Constant(value) => Some(abs(value)),
            Self::Range { min, max, .. } => Some(abs(min).max(abs(max))),
            Self::Curve { row, multiplier } => Some(luts.max_abs(row, n) * multiplier.abs()),
            Self::RangeCurve {
                min_row,
                max_row,
                multiplier,
                ..
            } => Some(luts.max_abs(min_row, n).max(luts.max_abs(max_row, n)) * multiplier.abs()),
            Self::Parameter { .. } => None,
        }
    }

    /// The largest absolute component this value can take when it reads
    /// `params`: [`max_abs`](Self::max_abs), with a parameter binding
    /// resolved. Infinite when a parameter is.
    pub(crate) fn max_abs_with(&self, luts: &LutAtlas, params: &[Vec4]) -> f32 {
        match *self {
            Self::Parameter { slot, multiplier } => {
                let value = params.get(slot as usize).copied().unwrap_or(Vec4::ZERO);
                scaled(value.to_array(), multiplier)[..T::COMPONENTS]
                    .iter()
                    .fold(0.0f32, |acc, component| acc.max(component.abs()))
            }
            _ => self.max_abs(luts).unwrap_or(0.0),
        }
    }
}

/// The slot of `name` when it is declared with a type that can drive a value
/// of `components` components.
fn parameter_slot(params: &[ParameterDecl], name: &str, components: usize) -> Option<u32> {
    params
        .iter()
        .position(|decl| decl.name == name && crate::parameters::binds_to(decl.shape(), components))
        .map(|slot| slot as u32)
}

/// A [`ParticleColor`] lowered for evaluation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum CompiledColor {
    Constant(Vec4),
    Range {
        min: Vec4,
        max: Vec4,
        per_component: bool,
    },
    Gradient {
        row: u32,
    },
    TwoGradients {
        min_row: u32,
        max_row: u32,
    },
    RandomColor {
        row: u32,
    },
    Parameter {
        slot: u32,
        intensity: f32,
    },
}

impl CompiledColor {
    /// Lower `color`, falling back to `fallback` where the validator reported
    /// an error.
    pub(crate) fn compile(
        color: &ParticleColor,
        luts: &mut LutAtlas,
        params: &[ParameterDecl],
        fallback: Vec4,
    ) -> Self {
        match color {
            ParticleColor::Constant(color) => Self::Constant(*color),
            ParticleColor::Range { min, max, random } => Self::Range {
                min: *min,
                max: *max,
                per_component: *random == RandomMode::PerComponent,
            },
            ParticleColor::Gradient { gradient } => Self::Gradient {
                row: luts.add_gradient(gradient),
            },
            ParticleColor::TwoGradients { min, max } => Self::TwoGradients {
                min_row: luts.add_gradient(min),
                max_row: luts.add_gradient(max),
            },
            ParticleColor::RandomColor { gradient } => Self::RandomColor {
                row: luts.add_gradient(gradient),
            },
            ParticleColor::Binding {
                parameter,
                intensity,
            } => match parameter_slot(params, parameter, 4) {
                Some(slot) => Self::Parameter {
                    slot,
                    intensity: *intensity,
                },
                None => Self::Constant(fallback),
            },
            _ => Self::Constant(fallback),
        }
    }

    /// Evaluate at `x` for the particle drawing from `random` on `channel`.
    pub(crate) fn eval(
        &self,
        x: f32,
        random: ParticleRandom,
        channel: u32,
        ctx: EvalContext<'_>,
    ) -> Vec4 {
        match *self {
            Self::Constant(color) => color,
            Self::Range {
                min,
                max,
                per_component,
            } => Vec4::from_array(random_blend(
                min.to_array(),
                max.to_array(),
                4,
                per_component,
                random,
                channel,
            )),
            Self::Gradient { row } => ctx.luts.sample(row, x),
            Self::TwoGradients { min_row, max_row } => ctx
                .luts
                .sample(min_row, x)
                .lerp(ctx.luts.sample(max_row, x), random.unit(channel)),
            Self::RandomColor { row } => ctx.luts.sample(row, random.unit(channel)),
            Self::Parameter { slot, intensity } => {
                let color = ctx
                    .parameters
                    .get(slot as usize)
                    .copied()
                    .unwrap_or(Vec4::ONE);
                (color.truncate() * intensity).extend(color.w)
            }
        }
    }

    /// The color when it is the same for every particle at every age.
    pub(crate) fn as_constant(&self) -> Option<Vec4> {
        match self {
            Self::Constant(color) => Some(*color),
            _ => None,
        }
    }
}
