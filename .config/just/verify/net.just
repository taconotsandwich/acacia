# network impairment conformance
[group("linux")]
[metadata("id=net.impairment", "timeout=1800", "host=linux-x86_64", "probe=linux-network-isolation", "resource=dotnet-output", "kind=libtest")]
[env("RUST_TEST_THREADS", "1")]
net-impairment:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-dev --test net_impairment net_impairment -- --ignored --exact --test-threads=1 --nocapture
