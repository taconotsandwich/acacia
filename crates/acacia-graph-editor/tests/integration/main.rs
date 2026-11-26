extern crate acacia_graph_editor;

#[cfg(feature = "host")]
mod host;
// The Graph panel in the editor shell, which registers with the shell from
// this crate's `shell` module.
#[cfg(feature = "shell")]
mod shell;
