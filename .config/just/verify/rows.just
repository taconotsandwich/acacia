# The breadth steps, as JSON lines for run-steps.
[group("mac"), group("all")]
[metadata("rows=breadth")]
rows-breadth:
    @cargo run --quiet -p acacia-dev -- rows breadth

# The feature-coverage steps, as JSON lines for run-steps.
[group("all")]
[metadata("rows=feature-coverage")]
rows-feature-coverage:
    @cargo run --quiet -p acacia-dev -- rows feature-coverage
