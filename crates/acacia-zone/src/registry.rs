use std::any::{Any, TypeId};
use std::collections::HashMap;

use acacia_ecs::Resource;

use crate::value::{ZoneBlend, ZoneLerp, ZoneValue};

/// A typed set of zone parameters that one engine system owns.
///
/// The system that consumes the override implements this on a plain struct
/// whose parameters are [`ZoneValue`]s, then registers it with the
/// [`ZoneOverrideRegistry`].
pub trait ZoneOverride: Clone + Send + Sync + 'static {
    /// The name a zone profile stores this override under. It must be
    /// unique and stable, like an asset type name.
    const TYPE_NAME: &'static str;

    /// Describe each parameter and how it blends.
    fn parameters(parameters: &mut ZoneParameters<Self>);
}

type ApplyFn<T> = Box<dyn Fn(&mut T, &T, f32) + Send + Sync>;

struct Parameter<T> {
    name: &'static str,
    blend: ZoneBlend,
    apply: ApplyFn<T>,
}

/// The parameters of override type `T`, in the order its owner declared
/// them.
pub struct ZoneParameters<T> {
    parameters: Vec<Parameter<T>>,
}

impl<T: 'static> ZoneParameters<T> {
    fn new() -> Self {
        Self {
            parameters: Vec::new(),
        }
    }

    /// A parameter that interpolates from the running value toward the
    /// zone's value by the zone's blend factor.
    pub fn lerp<P: ZoneLerp + Send + Sync + 'static>(
        &mut self,
        name: &'static str,
        get: fn(&T) -> &ZoneValue<P>,
        get_mut: fn(&mut T) -> &mut ZoneValue<P>,
    ) -> &mut Self {
        self.push(
            name,
            ZoneBlend::Lerp,
            Box::new(move |running, zone, factor| {
                let source = get(zone);
                if source.overrides {
                    let target = get_mut(running);
                    target.value = target.value.zone_lerp(&source.value, factor);
                }
            }),
        )
    }

    /// A parameter that takes the zone's value once the zone's blend factor
    /// reaches 0.5, such as a bool that switches an effect on or off.
    pub fn step<P: Clone + Send + Sync + 'static>(
        &mut self,
        name: &'static str,
        get: fn(&T) -> &ZoneValue<P>,
        get_mut: fn(&mut T) -> &mut ZoneValue<P>,
    ) -> &mut Self {
        self.push(
            name,
            ZoneBlend::Step,
            Box::new(move |running, zone, factor| {
                let source = get(zone);
                if source.overrides && factor >= 0.5 {
                    get_mut(running).value = source.value.clone();
                }
            }),
        )
    }

    /// Each parameter's name and blend, in declaration order.
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, ZoneBlend)> + '_ {
        self.parameters
            .iter()
            .map(|parameter| (parameter.name, parameter.blend))
    }

    /// Blend every overridden parameter of `zone` into `running`.
    pub(crate) fn apply(&self, running: &mut T, zone: &T, factor: f32) {
        for parameter in &self.parameters {
            (parameter.apply)(running, zone, factor);
        }
    }

    fn push(&mut self, name: &'static str, blend: ZoneBlend, apply: ApplyFn<T>) -> &mut Self {
        assert!(
            self.parameters
                .iter()
                .all(|parameter| parameter.name != name),
            "zone parameter '{name}' is declared twice"
        );
        self.parameters.push(Parameter { name, blend, apply });
        self
    }
}

struct Registration {
    type_name: &'static str,
    parameters: Box<dyn Any + Send + Sync>,
}

/// The override types engine systems have registered, keyed by type.
#[derive(Default)]
pub struct ZoneOverrideRegistry {
    registrations: HashMap<TypeId, Registration>,
}

impl Resource for ZoneOverrideRegistry {}

impl ZoneOverrideRegistry {
    /// Register override type `T`. Registering it again replaces the entry.
    ///
    /// # Panics
    ///
    /// When a different type already uses `T::TYPE_NAME`.
    pub fn register<T: ZoneOverride>(&mut self) {
        let type_id = TypeId::of::<T>();
        let clash = self
            .registrations
            .iter()
            .any(|(id, registration)| *id != type_id && registration.type_name == T::TYPE_NAME);
        assert!(
            !clash,
            "zone override type name '{}' is already registered by another type",
            T::TYPE_NAME
        );
        let mut parameters = ZoneParameters::<T>::new();
        T::parameters(&mut parameters);
        self.registrations.insert(
            type_id,
            Registration {
                type_name: T::TYPE_NAME,
                parameters: Box::new(parameters),
            },
        );
    }

    /// The registered parameters of `T`, or `None` if `T` is not registered.
    pub fn parameters<T: ZoneOverride>(&self) -> Option<&ZoneParameters<T>> {
        self.registrations
            .get(&TypeId::of::<T>())
            .and_then(|registration| registration.parameters.downcast_ref())
    }

    /// The registered override type names.
    pub fn type_names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.registrations
            .values()
            .map(|registration| registration.type_name)
    }
}
