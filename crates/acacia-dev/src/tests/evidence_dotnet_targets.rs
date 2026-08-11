#[test]
fn dotnet_policy_requires_a_bound_trx_path() {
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
            None,
        );
        assert!(
            policy.configuration_error("dotnet", &args, 0, 0).is_some(),
            "invalid TRX declaration was accepted: {trx:?}"
        );
    }
}

#[test]
fn dotnet_policy_derives_expected_count_from_the_recorded_inventory() {
    let policy = EvidencePolicy::dotnet_test(
        DotnetTestCommand::new("Tests.csproj", None, None, Vec::new(), dotnet_trx()),
        vec![DotnetTestIdentity::fact("Acacia.Tests.Contract")],
        Some(vec![
            "Acacia.Tests.Contract".to_owned(),
            "Acacia.Tests.Other".to_owned(),
        ]),
    );
    let EvidencePolicy::DotnetTestTarget(target) = policy else {
        panic!("dotnet evidence constructor returned another policy kind");
    };
    assert_eq!(target.expected_executed(), Some(2));
}
