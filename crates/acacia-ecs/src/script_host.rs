use std::collections::HashMap;

/// Opaque type identifier for a C# script class. In the full engine this would
/// be assigned by the scripting runtime; here it is just a numeric id.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ScriptTypeId(pub u64);

/// Opaque handle to a managed object on the C# GC heap.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct GCHandle(pub u64);

/// Bitmask indicating which lifecycle callbacks a script type overrides.
/// Used to skip FFI dispatch for callbacks the script doesn't implement.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CallbackMask(pub u8);

impl CallbackMask {
    pub const CB_AWAKE: u8 = 1 << 0;
    pub const CB_START: u8 = 1 << 1;
    pub const CB_UPDATE: u8 = 1 << 2;
    pub const CB_FIXED: u8 = 1 << 3;
    pub const CB_LATE: u8 = 1 << 4;
    pub const CB_ON_ENABLE: u8 = 1 << 5;
    pub const CB_ON_DISABLE: u8 = 1 << 6;
    pub const CB_DESTROY: u8 = 1 << 7;

    pub const ALL: Self = Self(
        Self::CB_START
            | Self::CB_UPDATE
            | Self::CB_FIXED
            | Self::CB_LATE
            | Self::CB_DESTROY
            | Self::CB_AWAKE
            | Self::CB_ON_ENABLE
            | Self::CB_ON_DISABLE,
    );

    pub const NONE: Self = Self(0);

    /// Returns true if the given bit is set in this mask.
    pub fn has(self, bit: u8) -> bool {
        self.0 & bit != 0
    }
}

/// Registration data for a script type.
#[derive(Clone, Debug)]
pub struct TypeRegistration {
    pub name: String,
    pub callback_mask: CallbackMask,
    pub execution_order: i32,
}

/// Manages script type registration.
///
/// Holds the type registry that maps script type IDs to their metadata
/// (name, callback mask, execution order). Script instance storage has
/// been moved to ECS archetype columns via `ScriptSlot` components.
pub struct ScriptHost {
    type_registry: HashMap<ScriptTypeId, TypeRegistration>,
}

impl ScriptHost {
    pub fn new() -> Self {
        Self {
            type_registry: HashMap::new(),
        }
    }

    /// Register a script type by id and name.
    pub fn register_type(
        &mut self,
        type_id: ScriptTypeId,
        name: String,
        callback_mask: CallbackMask,
    ) {
        self.type_registry.insert(
            type_id,
            TypeRegistration {
                name,
                callback_mask,
                execution_order: 0,
            },
        );
    }

    /// Set the execution order for a registered script type.
    /// Lower values execute first. Types with equal order run in unspecified order.
    pub fn set_execution_order(&mut self, type_id: ScriptTypeId, order: i32) {
        if let Some(reg) = self.type_registry.get_mut(&type_id) {
            reg.execution_order = order;
        }
    }

    /// Get the execution order for a registered script type.
    /// Returns 0 (default) if the type is not registered.
    pub fn execution_order(&self, type_id: ScriptTypeId) -> i32 {
        self.type_registry
            .get(&type_id)
            .map_or(0, |r| r.execution_order)
    }

    /// Look up the name of a registered script type.
    pub fn type_name(&self, type_id: ScriptTypeId) -> Option<&str> {
        self.type_registry.get(&type_id).map(|r| r.name.as_str())
    }

    /// Look up the callback mask of a registered script type.
    pub fn callback_mask(&self, type_id: ScriptTypeId) -> Option<CallbackMask> {
        self.type_registry.get(&type_id).map(|r| r.callback_mask)
    }

    /// Return true if the given script type has been registered.
    pub fn is_type_registered(&self, type_id: ScriptTypeId) -> bool {
        self.type_registry.contains_key(&type_id)
    }
}

impl Default for ScriptHost {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_and_lookup_type() {
        let mut host = ScriptHost::new();
        host.register_type(ScriptTypeId(1), "PlayerMover".to_owned(), CallbackMask::ALL);
        assert_eq!(host.type_name(ScriptTypeId(1)), Some("PlayerMover"));
        assert!(host.is_type_registered(ScriptTypeId(1)));
        assert!(!host.is_type_registered(ScriptTypeId(99)));
    }

