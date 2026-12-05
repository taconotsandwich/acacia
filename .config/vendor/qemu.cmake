# The aarch64 boot checks run on qemu-system-aarch64. Upstream ships no Linux
# program, so the pinned source builds with the host compiler and the pinned
# ninja into bin/qemu-system-aarch64. The source archive bundles meson but not
# dtc or the wheel package its configure checks for, so the pinned dtc source
# becomes subprojects/dtc, built as QEMU's libfdt, and the pinned wheel file
# joins python/wheels; configure then needs no download. glib and pixman come
# from the host's devel files or from the machine's sysroot, found the way the
# cargo builds find them.
function(acacia_local_qemu version platform)
    acacia_local_pin(qemu-source-sha256 hash)
    acacia_local_pin(ninja ninja_version)
    acacia_local_pin(dtc dtc_version)
    acacia_local_pin(dtc-source-sha256 dtc_hash)
    acacia_local_pin(wheel wheel_version)
    acacia_local_pin(wheel-py3-none-any-sha256 wheel_hash)
    set(destination "${ACACIA_LOCAL_ROOT}/qemu/${version}")
    set(ninja "${ACACIA_LOCAL_ROOT}/ninja/${ninja_version}/ninja")
    set(flags "--prefix=${destination}" --target-list=aarch64-softmmu --enable-fdt=internal
        --disable-docs --disable-tools --disable-guest-agent --disable-download --disable-werror)
    string(JOIN " " configure ${flags})
    string(JOIN "\n" compiler ${ACACIA_LOCAL_COMPILER_ENV})
    set(receipt "qemu ${version}\n${platform}\nSHA256=${hash}\nninja ${ninja_version}\ndtc ${dtc_version} SHA256=${dtc_hash}\nwheel ${wheel_version} SHA256=${wheel_hash}\n${compiler}\nconfigure=${configure}\n")
    acacia_local_ready(qemu "${version}" "${receipt}" bin/qemu-system-aarch64 ready --version)
    if(ready)
        return()
    endif()
    acacia_local_ninja("${platform}")
    acacia_local_build_begin(qemu scratch)
    acacia_local_archive(qemu "${version}" "${platform}"
        "https://download.qemu.org/qemu-${version}.tar.xz"
        SHA256 "${hash}" "qemu-${version}" "" "${scratch}/archive" source)
    acacia_local_archive(dtc "${dtc_version}" "${platform}"
        "https://www.kernel.org/pub/software/utils/dtc/dtc-${dtc_version}.tar.xz"
        SHA256 "${dtc_hash}" "dtc-${dtc_version}" "" "${scratch}/dtc-archive" dtc_source)
    file(RENAME "${dtc_source}" "${source}/subprojects/dtc")
    set(wheel_file "wheel-${wheel_version}-py3-none-any.whl")
    acacia_local_archive(wheel "${wheel_version}" "${platform}"
        "https://files.pythonhosted.org/packages/87/22/b76d483683216dde3d67cba61fb2444be8d5be289bf628c13fc0fd90e5f9/${wheel_file}"
        SHA256 "${wheel_hash}" - "${wheel_file}" "${scratch}/wheel-archive" wheel_source)
    file(COPY "${wheel_source}/${wheel_file}" DESTINATION "${source}/python/wheels")
    set(build "${scratch}/build")
    file(MAKE_DIRECTORY "${build}")
    set(pkg_config "${ACACIA_ROOT}/.config/cargo/pkg-config")
    acacia_local_run("${build}" "Configure qemu ${version}"
        "PKG_CONFIG=${pkg_config}" /bin/sh "${source}/configure" ${flags} "--ninja=${ninja}")
    acacia_local_run("${build}" "Build qemu ${version}" "${ninja}" -j "${ACACIA_LOCAL_BUILD_JOBS}")
    acacia_local_run("${build}" "Install qemu ${version}"
        "DESTDIR=${scratch}/image" "${ninja}" install)
    set(prepared "${scratch}/image${destination}")
    if(NOT EXISTS "${prepared}/bin/qemu-system-aarch64")
        message(FATAL_ERROR "qemu ${version}: install produced no bin/qemu-system-aarch64; see ${ACACIA_LOCAL_BUILD_LOG}")
    endif()
    execute_process(COMMAND "${prepared}/bin/qemu-system-aarch64" --version
        RESULT_VARIABLE code OUTPUT_QUIET ERROR_QUIET)
    if(NOT code EQUAL 0)
        message(FATAL_ERROR "qemu ${version}: built program does not run (${code}); see ${ACACIA_LOCAL_BUILD_LOG}")
    endif()
    file(COPY_FILE "${ACACIA_LOCAL_BUILD_LOG}" "${prepared}/.acacia-build.log")
    acacia_local_publish(qemu "${version}" "${prepared}" "${receipt}")
    file(REMOVE_RECURSE "${scratch}")
endfunction()
