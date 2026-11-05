# Always ready
ready:

# Reports the missing widget
missing:
    @echo "no widget attached"
    @exit 77

# Fails outright
broken:
    @echo "widget driver crashed"
    @exit 3

# Ready, and counts its runs
counted:
    @echo run >>"$RUN_STEPS_STATE/counted"
    @echo "widget found"

# Unavailable, and counts its runs
absent:
    @echo run >>"$RUN_STEPS_STATE/absent"
    @echo "no gadget attached"
    @exit 77

# Ready, and names the fake GPU adapter it found
adapter:
    @echo "gpu adapter: 'Fake GPU' on fake, driver fake 1.2.3: Fake LLVM 9.9, class Cpu" >&2

# Stands for `cargo run` of a ready probe that prints nothing, after cargo
# waited for the lock lock.holder holds
cargo:
    #!/bin/sh
    echo "    Blocking waiting for file lock on build directory" >&2
    touch "$RUN_STEPS_STATE/blocked"
    until [ -e "$RUN_STEPS_STATE/released" ]; do sleep 0.1; done
    echo "   Compiling acacia-dev-probe v0.1.0" >&2
    echo "    Finished \`dev\` profile [unoptimized + debuginfo] target(s) in 14.02s" >&2
    echo "     Running \`target/debug/acacia-dev-probe cargo\`" >&2
