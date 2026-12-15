# Naming and twin-check verifier steps. Import this file from mod.just and set
# ACAAPI* severities to `error` in `.config/acacia-naming-lint.globalconfig`
# when turning the gates on.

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

# Rust C ABI spelling, 2D/3D crate/module names and #[deprecated] ban
[private, group("quality")]
[metadata("id=quality.rust-naming-lint", "timeout=300", "host=any-dev-only-host")]
quality-rust-naming-lint:
    cargo run --locked -p acacia-dev-policy --bin naming-policy -- check

# Checked-in Rust public API list freshness against cargo-public-api
[private, group("quality")]
[metadata("id=quality.rust-twin-list", "timeout=900", "host=dev-only-host")]
quality-rust-twin-list:
    just lint twin-list
