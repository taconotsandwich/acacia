#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum ScriptRpcDirection {
    Server = 0,
    Client = 1,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScriptRpcMethod {
    pub id: u64,
    pub script_type: u64,
    pub signature: u64,
    pub direction: ScriptRpcDirection,
    pub require_owner: bool,
    pub predict: bool,
}

impl ScriptRpcMethod {
    pub fn is_valid(self) -> bool {
        self.id != 0
            && self.script_type != 0
            && self.signature != 0
            && !(self.direction == ScriptRpcDirection::Client && self.require_owner)
            && (!self.predict
                || (self.direction == ScriptRpcDirection::Server && self.require_owner))
    }
}
