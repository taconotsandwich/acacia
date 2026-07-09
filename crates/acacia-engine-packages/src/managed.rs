use crate::resolution::ResolvedEnginePackages;

pub fn managed_engine_package_defines(packages: &ResolvedEnginePackages) -> String {
    std::iter::once("ACACIA_ENGINE_PACKAGE_FILTERED".to_string())
        .chain(
            packages
                .enabled()
                .iter()
                .map(|package| managed_engine_package_define(package)),
        )
        .collect::<Vec<_>>()
        .join(";")
}

pub fn managed_engine_package_define(package: &str) -> String {
    let mut define = String::from("ACACIA_ENGINE_PACKAGE_");
    for ch in package.chars() {
        if ch.is_ascii_alphanumeric() {
            define.push(ch.to_ascii_uppercase());
        } else {
            define.push('_');
        }
    }
    define
}
