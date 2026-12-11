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

# The steps that check a change to the paths of a JSON array, one id per line, for run-steps --covering.
[private, metadata("covering=steps")]
covering-steps paths:
    @cargo run --quiet -p acacia-dev-catalog --locked -- covering {{ quote(paths) }}

# The engine profile for run-steps: resolved from a selector, or derived from the change.
[private, metadata("engine-profile=resolve")]
engine-profile selector="" covering="[]":
    @cargo run --quiet -p acacia-dev-catalog --locked -- engine-profile {{ quote(selector) }} {{ quote(covering) }}