    #[test]
    fn type_name_unknown_returns_none() {
        let host = ScriptHost::new();
        assert_eq!(host.type_name(ScriptTypeId(42)), None);
    }

    #[test]
    fn register_type_overwrites() {
        let mut host = ScriptHost::new();
        host.register_type(ScriptTypeId(1), "OldName".to_owned(), CallbackMask::ALL);
        host.register_type(ScriptTypeId(1), "NewName".to_owned(), CallbackMask::ALL);
        assert_eq!(host.type_name(ScriptTypeId(1)), Some("NewName"));
    }

    #[test]
    fn callback_mask_has_checks_bits() {
        let mask = CallbackMask(CallbackMask::CB_START | CallbackMask::CB_UPDATE);
        assert!(mask.has(CallbackMask::CB_START));
        assert!(mask.has(CallbackMask::CB_UPDATE));
        assert!(!mask.has(CallbackMask::CB_FIXED));
        assert!(!mask.has(CallbackMask::CB_LATE));
        assert!(!mask.has(CallbackMask::CB_DESTROY));
    }

    #[test]
    fn callback_mask_all_has_every_bit() {
        let mask = CallbackMask::ALL;
        assert!(mask.has(CallbackMask::CB_START));
        assert!(mask.has(CallbackMask::CB_UPDATE));
        assert!(mask.has(CallbackMask::CB_FIXED));
        assert!(mask.has(CallbackMask::CB_LATE));
        assert!(mask.has(CallbackMask::CB_DESTROY));
        assert!(mask.has(CallbackMask::CB_AWAKE));
        assert!(mask.has(CallbackMask::CB_ON_ENABLE));
        assert!(mask.has(CallbackMask::CB_ON_DISABLE));
    }

    #[test]
    fn callback_mask_none_has_no_bits() {
        let mask = CallbackMask::NONE;
        assert!(!mask.has(CallbackMask::CB_START));
        assert!(!mask.has(CallbackMask::CB_UPDATE));
        assert!(!mask.has(CallbackMask::CB_FIXED));
        assert!(!mask.has(CallbackMask::CB_LATE));
        assert!(!mask.has(CallbackMask::CB_DESTROY));
        assert!(!mask.has(CallbackMask::CB_AWAKE));
        assert!(!mask.has(CallbackMask::CB_ON_ENABLE));
        assert!(!mask.has(CallbackMask::CB_ON_DISABLE));
    }

    #[test]
    fn callback_mask_stored_in_registration() {
        let mut host = ScriptHost::new();
        let mask = CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_LATE);
        host.register_type(ScriptTypeId(1), "Test".to_owned(), mask);
        assert_eq!(host.callback_mask(ScriptTypeId(1)), Some(mask));
    }

    #[test]
    fn callback_mask_unknown_type_returns_none() {
        let host = ScriptHost::new();
        assert_eq!(host.callback_mask(ScriptTypeId(99)), None);
    }

    #[test]
    fn execution_order_defaults_to_zero() {
        let mut host = ScriptHost::new();
        host.register_type(ScriptTypeId(1), "Test".to_owned(), CallbackMask::ALL);
        assert_eq!(host.execution_order(ScriptTypeId(1)), 0);
    }

    #[test]
    fn set_execution_order_stores_value() {
        let mut host = ScriptHost::new();
        host.register_type(ScriptTypeId(1), "Test".to_owned(), CallbackMask::ALL);
        host.set_execution_order(ScriptTypeId(1), -100);
        assert_eq!(host.execution_order(ScriptTypeId(1)), -100);
    }

    #[test]
    fn execution_order_unregistered_returns_zero() {
        let host = ScriptHost::new();
        assert_eq!(host.execution_order(ScriptTypeId(99)), 0);
    }

    #[test]
    fn set_execution_order_ignores_unregistered() {
        let mut host = ScriptHost::new();
        host.set_execution_order(ScriptTypeId(99), 42);
        assert_eq!(host.execution_order(ScriptTypeId(99)), 0);
    }
}
