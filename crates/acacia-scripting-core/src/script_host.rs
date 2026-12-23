/// Opaque type identifier for a script class. In the full engine this would
/// be assigned by the scripting runtime; here it is just a numeric id.
///
/// Script identity lives in a single hash space shared by every scripting
/// language: the id is `xxh64` of the script's fully-qualified name string,
/// with seed `0`. C# scripts use `.`-separated names (`MyGame.PlayerController`)
/// and Rust scripts use `::`-separated names (`my_game::PlayerController`); the
/// two never collide because they hash distinct byte strings.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ScriptTypeId(u64);

impl ScriptTypeId {
    /// Derive the id for a script from its fully-qualified name.
    ///
    /// This is the canonical, single source of truth for name -> id in the
    /// shared script-identity hash space (`xxh64(name, 0)`). Every scripting
    /// front-end (C# and Rust) must funnel through it so that the same name
    /// always yields the same id.
    pub fn from_name(name: &str) -> Self {
        Self(xxhash_rust::xxh64::xxh64(name.as_bytes(), 0))
    }

    /// Wrap a pre-hashed script type id read from FFI, a field map or wire data
    /// without verifying that it matches a script name hash.
    pub const fn from_raw_unchecked(raw: u64) -> Self {
        Self(raw)
    }

    /// Return the underlying `xxh64` hash value.
    pub const fn value(self) -> u64 {
        self.0
    }
}

/// Bitmask indicating which lifecycle callbacks a script type overrides.
/// Used to skip FFI dispatch for callbacks the script doesn't implement.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CallbackMask(pub u16);

impl CallbackMask {
    pub const CB_AWAKE: u16 = 1 << 0;
    pub const CB_START: u16 = 1 << 1;
    pub const CB_UPDATE: u16 = 1 << 2;
    pub const CB_FIXED: u16 = 1 << 3;
    pub const CB_LATE: u16 = 1 << 4;
    pub const CB_ON_ENABLE: u16 = 1 << 5;
    pub const CB_ON_DISABLE: u16 = 1 << 6;
    pub const CB_DESTROY: u16 = 1 << 7;
    /// Application-level signals. Unlike the bits above these are not per-entity
    /// events: the host raises them once for the whole process and fans them out
    /// to every attached script that opted in.
    pub const CB_APPLICATION_QUIT: u16 = 1 << 8;
    pub const CB_APPLICATION_FOCUS_GAINED: u16 = 1 << 9;
    pub const CB_APPLICATION_FOCUS_LOST: u16 = 1 << 10;
    pub const CB_APPLICATION_SUSPENDED: u16 = 1 << 11;
    pub const CB_APPLICATION_RESUMED: u16 = 1 << 12;
    pub const CB_LOW_MEMORY: u16 = 1 << 13;

    pub const ALL: Self = Self(
        Self::CB_START
            | Self::CB_UPDATE
            | Self::CB_FIXED
            | Self::CB_LATE
            | Self::CB_DESTROY
            | Self::CB_AWAKE
            | Self::CB_ON_ENABLE
            | Self::CB_ON_DISABLE
            | Self::CB_APPLICATION_QUIT
            | Self::CB_APPLICATION_FOCUS_GAINED
            | Self::CB_APPLICATION_FOCUS_LOST
            | Self::CB_APPLICATION_SUSPENDED
            | Self::CB_APPLICATION_RESUMED
            | Self::CB_LOW_MEMORY,
    );

    pub const NONE: Self = Self(0);

    /// Returns true if the given bit is set in this mask.
    pub fn has(self, bit: u16) -> bool {
        self.0 & bit != 0
    }
}

#[cfg(test)]
#[path = "tests/script_host/mod.rs"]
mod tests;
