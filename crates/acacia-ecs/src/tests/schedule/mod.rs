use super::*;
use crate::command::Commands;
use crate::component::{Health, Position};
use crate::resource::Resource;
use crate::system::param::{Res, ResMut};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

struct Counter {
    value: u32,
}
impl Resource for Counter {}

struct Log {
    entries: Vec<String>,
}
impl Resource for Log {}

mod dynamic;
mod fixed;
mod general;
mod ready;
