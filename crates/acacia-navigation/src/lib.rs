//! Navigation shared by both dimensions: agent types, areas and their costs,
//! project settings, debug-draw primitives, polygon geometry, corridor search
//! and funnel smoothing, local avoidance, and the runtime installer and
//! schedule names the 2D and 3D runtimes order against.

#![forbid(unsafe_code)]

pub mod agent;
pub mod agent_type;
pub mod area;
pub mod area_costs;
pub mod component;
pub mod corridor;
pub mod debug;
pub mod engine;
pub mod funnel;
pub mod geometry;
pub mod path;
pub mod raycast;
pub mod runtime;
pub mod rvo;
pub mod settings;

pub mod script;
