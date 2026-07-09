fn main() {
    println!("cargo:rerun-if-changed=ui/main.slint");
    println!("cargo:rerun-if-changed=../acacia-editor-shell/ui/theme.slint");
    println!("cargo:rerun-if-changed=../acacia-editor-shell/ui/primitives.slint");
    println!("cargo:rerun-if-changed=../acacia-editor-shell/ui/icons.slint");
    println!("cargo:rerun-if-changed=../acacia-editor-shell/ui/tooltip.slint");
    slint_build::compile("ui/main.slint").expect("failed to compile launcher ui");
}
