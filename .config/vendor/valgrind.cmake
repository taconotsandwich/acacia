function(acacia_local_valgrind version platform)
    acacia_local_pin(valgrind-source-sha256 hash)
    set(receipt "valgrind ${version}\n${platform}\nSHA256=${hash}\n")
    acacia_local_ready(valgrind "${version}" "${receipt}" include/valgrind/callgrind.h ready)
    if(ready)
        return()
    endif()
    set(staging "${ACACIA_LOCAL_ROOT}/.staging/valgrind")
    acacia_local_archive(valgrind "${version}" "${platform}"
        "https://sourceware.org/pub/valgrind/valgrind-${version}.tar.bz2"
        SHA256 "${hash}" "valgrind-${version}" "" "${staging}" source)
    set(prepared "${staging}/prepared")
    file(MAKE_DIRECTORY "${prepared}/include/valgrind")
    file(COPY "${source}/include/valgrind.h" "${source}/callgrind/callgrind.h"
        DESTINATION "${prepared}/include/valgrind")
    acacia_local_publish(valgrind "${version}" "${prepared}" "${receipt}")
    file(REMOVE_RECURSE "${staging}")
endfunction()
