pub(crate) fn server_product_feature_compile_step() -> Step {
    Step::command(
        "isolation.runtime-server-product-check",
        "runtime dedicated-server product feature check",
        "cargo",
        vec![
            "check",
            "-p",
            "acacia-runtime",
            "--no-default-features",
            "--features",
            "acacia-core,internal-server-tilemap,internal-server-terrain,acacia-physics3d,internal-server-cloth,acacia-networking,internal-server-http,server",
        ],
    )
    .with_evidence(EvidencePolicy::CompileOnly)
    .with_timeout(Duration::from_secs(600))
}
