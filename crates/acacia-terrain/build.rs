// Minify the embedded WGSL shaders into OUT_DIR at compile time. The source
// `.wgsl` files under `src/shaders/` are never modified; the `include_str!`
// sites read the minified copies. Minification preserves line counts so naga's
// error spans stay meaningful.
fn main() {
    acacia_wgsl_minify::mirror_minified_shaders("src/shaders", "shaders");
    for module in ["common", "light", "pbr", "public"] {
        acacia_wgsl_minify::mirror_minified_shaders(
            format!("../../shaders/{module}"),
            &format!("shaders/{module}"),
        );
    }
}
