cmake_minimum_required(VERSION 3.24)

get_filename_component(ACACIA_ROOT "${CMAKE_CURRENT_LIST_DIR}/../.." ABSOLUTE)
if(NOT DEFINED ACACIA_VENDOR_ROOT)
    set(ACACIA_VENDOR_ROOT "${ACACIA_ROOT}/vendor")
endif()
include("${CMAKE_CURRENT_LIST_DIR}/native-source.cmake")

# Stable upstream tags, MIT licensed. Prepared sources retain upstream licenses.
acacia_native_source(acl
    REPOSITORY https://github.com/nfrechette/acl.git
    TAG v2.1.0
    REVISION 414689d5cff4286a7898487a46dc5e48005d38da
    HEADER acl/version.h
    PATCHES "${CMAKE_CURRENT_LIST_DIR}/patches/acl-clang.patch"
            "${CMAKE_CURRENT_LIST_DIR}/patches/acl-size-accounting.patch"
            "${CMAKE_CURRENT_LIST_DIR}/patches/acl-scalar-precision.patch")

acacia_native_source(rtm
    REPOSITORY https://github.com/nfrechette/rtm.git
    TAG v2.3.1
    REVISION 745bd25673d93b46941eda55e0993327dbc12b53
    HEADER rtm/version.h)

# Upstream publishes no releases. Pinned to the commit Godot ships. MIT licensed.
acacia_native_source(xatlas
    REPOSITORY https://github.com/jpcy/xatlas.git
    REVISION f700c7790aaa030e794b52ba7791a05c085faf0c
    SOURCE_DIR source/xatlas
    HEADER xatlas.h)

acacia_validate_native_sources()
