# cc-rs compiles C and C++ for wasm32 with clang and clang++. Only those
# drivers and the builtin headers are unpacked from the libclang-pinned LLVM
# release, so bin/ holds no other program to shadow a host or rustup tool.
function(acacia_local_clang version platform)
    acacia_local_pin("libclang-${platform}-sha256" hash)
    string(REGEX MATCH "^[0-9]+" major "${version}")
    if(platform STREQUAL "linux-arm64")
        set(archive "LLVM-${version}-Linux-ARM64")
    else()
        set(archive "LLVM-${version}-Linux-X64")
    endif()
    set(entries bin/clang bin/clang++ "bin/clang-${major}" "lib/clang/${major}/include")
    string(JOIN " " selected ${entries})
    set(receipt "clang ${version}\n${platform}\nSHA256=${hash}\nentries=${selected}\n")
    acacia_local_ready(clang "${version}" "${receipt}" bin/clang ready)
    if(ready)
        return()
    endif()
    set(staging "${ACACIA_LOCAL_ROOT}/.staging/clang")
    acacia_local_archive(clang "${version}" "${platform}"
        "https://github.com/llvm/llvm-project/releases/download/llvmorg-${version}/${archive}.tar.xz"
        SHA256 "${hash}" "${archive}" "" "${staging}" source ${entries})
    if(NOT EXISTS "${source}/bin/clang" OR NOT EXISTS "${source}/bin/clang++")
        file(REMOVE_RECURSE "${staging}")
        message(FATAL_ERROR "clang ${version}: ${archive}.tar.xz holds no bin/clang or bin/clang++")
    endif()
    acacia_local_publish(clang "${version}" "${source}" "${receipt}")
    file(REMOVE_RECURSE "${staging}")
endfunction()
