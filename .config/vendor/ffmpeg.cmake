function(acacia_ffmpeg_cmake name source scratch cmake)
    set(build "${scratch}/build-${name}")
    acacia_local_run("${scratch}" "Configure ${name}" "${cmake}" -S "${source}" -B "${build}" ${ARGN})
    acacia_local_run("${scratch}" "Build ${name}" "${cmake}" --build "${build}"
        --parallel "${ACACIA_LOCAL_BUILD_JOBS}")
    acacia_local_run("${scratch}" "Install ${name}" "DESTDIR=${scratch}/image"
        "${cmake}" --install "${build}")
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
    set(cmake "${ACACIA_LOCAL_ROOT}/cmake/${cmake_version}/CMake.app/Contents/bin/cmake")
    set(pkgconfig "${ACACIA_LOCAL_ROOT}/pkgconf/${pkgconf_version}/bin/pkg-config")
    set(cmake_flags -G "Unix Makefiles" "-DCMAKE_MAKE_PROGRAM=/usr/bin/make"
        "-DCMAKE_C_COMPILER=/usr/bin/clang" "-DCMAKE_CXX_COMPILER=/usr/bin/clang++"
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
        --disable-unit-tests --disable-webm-io --disable-x86-asm)
    if(platform STREQUAL "osx-arm64")
        list(APPEND vpx_flags --target=arm64-darwin25-gcc)
    else()
        list(APPEND vpx_flags --target=x86_64-darwin25-gcc)
        list(APPEND svt_flags -DCOMPILE_C_ONLY=ON)
        list(APPEND aom_flags -DAOM_TARGET_CPU=generic)
    endif()
    set(ffmpeg_flags "--prefix=${destination}" --enable-shared --disable-static --disable-doc
        --disable-ffplay --disable-autodetect --enable-videotoolbox --enable-audiotoolbox
        --enable-zlib --enable-libopus --enable-libvpx --enable-libsvtav1 --enable-libaom
        --disable-encoder=libaom_av1 --disable-x86asm "--pkg-config=${pkgconfig}"
        --pkg-config-flags=--static "--install-name-dir=${destination}/lib"
        --cc=/usr/bin/clang --cxx=/usr/bin/clang++)
    set(receipt "ffmpeg ${version}\n${platform}\nffmpeg ${version} SHA256=${ffmpeg_hash}\n")
    string(APPEND receipt "opus ${opus_version} SHA256=${opus_hash}\nlibvpx ${vpx_version} SHA256=${vpx_hash}\n")
    string(APPEND receipt "svt-av1 ${svt_version} SHA256=${svt_hash}\nlibaom ${aom_version} SHA256=${aom_hash}\n")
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
    acacia_local_pkgconf("${pkgconf_version}" "${platform}")
    acacia_local_build_begin(ffmpeg scratch)
    set(prepared "${scratch}/image${destination}")
    acacia_local_archive(ffmpeg "${version}" "${platform}"
        "https://ffmpeg.org/releases/ffmpeg-${version}.tar.xz" SHA256 "${ffmpeg_hash}"
        "ffmpeg-${version}" "" "${scratch}/ffmpeg" ffmpeg_source)
    acacia_local_archive(opus "${opus_version}" "${platform}"
        "https://downloads.xiph.org/releases/opus/opus-${opus_version}.tar.gz" SHA256 "${opus_hash}"
        "opus-${opus_version}" "" "${scratch}/opus" opus_source)
    acacia_local_archive(libvpx "${vpx_version}" "${platform}"
        "https://github.com/webmproject/libvpx/archive/refs/tags/v${vpx_version}.tar.gz" SHA256 "${vpx_hash}"
        "libvpx-${vpx_version}" "" "${scratch}/libvpx" vpx_source)
    acacia_local_archive(svt-av1 "${svt_version}" "${platform}"
        "https://github.com/AOMediaCodec/SVT-AV1/archive/refs/tags/v${svt_version}.tar.gz" SHA256 "${svt_hash}"
        "SVT-AV1-${svt_version}" "" "${scratch}/svt-av1" svt_source)
    acacia_local_archive(libaom "${aom_version}" "${platform}"
        "https://storage.googleapis.com/aom-releases/libaom-${aom_version}.tar.gz" SHA256 "${aom_hash}"
        "libaom-${aom_version}" "" "${scratch}/libaom" aom_source)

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
