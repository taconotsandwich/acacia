# backend client/server conformance
[group("dogfood"), group("linux")]
[metadata("id=dogfood.backend-conformance", "timeout=1800", "host=linux-x86_64", "resource=dotnet-output", "kind=libtest")]
[env("RUST_TEST_THREADS", "1")]
dogfood-backend-conformance:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-dev --test backend_conformance backend_conformance -- --ignored --exact --test-threads=1 --nocapture
