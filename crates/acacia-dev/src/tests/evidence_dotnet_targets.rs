#[test]
fn dotnet_policy_requires_a_bound_trx_path_and_complete_passed_inventory() {
    for trx in [
        DotnetTrxArtifact::new(
            "target/acacia-dev/not-dotnet-test-results/test-fixture",
            "target/acacia-dev/not-dotnet-test-results/test-fixture/results.trx",
        ),
        DotnetTrxArtifact::new(
            "target/acacia-dev/dotnet-test-results/test-fixture",
            "target/acacia-dev/dotnet-test-results/other/results.trx",
        ),
        {
            let mut trx = dotnet_trx();
            trx.logger_argument = "trx";
            trx
        },
    ] {
        let command = DotnetTestCommand::new("Tests.csproj", None, None, Vec::new(), trx);
        let args = command.args();
        let policy = EvidencePolicy::dotnet_test(
            command,
            vec![DotnetTestIdentity::fact("Acacia.Tests.Contract")],
            1,
            None,
        );
        assert!(
            policy.configuration_error("dotnet", &args, 0, 0).is_some(),
            "invalid TRX declaration was accepted: {trx:?}"
        );
    }

    let command = DotnetTestCommand::new("Tests.csproj", None, None, Vec::new(), dotnet_trx());
    let args = command.args();
    let policy = EvidencePolicy::dotnet_test(
        command,
        vec![DotnetTestIdentity::fact("Acacia.Tests.Contract")],
        2,
        None,
    );
    let error = policy.configuration_error("dotnet", &args, 0, 0).unwrap();
    assert!(error.contains("passed-inventory SHA-256"), "{error}");
}
