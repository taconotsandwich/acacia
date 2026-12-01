# The breadth steps, as JSON lines for run-steps.
[private, group("any"), group("any-dev-only-host"), group("dev-only-host"), group("host"), group("macos")]
[metadata("rows=breadth")]
rows-breadth:
    @cargo run --quiet -p acacia-dev-catalog --locked -- breadth

# The build group of each cargo test step, as JSON lines for run-steps.
[private, metadata("groups=build")]
build-groups:
    @cargo run --quiet -p acacia-dev-catalog --locked -- build-groups

# The feature-coverage steps, as JSON lines for run-steps.
[private, group("linux"), group("macos"), group("no-std"), group("windows")]
[metadata("rows=feature-coverage", "needs=cargo-hack")]
rows-feature-coverage:
    @cargo run --quiet -p acacia-dev-catalog --locked -- feature-coverage
