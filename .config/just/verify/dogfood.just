# backend client/server conformance
[private, group("network-extended"), group("dogfood")]
[metadata("id=dogfood.backend-conformance", "timeout=1800", "host=linux-x86_64", "probe=gpu-adapter-any", "resource=dotnet-output,gpu,acacia-cli-bin", "kind=libtest", "needs=dotnet", "packages=acacia-rendering")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
dogfood-backend-conformance:
    cargo test --locked -p acacia-cli --no-default-features --features acacia-rendering --test backend_conformance -- --ignored --nocapture --test-threads=1
