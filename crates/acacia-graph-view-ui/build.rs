fn main() {
    println!("cargo:rerun-if-changed=assets/graph-view.html");
    println!("cargo:rerun-if-changed=assets/graph-view.css");
    let manifest =
        acacia_ui_compiler::assemble_authoring_manifest(&[]).expect("engine authoring manifest");
    let markup = std::fs::read_to_string("assets/graph-view.html")
        .expect("graph template")
        .replace(
            "{{stylesheet}}",
            &std::fs::read_to_string("assets/graph-view.css").expect("graph styles"),
        );
    let document = acacia_ui_compiler::compile_ui_document("graph-view.html", &markup, &manifest)
        .expect("graph template must compile");
    let path =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo output directory"))
            .join("graph-view.uic");
    std::fs::write(path, document.to_bytes()).expect("compiled graph template");
}
