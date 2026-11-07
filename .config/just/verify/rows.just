# The breadth steps, as JSON lines for run-steps.
[group("any"), group("host"), group("macos")]
[metadata("rows=breadth")]
rows-breadth:
    @cargo run --quiet -p acacia-dev-catalog -- breadth

# The feature-coverage steps, as JSON lines for run-steps.
[group("linux"), group("macos"), group("no-std"), group("windows")]
[metadata("rows=feature-coverage")]
rows-feature-coverage:
    @cargo run --quiet -p acacia-dev-catalog -- feature-coverage
