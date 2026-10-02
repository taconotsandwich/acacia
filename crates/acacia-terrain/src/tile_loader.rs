include!("tile_loader/payload.rs");
include!("tile_loader/loader.rs");
include!("tile_loader/mips.rs");
include!("tile_loader/derived.rs");
#[cfg(test)]
#[path = "tests/tile_loader/mod.rs"]
mod tests;
