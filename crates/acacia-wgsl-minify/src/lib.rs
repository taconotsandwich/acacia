//! Compile-time WGSL minifier for the engine's embedded shaders.
//!
//! The renderer crates embed their `.wgsl` sources with `include_str!`. Roughly
//! 40% of those bytes are `//` comments and leading indentation that add nothing
//! to the shipped binary. This crate strips that noise at build time.
//!
//! # Line-count invariant
//!
//! The engine's shader pipeline (`acacia-shader`) preprocesses `#import` /
//! `#ifdef` directives and builds a `SourceMap` whose error spans reference
//! *line numbers within each source file*. Minification therefore MUST preserve
//! line counts exactly: comment-only and blank lines become empty lines, they
//! are never deleted, and no newline is ever added or removed. See
//! [`minify`] for the precise guarantees.
//!
//! # Usage
//!
//! This crate is used only as a `[build-dependencies]` entry. A renderer crate's
//! `build.rs` calls [`mirror_minified_shaders`] to write minified copies of its
//! shader tree into `OUT_DIR`; the source `.wgsl` files are never modified. The
//! `include_str!` sites are then repointed at the `OUT_DIR` copies.

#![forbid(unsafe_code)]

mod build_support;
mod minify;

pub use build_support::mirror_minified_shaders;
pub use minify::minify;
