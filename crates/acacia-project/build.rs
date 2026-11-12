fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!(
        "cargo:rustc-env=ACACIA_PROJECT_TARGET={}",
        std::env::var("TARGET").expect("Cargo sets TARGET for build scripts")
    );
}
