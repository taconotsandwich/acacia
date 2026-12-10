// Minify the embedded WGSL shaders into OUT_DIR at compile time. The source
// `.wgsl` files under `src/shaders/` are never modified; the `include_str!`
// sites read the minified copies. Minification preserves line counts so naga's
// error spans stay meaningful.
fn main() {
    acacia_wgsl_minify::mirror_minified_shaders("src/shaders", "shaders");
    acacia_wgsl_minify::mirror_minified_shaders("../../shaders/common", "shaders/common");
    acacia_wgsl_minify::mirror_minified_shaders("../../shaders/public/render", "shaders/public/render");
    acacia_wgsl_minify::mirror_minified_shaders("../../shaders/render", "shaders/render");
    acacia_wgsl_minify::mirror_minified_shaders("../../shaders/light2d", "shaders/light2d");
}
