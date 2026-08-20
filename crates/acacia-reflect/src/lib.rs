#![forbid(unsafe_code)]

pub mod component;

pub use component::{
    CloneFn, ComponentInfo, ComponentRegistry, ComponentTypeId, DropFn, RemovalPolicy,
    RequiredComponent, RequiredDefaultFn, TypedComponentTypeId,
};
