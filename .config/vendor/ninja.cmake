# The QEMU build drives its compile with ninja. Upstream ships a Linux program
# per architecture; it is a build input, not a tool the recipes put on PATH.
function(acacia_local_ninja host)
    string(REGEX REPLACE "^.*-" "" arch "${host}")
    if(arch STREQUAL "arm64")
        set(archive ninja-linux-aarch64.zip)
    else()
        set(archive ninja-linux.zip)
    endif()
    acacia_local_pin(ninja version)
    acacia_local_pin("ninja-linux-${arch}-sha256" hash)
    acacia_local_install(ninja "${version}" "${host}"
        "https://github.com/ninja-build/ninja/releases/download/v${version}/${archive}"
        SHA256 "${hash}" . ninja)
endfunction()
