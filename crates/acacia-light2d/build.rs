// Minify the embedded WGSL shaders into OUT_DIR at compile time. The source
// `.wgsl` files under the workspace `shaders/` tree are never modified; the
// `include_str!` sites read the minified copies. Minification preserves line
// counts so `acacia-shader`'s SourceMap spans stay valid.
fn main() {
    acacia_wgsl_minify::mirror_minified_shaders("../../shaders", "shaders");
}
