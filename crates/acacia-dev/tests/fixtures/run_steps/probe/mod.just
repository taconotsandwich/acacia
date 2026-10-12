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
