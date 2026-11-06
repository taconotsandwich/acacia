# The breadth steps, as JSON lines for run-steps.
[group("host")]
[metadata("rows=breadth")]
rows-breadth:
    @cargo run --quiet -p acacia-dev-catalog -- breadth

# The feature-coverage steps, as JSON lines for run-steps.
[group("host"), group("windows")]
[metadata("rows=feature-coverage")]
rows-feature-coverage:
    @cargo run --quiet -p acacia-dev-catalog -- feature-coverage
