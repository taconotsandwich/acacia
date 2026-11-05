use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use acacia_binary::{Table, Value};
use acacia_ecs::Resource;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::loader::ZoneProfileLoader;
use crate::profile::{Entry, ZoneProfileError};
use crate::value::{ZoneBlend, ZoneLerp, ZoneValue};

/// A typed set of zone parameters that one engine system owns.
///
/// The system that consumes the override implements this on a plain struct
/// whose parameters are [`ZoneValue`]s, then registers it with the
/// [`ZoneOverrideRegistry`]. `Default` is the override a profile document
/// starts from: parameters the document leaves out keep their default.
pub trait ZoneOverride: Clone + Default + Send + Sync + 'static {
    /// The name a zone profile stores this override under. It must be
    /// unique and stable, like an asset type name.
    const TYPE_NAME: &'static str;

    /// Describe each parameter and how it blends.
    fn parameters(parameters: &mut ZoneParameters<Self>);
}

type ApplyFn<T> = Box<dyn Fn(&mut T, &T, f32) + Send + Sync>;
#[cfg(any(feature = "authoring", test))]
type EncodeFn<T> = Box<dyn Fn(&T) -> Result<Value, String> + Send + Sync>;
type DecodeFn<T> = Box<dyn Fn(&mut T, Value) -> Result<(), String> + Send + Sync>;

struct Parameter<T> {
    name: &'static str,
    blend: ZoneBlend,
    // Only an evaluation applies a zone, and evaluation needs a dimension.
    #[cfg_attr(
        not(any(feature = "dimension-2d", feature = "dimension-3d")),
        allow(dead_code)
    )]
    apply: ApplyFn<T>,
    #[cfg(any(feature = "authoring", test))]
    encode: EncodeFn<T>,
    decode: DecodeFn<T>,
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
    pub fn lerp<P>(
        &mut self,
        name: &'static str,
        get: fn(&T) -> &ZoneValue<P>,
        get_mut: fn(&mut T) -> &mut ZoneValue<P>,
    ) -> &mut Self
    where
        P: ZoneLerp + Serialize + DeserializeOwned + Send + Sync + 'static,
    {
        self.push(Parameter {
            name,
            blend: ZoneBlend::Lerp,
            apply: Box::new(move |running, zone, factor| {
                let source = get(zone);
                if source.overrides {
                    let target = get_mut(running);
                    target.value = target.value.zone_lerp(&source.value, factor);
                }
            }),
            #[cfg(any(feature = "authoring", test))]
            encode: encoder(get),
            decode: decoder(get_mut),
        })
    }

    /// A parameter that takes the zone's value once the zone's blend factor
    /// reaches 0.5, such as a bool that switches an effect on or off.
    pub fn step<P>(
        &mut self,
        name: &'static str,
        get: fn(&T) -> &ZoneValue<P>,
        get_mut: fn(&mut T) -> &mut ZoneValue<P>,
    ) -> &mut Self
    where
        P: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
    {
        self.push(Parameter {
            name,
            blend: ZoneBlend::Step,
            apply: Box::new(move |running, zone, factor| {
                let source = get(zone);
                if source.overrides && factor >= 0.5 {
                    get_mut(running).value = source.value.clone();
                }
            }),
            #[cfg(any(feature = "authoring", test))]
            encode: encoder(get),
            decode: decoder(get_mut),
        })
    }

    /// Each parameter's name and blend, in declaration order.
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, ZoneBlend)> + '_ {
        self.parameters
            .iter()
            .map(|parameter| (parameter.name, parameter.blend))
    }

    /// Blend every overridden parameter of `zone` into `running`.
    #[cfg_attr(
        not(any(feature = "dimension-2d", feature = "dimension-3d")),
        allow(dead_code)
    )]
    pub(crate) fn apply(&self, running: &mut T, zone: &T, factor: f32) {
        for parameter in &self.parameters {
            (parameter.apply)(running, zone, factor);
        }
    }

    fn push(&mut self, parameter: Parameter<T>) -> &mut Self {
        let name = parameter.name;
        assert!(
            self.parameters.iter().all(|declared| declared.name != name),
            "zone parameter '{name}' is declared twice"
        );
        self.parameters.push(parameter);
        self
    }
}

