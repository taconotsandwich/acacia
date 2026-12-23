//! The Rust script surface of the window package: [`Window`], the twin of
//! C# `Acacia.Engine.Window.Window`, over the window resources that
//! `acacia-window` owns.
#![forbid(unsafe_code)]

pub mod script;
mod window;

pub use window::Window;
