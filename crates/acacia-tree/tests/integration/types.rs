#![allow(non_snake_case)]

//! Mirrors of the managed test types more than one fixture uses.

use crate::tree_object;
use acacia_tree::TreeEnum;

/// The managed `TreeDamage { Blunt, Fire = 3, Ice }`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TreeDamage {
    #[default]
    Blunt,
    Fire,
    Ice,
}

impl TreeEnum for TreeDamage {
    const TYPE_NAME: &'static str = "TreeDamage";
    const MEMBERS: &'static [(&'static str, i64, Self)] = &[
        ("Blunt", 0, Self::Blunt),
        ("Fire", 3, Self::Fire),
        ("Ice", 4, Self::Ice),
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Blunt => "Blunt",
            Self::Fire => "Fire",
            Self::Ice => "Ice",
        }
    }
}

acacia_tree::enum_codec!(TreeDamage);

/// The managed `TreeAction`.
#[derive(Debug, PartialEq)]
pub struct TreeAction {
    pub damageType: TreeDamage,
    pub name: String,
    pub power: i32,
}

impl Default for TreeAction {
    fn default() -> Self {
        Self {
            damageType: TreeDamage::Blunt,
            name: String::new(),
            power: 5,
        }
    }
}

tree_object!(TreeAction, "Acacia.Engine.Tests.TreeAction", [damageType, name, power]);

/// The managed `TreeStats` struct.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreeStats {
    pub health: i32,
    pub speed: f32,
}

impl Default for TreeStats {
    fn default() -> Self {
        Self {
            health: 100,
            speed: 1.0,
        }
    }
}

tree_object!(TreeStats, "Acacia.Engine.Tests.TreeStats", [health, speed]);

/// The managed `TreeQuiet`, whose callbacks are the default ones, which do nothing.
#[derive(Debug, PartialEq)]
pub struct TreeQuiet {
    pub value: i32,
}

impl Default for TreeQuiet {
    fn default() -> Self {
        Self { value: 1 }
    }
}

impl acacia_tree::SerializationCallbacks for TreeQuiet {}

tree_object!(
    TreeQuiet,
    "Acacia.Engine.Tests.TreeQuiet",
    version = acacia_tree::DEFAULT_TREE_VERSION,
    upgrade = false,
    callbacks = true,
    [value]
);
