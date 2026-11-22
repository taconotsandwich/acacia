# Builds what the consumers read
[private]
[metadata("id=deps.producer", "timeout=30", "host=any")]
producer:
    @echo producer >> "$RUN_STEPS_STATE/runs"

# Reads the producer's output
[private]
[group("deps")]
[metadata("id=deps.consumer", "timeout=30", "host=any")]
consumer: producer
    @echo "consumer $(pwd -P)" >> "$RUN_STEPS_STATE/runs"

# Reads it too
[private]
[group("deps")]
[metadata("id=deps.second", "timeout=30", "host=any")]
second: producer
    @echo second >> "$RUN_STEPS_STATE/runs"

# Needs nothing
[private]
[group("deps")]
[metadata("id=deps.other", "timeout=30", "host=any")]
other:
    @echo other >> "$RUN_STEPS_STATE/runs"
