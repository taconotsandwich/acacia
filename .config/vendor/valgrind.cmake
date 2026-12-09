function(acacia_local_valgrind version platform)
    acacia_local_pin(valgrind-source-sha256 hash)
    # The receipt names the source alone, so the full Linux install and the
    # headers-only one share it; the file each readiness check requires tells
    # the two layouts apart, and a check for the headers accepts either.
    set(receipt "valgrind ${version}\n${platform}\nSHA256=${hash}\n")
    if(platform MATCHES "^linux-")
        acacia_local_ready(valgrind "${version}" "${receipt}" bin/valgrind ready --version)
        if(ready)
            return()
        endif()
        set(destination "${ACACIA_LOCAL_ROOT}/valgrind/${version}")
        acacia_local_build_begin(valgrind scratch)
        acacia_local_archive(valgrind "${version}" "${platform}"
            "https://sourceware.org/pub/valgrind/valgrind-${version}.tar.bz2"
            SHA256 "${hash}" "valgrind-${version}" "" "${scratch}/archive" source)
        set(build "${scratch}/build")
        file(MAKE_DIRECTORY "${build}")
        acacia_local_run("${build}" "Configure valgrind ${version}"
            /bin/sh "${source}/configure" "--prefix=${destination}")
        acacia_local_run("${build}" "Build valgrind ${version}"
            /usr/bin/make "-j${ACACIA_LOCAL_BUILD_JOBS}")
        acacia_local_run("${build}" "Install valgrind ${version}"
            /usr/bin/make "-j${ACACIA_LOCAL_BUILD_JOBS}" "DESTDIR=${scratch}/image" install)
        set(prepared "${scratch}/image${destination}")
        foreach(item bin/valgrind include/valgrind/valgrind.h include/valgrind/callgrind.h)
            if(NOT EXISTS "${prepared}/${item}")
                message(FATAL_ERROR "valgrind ${version}: install produced no ${item}; see ${ACACIA_LOCAL_BUILD_LOG}")
            endif()
        endforeach()
        execute_process(COMMAND "${CMAKE_COMMAND}" -E env
            "VALGRIND_LIB=${prepared}/libexec/valgrind" "${prepared}/bin/valgrind" --version
            RESULT_VARIABLE code OUTPUT_QUIET ERROR_QUIET)
        if(NOT code EQUAL 0)
            message(FATAL_ERROR "valgrind ${version}: built program does not run (${code}); see ${ACACIA_LOCAL_BUILD_LOG}")
        endif()
        file(COPY_FILE "${ACACIA_LOCAL_BUILD_LOG}" "${prepared}/.acacia-build.log")
        acacia_local_publish(valgrind "${version}" "${prepared}" "${receipt}")
        execute_process(COMMAND "${destination}/bin/valgrind" --version
            RESULT_VARIABLE code OUTPUT_QUIET ERROR_QUIET)
        if(NOT code EQUAL 0)
            message(FATAL_ERROR "valgrind ${version}: installed program does not run (${code}); see ${destination}/.acacia-build.log")
        endif()
        file(REMOVE_RECURSE "${scratch}")
    else()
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
    endif()
endfunction()
