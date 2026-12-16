# Naming and twin-check verifier steps: the C# naming and twin analyzers, their
# unit tests, the Rust naming policy and the freshness of the Rust public API
# list. Severities of the ACAAPI rules are in
# `.config/acacia-naming-lint.globalconfig`.

# C# naming, layout, obsolete and Rust/C# twin checks
[private, group("quality")]
[metadata("id=quality.dotnet-naming-lint", "timeout=600", "host=any-dev-only-host", "resource=dotnet-output", "needs=dotnet")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
quality-dotnet-naming-lint:
    just lint dotnet-naming

# C# analyzer unit tests
[private, group("fast")]
[metadata("id=fast.dotnet-analyzer-tests", "timeout=300", "host=any-dev-only-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
fast-dotnet-analyzer-tests:
    dotnet test dotnet/Acacia/Analyzers/Tests/Acacia.Analyzers.Tests.csproj --nologo -p:VSTestNoBuild=false -p:VSTestTestCaseFilter= --logger 'console;verbosity=detailed'

# Rust acronym, C ABI, dimension, deprecation and error variant checks
[private, group("quality")]
[metadata("id=quality.rust-naming-lint", "timeout=300", "host=any-dev-only-host")]
quality-rust-naming-lint:
    cargo run --locked -p acacia-dev-policy --bin naming-policy -- check

# Checked-in Rust public API list freshness against cargo-public-api
[private, group("quality")]
[metadata("id=quality.rust-twin-list", "timeout=900", "host=dev-only-host")]
quality-rust-twin-list:
    cargo run --locked --quiet -p acacia-dev-policy --bin naming-policy -- rust-public-api --check
