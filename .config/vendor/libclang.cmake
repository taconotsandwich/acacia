# bindgen loads libclang, and local-env names lib/clang/<major> to it as the
# resource folder that holds the builtin headers. Only the library and those
# headers are unpacked from the LLVM release, so none of its programs can
# shadow a host or rustup tool.
function(acacia_local_libclang version platform)
    acacia_local_pin("libclang-${platform}-sha256" hash)
    string(REGEX MATCH "^[0-9]+" major "${version}")
    if(platform STREQUAL "linux-arm64")
        set(archive "LLVM-${version}-Linux-ARM64")
    else()
        set(archive "LLVM-${version}-Linux-X64")
    endif()
    set(entries lib/libclang.so* "lib/clang/${major}/include")
    string(JOIN " " selected ${entries})
    set(receipt "libclang ${version}\n${platform}\nSHA256=${hash}\nentries=${selected}\n")
    acacia_local_ready(libclang "${version}" "${receipt}" lib/libclang.so ready)
    if(ready)
        return()
    endif()
    set(staging "${ACACIA_LOCAL_ROOT}/.staging/libclang")
    acacia_local_archive(libclang "${version}" "${platform}"
        "https://github.com/llvm/llvm-project/releases/download/llvmorg-${version}/${archive}.tar.xz"
        SHA256 "${hash}" "${archive}" "" "${staging}" source ${entries})
    if(NOT EXISTS "${source}/lib/libclang.so")
        file(REMOVE_RECURSE "${staging}")
        message(FATAL_ERROR "libclang ${version}: ${archive}.tar.xz holds no lib/libclang.so")
    endif()
    acacia_local_publish(libclang "${version}" "${source}" "${receipt}")
    file(REMOVE_RECURSE "${staging}")
endfunction()
