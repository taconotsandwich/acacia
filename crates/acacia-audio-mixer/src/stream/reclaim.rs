use std::fmt::Debug;

pub trait ReclaimDrainer: Debug + Send + Sync {
    fn drain(&self) -> usize;
}
