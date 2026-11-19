# Stands for a cargo test build: leaves the test executables named after $1
# in the deps folder, beside a dependency every build shares, a bin uplifted
# out of it, and what it builds in the folder of its build folder group.
deps=$RUN_STEPS_STATE/target/debug/deps
mkdir -p "$deps" "$RUN_STEPS_STATE/target/folder"
touch "$deps/$1-0123" "$deps/$1-late" "$deps/libshared.rlib" "$RUN_STEPS_STATE/target/debug/$1" \
    "$RUN_STEPS_STATE/target/folder/$1"
