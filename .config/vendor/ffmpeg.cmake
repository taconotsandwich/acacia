function(acacia_ffmpeg_cmake name source scratch cmake)
    set(build "${scratch}/build-${name}")
    acacia_local_run("${scratch}" "Configure ${name}" "${cmake}" -S "${source}" -B "${build}" ${ARGN})
    acacia_local_run("${scratch}" "Build ${name}" "${cmake}" --build "${build}"
        --parallel "${ACACIA_LOCAL_BUILD_JOBS}")
    acacia_local_run("${scratch}" "Install ${name}" "DESTDIR=${scratch}/image"
        "${cmake}" --install "${build}")
endfunction()

# Copies the license files a source tree ships into licenses/<name>/.
function(acacia_ffmpeg_licenses licenses name source)
    foreach(file IN LISTS ARGN)
        if(NOT EXISTS "${source}/${file}")
            message(FATAL_ERROR "${name}: the source has no ${file}")
        endif()
        file(COPY "${source}/${file}" DESTINATION "${licenses}/${name}")
    endforeach()
endfunction()

function(acacia_local_ffmpeg version platform)
    acacia_local_pin(ffmpeg-source-sha256 ffmpeg_hash)
    acacia_local_pin(opus opus_version)
    acacia_local_pin(opus-source-sha256 opus_hash)
    acacia_local_pin(libvpx vpx_version)
    acacia_local_pin(libvpx-source-sha256 vpx_hash)
    acacia_local_pin(svt-av1 svt_version)
    acacia_local_pin(svt-av1-source-sha256 svt_hash)
    acacia_local_pin(libaom aom_version)
    acacia_local_pin(libaom-source-sha256 aom_hash)
    acacia_local_pin(cmake cmake_version)
    acacia_local_pin(pkgconf pkgconf_version)
    set(destination "${ACACIA_LOCAL_ROOT}/ffmpeg/${version}")
    if(platform MATCHES "^osx-")
        set(pkgconfig "${ACACIA_LOCAL_ROOT}/pkgconf/${pkgconf_version}/bin/pkg-config")
        set(cmake "${ACACIA_LOCAL_ROOT}/cmake/${cmake_version}/CMake.app/Contents/bin/cmake")
        set(cc /usr/bin/clang)
        set(cxx /usr/bin/clang++)
    else()
        set(pkgconfig /usr/bin/pkg-config)
        set(cmake "${ACACIA_LOCAL_ROOT}/cmake/${cmake_version}/bin/cmake")
        set(cc /usr/bin/cc)
        set(cxx /usr/bin/c++)
    endif()
    set(cmake_flags -G "Unix Makefiles" "-DCMAKE_MAKE_PROGRAM=/usr/bin/make"
        "-DCMAKE_C_COMPILER=${cc}" "-DCMAKE_CXX_COMPILER=${cxx}"
        "-DCMAKE_INSTALL_PREFIX=${destination}" -DCMAKE_INSTALL_LIBDIR=lib
        -DCMAKE_BUILD_TYPE=Release -DCMAKE_POSITION_INDEPENDENT_CODE=ON
        -DBUILD_SHARED_LIBS=OFF -DBUILD_TESTING=OFF)
    set(opus_flags ${cmake_flags} -DOPUS_BUILD_SHARED_LIBRARY=OFF -DOPUS_BUILD_TESTING=OFF
        -DOPUS_BUILD_PROGRAMS=OFF -DOPUS_INSTALL_PKG_CONFIG_MODULE=ON -DOPUS_DRED=OFF -DOPUS_OSCE=OFF)
    set(svt_flags ${cmake_flags} -DBUILD_APPS=OFF -DNATIVE=OFF)
    set(aom_flags ${cmake_flags} -DCONFIG_AV1_ENCODER=0 -DCONFIG_AV1_DECODER=1 -DCONFIG_PIC=1
        -DENABLE_APPS=OFF -DENABLE_DOCS=OFF -DENABLE_TESTS=OFF -DENABLE_TESTDATA=OFF
        -DENABLE_EXAMPLES=OFF -DENABLE_TOOLS=OFF)
    set(vpx_flags "--prefix=${destination}" --enable-vp9 --disable-vp8 --enable-static
        --disable-shared --enable-pic --disable-examples --disable-tools --disable-docs
        --disable-unit-tests --disable-webm-io)
    # The ffmpeg program and libraries carry a run path of their own, relative
    # to where they sit, so the prefix runs from wherever it is and an install
    # that ships the libraries beside the programs needs no rewriting. The
    # escaped dollars survive configure's eval of the flags; library.mak then
    # expands LDSOFLAGS twice (inside $(eval $(RULES)) and $(call ...)) while
    # the root Makefile expands LDEXEFLAGS once, so shared libraries need four
    # dollars in config.mak while executables need two.
    set(ffmpeg_flags "--prefix=${destination}" --enable-shared --disable-static --disable-doc
        --disable-ffplay --disable-autodetect --enable-zlib --enable-libopus --enable-libvpx
        --enable-libsvtav1 --enable-libaom --disable-encoder=libaom_av1
        "--pkg-config=${pkgconfig}" --pkg-config-flags=--static "--cc=${cc}" "--cxx=${cxx}")
    if(platform MATCHES "^osx-")
        list(APPEND vpx_flags --disable-x86-asm)
        list(APPEND ffmpeg_flags --enable-videotoolbox --enable-audiotoolbox --disable-x86asm
            "--install-name-dir=${destination}/lib")
        if(platform STREQUAL "osx-arm64")
            list(APPEND vpx_flags --target=arm64-darwin25-gcc)
        else()
            list(APPEND vpx_flags --target=x86_64-darwin25-gcc)
            list(APPEND svt_flags -DCOMPILE_C_ONLY=ON)
            list(APPEND aom_flags -DAOM_TARGET_CPU=generic)
        endif()
    else()
        list(APPEND ffmpeg_flags --enable-pic "--extra-ldsoflags=-Wl,--enable-new-dtags,-rpath,'\\$\\$\\$\\$ORIGIN'"
            "--extra-ldexeflags=-Wl,--enable-new-dtags,-rpath,'\\$\\$ORIGIN/../lib'")
        if(platform STREQUAL "linux-arm64")
            list(APPEND vpx_flags --target=arm64-linux-gcc)
        else()
            list(APPEND vpx_flags --target=x86_64-linux-gcc)
        endif()
    endif()
    set(receipt "ffmpeg ${version}\n${platform}\nffmpeg ${version} SHA256=${ffmpeg_hash}\n")
    string(APPEND receipt "opus ${opus_version} SHA256=${opus_hash}\nlibvpx ${vpx_version} SHA256=${vpx_hash}\n")
    string(APPEND receipt "svt-av1 ${svt_version} SHA256=${svt_hash}\nlibaom ${aom_version} SHA256=${aom_hash}\n")
    string(APPEND receipt "bundle-sources=share/licenses\n")
    string(JOIN "\n" compiler ${ACACIA_LOCAL_COMPILER_ENV})
    string(APPEND receipt "${compiler}\ncmake=${cmake}\nconfigure-environment=FPATH= INFOPATH=\n")
    foreach(name opus svt aom vpx ffmpeg)
        string(JOIN " " flags ${${name}_flags})
        string(APPEND receipt "${name}-configure=${flags}\n")
    endforeach()
    acacia_local_ready(ffmpeg "${version}" "${receipt}" bin/ffmpeg ready -hide_banner -version)
    if(ready)
        return()
    endif()
    if(platform MATCHES "^osx-")
        acacia_local_pkgconf("${pkgconf_version}" "${platform}")
    endif()
    if(platform STREQUAL "linux-x64")
        acacia_local_pin(nasm nasm_version)
        acacia_local_nasm("${nasm_version}" "${platform}")
    endif()
    acacia_local_build_begin(ffmpeg scratch)
    set(prepared "${scratch}/image${destination}")
    set(licenses "${prepared}/share/licenses")
    set(ACACIA_LOCAL_KEEP_ARCHIVE "${licenses}/ffmpeg-${version}.tar.xz")
    acacia_local_archive(ffmpeg "${version}" "${platform}"
        "https://ffmpeg.org/releases/ffmpeg-${version}.tar.xz" SHA256 "${ffmpeg_hash}"
        "ffmpeg-${version}" "" "${scratch}/ffmpeg" ffmpeg_source)
    set(ACACIA_LOCAL_KEEP_ARCHIVE "${licenses}/opus-${opus_version}.tar.gz")
    acacia_local_archive(opus "${opus_version}" "${platform}"
        "https://downloads.xiph.org/releases/opus/opus-${opus_version}.tar.gz" SHA256 "${opus_hash}"
        "opus-${opus_version}" "" "${scratch}/opus" opus_source)
    set(ACACIA_LOCAL_KEEP_ARCHIVE "${licenses}/libvpx-${vpx_version}.tar.gz")
    acacia_local_archive(libvpx "${vpx_version}" "${platform}"
        "https://github.com/webmproject/libvpx/archive/refs/tags/v${vpx_version}.tar.gz" SHA256 "${vpx_hash}"
        "libvpx-${vpx_version}" "" "${scratch}/libvpx" vpx_source)
    set(ACACIA_LOCAL_KEEP_ARCHIVE "${licenses}/SVT-AV1-${svt_version}.tar.gz")
    acacia_local_archive(svt-av1 "${svt_version}" "${platform}"
        "https://github.com/AOMediaCodec/SVT-AV1/archive/refs/tags/v${svt_version}.tar.gz" SHA256 "${svt_hash}"
        "SVT-AV1-${svt_version}" "" "${scratch}/svt-av1" svt_source)
    set(ACACIA_LOCAL_KEEP_ARCHIVE "${licenses}/libaom-${aom_version}.tar.gz")
    acacia_local_archive(libaom "${aom_version}" "${platform}"
        "https://storage.googleapis.com/aom-releases/libaom-${aom_version}.tar.gz" SHA256 "${aom_hash}"
        "libaom-${aom_version}" "" "${scratch}/libaom" aom_source)
    unset(ACACIA_LOCAL_KEEP_ARCHIVE)

    acacia_ffmpeg_cmake(opus "${opus_source}" "${scratch}" "${cmake}" ${opus_flags})
    set(vpx_build "${scratch}/build-libvpx")
    file(MAKE_DIRECTORY "${vpx_build}")
    acacia_local_run("${vpx_build}" "Configure libvpx" /bin/sh "${vpx_source}/configure" ${vpx_flags})
    acacia_local_run("${vpx_build}" "Build libvpx" /usr/bin/make "-j${ACACIA_LOCAL_BUILD_JOBS}")
    acacia_local_run("${vpx_build}" "Install libvpx" /usr/bin/make
        "-j${ACACIA_LOCAL_BUILD_JOBS}" "DESTDIR=${scratch}/image" install)
    acacia_ffmpeg_cmake(svt-av1 "${svt_source}" "${scratch}" "${cmake}" ${svt_flags})
    acacia_ffmpeg_cmake(libaom "${aom_source}" "${scratch}" "${cmake}" ${aom_flags})

    set(ffmpeg_build "${scratch}/build-ffmpeg")
    file(MAKE_DIRECTORY "${ffmpeg_build}")
    acacia_local_run("${ffmpeg_build}" "Configure FFmpeg ${version}"
        "FPATH=" "INFOPATH="
        "PKG_CONFIG_PATH=${prepared}/lib/pkgconfig" "PKG_CONFIG_LIBDIR=${prepared}/lib/pkgconfig"
        "PKG_CONFIG_SYSROOT_DIR=${scratch}/image" /bin/sh "${ffmpeg_source}/configure" ${ffmpeg_flags})
    acacia_local_run("${ffmpeg_build}" "Build FFmpeg ${version}" /usr/bin/make "-j${ACACIA_LOCAL_BUILD_JOBS}")
    acacia_local_run("${ffmpeg_build}" "Install FFmpeg ${version}" /usr/bin/make
        "-j${ACACIA_LOCAL_BUILD_JOBS}" "DESTDIR=${scratch}/image" install)
    # pkgconf adds the build sysroot to private dependency flags. Installed
    # metadata must name the published prefix after the staging tree is gone.
    file(GLOB metadata "${prepared}/lib/pkgconfig/*.pc")
    foreach(path IN LISTS metadata)
        file(READ "${path}" contents)
        string(REPLACE "${scratch}/image" "" contents "${contents}")
        file(WRITE "${path}" "${contents}")
    endforeach()
    acacia_ffmpeg_licenses("${licenses}" ffmpeg "${ffmpeg_source}" COPYING.LGPLv2.1 LICENSE.md)
    acacia_ffmpeg_licenses("${licenses}" opus "${opus_source}" COPYING)
    acacia_ffmpeg_licenses("${licenses}" libvpx "${vpx_source}" LICENSE PATENTS)
    acacia_ffmpeg_licenses("${licenses}" svt-av1 "${svt_source}" LICENSE.md PATENTS.md)
    acacia_ffmpeg_licenses("${licenses}" libaom "${aom_source}" LICENSE PATENTS)
    set(sources "FFmpeg ${version} is built as shared libraries under the LGPL v2.1 or later,\n")
    string(APPEND sources "with these libraries built statically into them. The exact source archives,\n")
    string(APPEND sources "verified by SHA-256, are the files beside this one. The configure options\n")
    string(APPEND sources "below, with the build tools of the pinned compiler, rebuild the libraries.\n\n")
    foreach(entry
        "ffmpeg|ffmpeg-${version}.tar.xz|${ffmpeg_hash}|https://ffmpeg.org/releases/ffmpeg-${version}.tar.xz"
        "opus|opus-${opus_version}.tar.gz|${opus_hash}|https://downloads.xiph.org/releases/opus/opus-${opus_version}.tar.gz"
        "libvpx|libvpx-${vpx_version}.tar.gz|${vpx_hash}|https://github.com/webmproject/libvpx/archive/refs/tags/v${vpx_version}.tar.gz"
        "svt-av1|SVT-AV1-${svt_version}.tar.gz|${svt_hash}|https://github.com/AOMediaCodec/SVT-AV1/archive/refs/tags/v${svt_version}.tar.gz"
        "libaom|libaom-${aom_version}.tar.gz|${aom_hash}|https://storage.googleapis.com/aom-releases/libaom-${aom_version}.tar.gz")
        string(REPLACE "|" ";" parts "${entry}")
        list(GET parts 0 part_name)
        list(GET parts 1 part_file)
        list(GET parts 2 part_hash)
        list(GET parts 3 part_url)
        if(part_name STREQUAL "svt-av1")
            set(flags_name svt)
        elseif(part_name STREQUAL "libaom")
            set(flags_name aom)
        elseif(part_name STREQUAL "libvpx")
            set(flags_name vpx)
        else()
            set(flags_name "${part_name}")
        endif()
        string(JOIN " " flags ${${flags_name}_flags})
        string(REPLACE "${destination}" "<prefix>" flags "${flags}")
        string(REPLACE "${pkgconfig}" "pkg-config" flags "${flags}")
        string(APPEND sources "${part_name}\n  archive: ${part_file}\n  sha256: ${part_hash}\n")
        string(APPEND sources "  origin: ${part_url}\n  licenses: ${part_name}/\n  configure: ${flags}\n\n")
    endforeach()
    file(WRITE "${licenses}/SOURCES.txt" "${sources}")
    foreach(executable ffmpeg ffprobe)
        if(NOT EXISTS "${prepared}/bin/${executable}")
            message(FATAL_ERROR "FFmpeg ${version}: install produced no bin/${executable}")
        endif()
    endforeach()
    file(COPY_FILE "${ACACIA_LOCAL_BUILD_LOG}" "${prepared}/.acacia-build.log")
    acacia_local_publish(ffmpeg "${version}" "${prepared}" "${receipt}")
    execute_process(COMMAND "${destination}/bin/ffmpeg" -hide_banner -version
        RESULT_VARIABLE code OUTPUT_QUIET ERROR_QUIET)
    if(NOT code EQUAL 0)
        message(FATAL_ERROR "FFmpeg ${version}: installed program does not run (${code}); see ${scratch}")
    endif()
    file(REMOVE_RECURSE "${scratch}")
endfunction()
