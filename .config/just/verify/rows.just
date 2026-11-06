# The breadth steps, as JSON lines for run-steps.
[group("macos")]
[metadata("rows=breadth")]
rows-breadth:
    @cargo run --quiet -p acacia-dev-catalog -- breadth

# The feature-coverage steps, as JSON lines for run-steps.
[group("any"), group("linux"), group("macos"), group("windows")]
[metadata("rows=feature-coverage")]
rows-feature-coverage:
    @cargo run --quiet -p acacia-dev-catalog -- feature-coverage
