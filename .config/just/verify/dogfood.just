# backend client/server conformance
[group("network-extended"), group("dogfood"), group("linux")]
[metadata("id=dogfood.backend-conformance", "timeout=1800", "host=linux-x86_64", "resource=dotnet-output,acacia-cli-bin", "kind=libtest")]
[env("RUST_TEST_THREADS", "1")]
dogfood-backend-conformance:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-cli --test backend_conformance backend_conformance -- --ignored --exact --test-threads=1 --nocapture
