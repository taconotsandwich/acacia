//! The hash containers input state is built from.
//!
//! `InputResource` is handed to native (Rust) plugin scripts as a
//! reinterpretation of host memory, and a plugin dylib links its own copy of
//! `hashbrown`. `hashbrown`'s default hash builder mixes in a seed that each
//! copy of `foldhash` randomizes into its own process-global static, so the same
//! key hashes to different values on each side of the plugin boundary: a script
//! that asks the host's interner for `"Keyboard/Space"`, or its keyboard state
//! whether a control is held, silently gets nothing back while the entries are
//! plainly there. Only the hash is wrong, so nothing fails loudly.
//!
//! A fixed seed makes the hash a function of the key alone, which is what
//! "one side writes the map, the other side reads it" needs. The cost is the
//! per-process randomization that guards against collision-flooding, and none of
//! these maps are keyed by anything an attacker supplies - the keys are control
//! paths and ids the engine mints itself.

/// A hash map whose lookups agree across the native-plugin boundary.
pub type HashMap<K, V> = hashbrown::HashMap<K, V, foldhash::fast::FixedState>;

/// A hash set whose lookups agree across the native-plugin boundary.
pub type HashSet<T> = hashbrown::HashSet<T, foldhash::fast::FixedState>;