impl<T: ZoneOverride> ZoneParameters<T> {
    /// The parameters `T` declares.
    pub(crate) fn declared() -> Self {
        let mut parameters = Self::new();
        T::parameters(&mut parameters);
        parameters
    }

    /// Every parameter of `value`, keyed by name.
    #[cfg(any(feature = "authoring", test))]
    pub(crate) fn encode(&self, value: &T) -> Result<Table, ZoneProfileError> {
        let mut table = Table::new();
        for parameter in &self.parameters {
            let encoded = (parameter.encode)(value)
                .map_err(|error| ZoneProfileError::parameter::<T>(parameter.name, &error))?;
            table.insert(parameter.name.to_string(), encoded);
        }
        Ok(table)
    }

    /// The override a parameter table describes. Parameters the table leaves
    /// out keep `T::default()`'s.
    pub(crate) fn decode(&self, table: &Table) -> Result<T, ZoneProfileError> {
        let mut value = T::default();
        for (name, encoded) in table {
            let parameter = self
                .parameters
                .iter()
                .find(|parameter| parameter.name == name)
                .ok_or_else(|| {
                    ZoneProfileError::new(format!(
                        "override '{}' has no parameter '{name}'",
                        T::TYPE_NAME
                    ))
                })?;
            (parameter.decode)(&mut value, encoded.clone())
                .map_err(|error| ZoneProfileError::parameter::<T>(name, &error))?;
        }
        Ok(value)
    }
}

#[cfg(any(feature = "authoring", test))]
fn encoder<T: 'static, P: Serialize + 'static>(get: fn(&T) -> &ZoneValue<P>) -> EncodeFn<T> {
    Box::new(move |value| acacia_binary::to_value(get(value)).map_err(|error| error.to_string()))
}

fn decoder<T: 'static, P: DeserializeOwned + 'static>(
    get_mut: fn(&mut T) -> &mut ZoneValue<P>,
) -> DecodeFn<T> {
    Box::new(move |value, encoded| {
        *get_mut(value) = acacia_binary::from_value(encoded).map_err(|error| error.to_string())?;
        Ok(())
    })
}

/// Decodes one override's parameter table into a profile entry.
type DecodeOverrideFn = fn(&Table) -> Result<Entry, ZoneProfileError>;

fn decode_override<T: ZoneOverride>(table: &Table) -> Result<Entry, ZoneProfileError> {
    ZoneParameters::<T>::declared()
        .decode(table)
        .map(Entry::typed)
}

/// The override decoders by type name, shared between the registry and the
/// profile loaders it hands out, so a type registered after a loader was
/// made still loads.
#[derive(Clone, Default)]
pub(crate) struct OverrideDecoders(Arc<RwLock<HashMap<&'static str, DecodeOverrideFn>>>);

impl OverrideDecoders {
    pub(crate) fn get(&self, type_name: &str) -> Option<DecodeOverrideFn> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(type_name)
            .copied()
    }

    fn insert(&self, type_name: &'static str, decode: DecodeOverrideFn) {
        self.0
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(type_name, decode);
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
    decoders: OverrideDecoders,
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
        self.registrations.insert(
            type_id,
            Registration {
                type_name: T::TYPE_NAME,
                parameters: Box::new(ZoneParameters::<T>::declared()),
            },
        );
        self.decoders.insert(T::TYPE_NAME, decode_override::<T>);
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

    /// A loader for profile assets that decodes every override type this
    /// registry holds, including types registered after the call.
    pub fn loader(&self) -> ZoneProfileLoader {
        ZoneProfileLoader::new(self.decoders.clone())
    }
}
