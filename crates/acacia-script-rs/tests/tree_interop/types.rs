//! Mirrors of the managed test types more than one fixture uses.

use acacia_script_rs::serializable;

/// The managed `TreeDamage { Blunt, Fire = 3, Ice }`.
#[serializable]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TreeDamage {
    #[default]
    Blunt,
    Fire = 3,
    Ice,
}

/// The managed `TreeAction`, whose `damageType` key comes from `rename_all`.
#[serializable(name = "Acacia.Engine.Tests.TreeAction", rename_all = "camelCase")]
#[derive(Debug, PartialEq)]
pub struct TreeAction {
    pub damage_type: TreeDamage,
    pub name: String,
    pub power: i32,
}

impl Default for TreeAction {
    fn default() -> Self {
        Self {
            damage_type: TreeDamage::Blunt,
            name: String::new(),
            power: 5,
        }
    }
}

/// The managed `TreeStats` struct.
#[serializable(name = "Acacia.Engine.Tests.TreeStats")]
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
