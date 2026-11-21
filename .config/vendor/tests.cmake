cmake_minimum_required(VERSION 3.24)

if(NOT DEFINED TEST_ROOT)
    message(FATAL_ERROR "Pass -DTEST_ROOT=<temporary-directory>")
endif()
include("${CMAKE_CURRENT_LIST_DIR}/native-source.cmake")
find_program(GIT_EXECUTABLE git REQUIRED)

# A Windows Git installation commonly defaults to CRLF, including archives
# exported from the bare cache. Setup must keep the pinned patch inputs LF.
if(NOT DEFINED CHILD AND NOT DEFINED COMMIT_CHILD)
    file(MAKE_DIRECTORY "${TEST_ROOT}")
    set(archive_config "${TEST_ROOT}/archive.gitconfig")
    file(WRITE "${archive_config}" "[core]\n\tautocrlf = true\n\teol = crlf\n")
    set(ENV{GIT_CONFIG_GLOBAL} "${archive_config}")
endif()

if(DEFINED NATIVE_CASE OR DEFINED COMMIT_CHILD)
    include("${CMAKE_CURRENT_LIST_DIR}/commit-tests.cmake")
    return()
endif()

if(DEFINED CHILD)
    if(NOT DEFINED ACACIA_VENDOR_ROOT)
        set(ACACIA_VENDOR_ROOT "${TEST_ROOT}/vendor")
    endif()
    acacia_native_source(fixture
        REPOSITORY "file://${TEST_ROOT}/upstream"
        TAG "${PIN_TAG}"
        REVISION "${PIN_REVISION}"
        HEADER fixture/value.h
        PATCHES "${TEST_ROOT}/fix.patch")
    return()
endif()

if(EXISTS "${TEST_ROOT}")
    file(GLOB contents "${TEST_ROOT}/*")
    list(REMOVE_ITEM contents "${TEST_ROOT}/archive.gitconfig")
    if(contents)
        message(FATAL_ERROR "Tests need an empty temporary directory: ${TEST_ROOT}")
    endif()
endif()
set(upstream "${TEST_ROOT}/upstream")
file(MAKE_DIRECTORY "${upstream}/includes/fixture" "${upstream}/tools")
file(WRITE "${upstream}/includes/fixture/value.h" "before\n")
file(WRITE "${upstream}/LICENSE" "test fixture license\n")
file(WRITE "${upstream}/tools/not-needed" "not a build input\n")

function(fixture_git)
    execute_process(COMMAND "${GIT_EXECUTABLE}" -C "${upstream}"
        -c user.name=Fixture -c user.email=fixture@example.invalid
        -c commit.gpgsign=false -c tag.gpgsign=false ${ARGN}
        RESULT_VARIABLE result OUTPUT_VARIABLE output ERROR_VARIABLE error
        OUTPUT_STRIP_TRAILING_WHITESPACE)
    if(NOT result EQUAL 0)
        message(FATAL_ERROR "Fixture Git command failed: ${error}")
    endif()
    set(git_output "${output}" PARENT_SCOPE)
endfunction()

fixture_git(init --quiet)
fixture_git(add .)
fixture_git(commit --quiet -m "First release")
fixture_git(rev-parse HEAD)
set(first_revision "${git_output}")
fixture_git(tag -a v1.0.0 -m "Annotated release")
file(WRITE "${upstream}/includes/fixture/value.h" "latest\n")
fixture_git(add .)
fixture_git(commit --quiet -m "Newer release")
fixture_git(rev-parse HEAD)
set(second_revision "${git_output}")
fixture_git(tag v1.1.0)

file(CONFIGURE OUTPUT "${TEST_ROOT}/fix.patch" CONTENT
    "--- a/includes/fixture/value.h\n+++ b/includes/fixture/value.h\n@@ -1 +1 @@\n-before\n+after\n" NEWLINE_STYLE UNIX)

function(run_case expected)
    execute_process(COMMAND "${CMAKE_COMMAND}" "-DTEST_ROOT=${TEST_ROOT}"
        -DCHILD=ON -DPIN_TAG=v1.0.0 "-DPIN_REVISION=${first_revision}" ${ARGN}
        -P "${CMAKE_CURRENT_LIST_FILE}"
        RESULT_VARIABLE result OUTPUT_VARIABLE output ERROR_VARIABLE error)
    string(REGEX REPLACE "[ \t\r\n]+" " " diagnostic "${output}${error}")
    if(expected STREQUAL "pass")
        if(NOT result EQUAL 0)
            message(FATAL_ERROR "Unexpected setup failure: ${output}${error}")
        endif()
    elseif(result EQUAL 0 OR NOT diagnostic MATCHES "${expected}")
        message(FATAL_ERROR "Expected '${expected}', received: ${output}${error}")
    endif()
endfunction()

# A build-time check must neither fetch nor create a vendor directory.
run_case("source missing or stale" -DACACIA_VENDOR_CHECK_ONLY=ON)
if(EXISTS "${TEST_ROOT}/vendor")
    message(FATAL_ERROR "Check-only mode wrote to the filesystem")
endif()
run_case("tag unavailable in offline mode" -DACACIA_VENDOR_OFFLINE=ON)

# Fetch the annotated release tag, not the newer upstream HEAD.
run_case(pass)
file(READ "${TEST_ROOT}/vendor/fixture/includes/fixture/value.h" value)
if(NOT value STREQUAL "after\n" OR EXISTS "${TEST_ROOT}/vendor/fixture/tools")
    message(FATAL_ERROR "Setup did not prepare only the pinned release inputs")
endif()

# A prepared tree inside a checkout must apply patches relative to its export,
# without letting git apply discover that checkout and silently skip them.
set(outer "${TEST_ROOT}/containing-checkout")
execute_process(COMMAND "${GIT_EXECUTABLE}" init --quiet "${outer}"
    COMMAND_ERROR_IS_FATAL ANY)
file(MAKE_DIRECTORY "${outer}/includes/fixture")
file(WRITE "${outer}/includes/fixture/value.h" "outside\n")
run_case(pass "-DACACIA_VENDOR_ROOT=${outer}/vendor")
file(READ "${outer}/vendor/fixture/includes/fixture/value.h" nested_value)
file(READ "${outer}/includes/fixture/value.h" outside_value)
if(NOT nested_value STREQUAL "after\n" OR NOT outside_value STREQUAL "outside\n")
    message(FATAL_ERROR "Containing checkout changed patch scope")
endif()
file(RELATIVE_PATH relative_root "${CMAKE_CURRENT_SOURCE_DIR}" "${outer}/relative-vendor")
run_case(pass "-DACACIA_VENDOR_ROOT=${relative_root}")
file(READ "${outer}/relative-vendor/fixture/includes/fixture/value.h" nested_value)
if(NOT nested_value STREQUAL "after\n")
    message(FATAL_ERROR "Relative vendor root changed patch scope")
endif()
file(READ "${TEST_ROOT}/vendor/fixture/LICENSE" license)
if(NOT license STREQUAL "test fixture license\n")
    message(FATAL_ERROR "Upstream license was not retained")
endif()
set(cache "${TEST_ROOT}/vendor/.repos/fixture.git")
execute_process(COMMAND "${GIT_EXECUTABLE}" --git-dir "${cache}" rev-list --count --all
    OUTPUT_VARIABLE count OUTPUT_STRIP_TRAILING_WHITESPACE COMMAND_ERROR_IS_FATAL ANY)
if(NOT count STREQUAL "1")
    message(FATAL_ERROR "Tag fetch downloaded unrelated history")
endif()

# Online warm setup rechecks the pin without replacing prepared sources.
file(WRITE "${TEST_ROOT}/vendor/fixture/warm-marker" "keep\n")
run_case(pass)
file(RENAME "${upstream}" "${TEST_ROOT}/unavailable")
run_case(pass -DACACIA_VENDOR_OFFLINE=ON)
run_case(pass -DACACIA_VENDOR_CHECK_ONLY=ON)
file(RENAME "${TEST_ROOT}/unavailable" "${upstream}")
if(NOT EXISTS "${TEST_ROOT}/vendor/fixture/warm-marker")
    message(FATAL_ERROR "Warm setup unnecessarily replaced sources")
endif()

# Wrong pins and moved remote tags fail before touching prepared sources.
run_case("refusing changed or missing tag"
    -DPIN_REVISION=0000000000000000000000000000000000000000)
fixture_git(tag -f v1.0.0 "${second_revision}")
run_case("refusing changed or missing tag")
if(NOT EXISTS "${TEST_ROOT}/vendor/fixture/warm-marker")
    message(FATAL_ERROR "Moved tag damaged previously prepared sources")
endif()
fixture_git(tag -f -a v1.0.0 "${first_revision}" -m "Restore annotated release")
run_case(pass)

# Changed patches regenerate against the pinned Git object, even offline.
file(CONFIGURE OUTPUT "${TEST_ROOT}/fix.patch" CONTENT
    "--- a/includes/fixture/value.h\n+++ b/includes/fixture/value.h\n@@ -1 +1 @@\n-before\n+updated\n" NEWLINE_STYLE UNIX)
run_case("source missing or stale" -DACACIA_VENDOR_CHECK_ONLY=ON)
run_case(pass -DACACIA_VENDOR_OFFLINE=ON)
file(READ "${TEST_ROOT}/vendor/fixture/includes/fixture/value.h" value)
if(NOT value STREQUAL "updated\n")
    message(FATAL_ERROR "Changed patch did not regenerate sources")
endif()

# Changing to a different, lightweight tag requires the matching commit.
file(CONFIGURE OUTPUT "${TEST_ROOT}/fix.patch" CONTENT
    "--- a/includes/fixture/value.h\n+++ b/includes/fixture/value.h\n@@ -1 +1 @@\n-latest\n+release\n" NEWLINE_STYLE UNIX)
run_case("refusing changed or missing tag" -DPIN_TAG=v1.1.0
    "-DPIN_REVISION=${second_revision}" -DACACIA_VENDOR_OFFLINE=ON)
run_case(pass -DPIN_TAG=v1.1.0 "-DPIN_REVISION=${second_revision}")
file(READ "${TEST_ROOT}/vendor/fixture/includes/fixture/value.h" value)
if(NOT value STREQUAL "release\n")
    message(FATAL_ERROR "Updated tag did not replace prepared sources")
endif()
run_case("refusing changed or missing tag" -DPIN_TAG=v9.0.0
    -DACACIA_VENDOR_OFFLINE=ON)

# Failed patches retain the last usable source tree.
file(WRITE "${TEST_ROOT}/fix.patch" "not a patch\n")
run_case("cannot apply declared patches" -DPIN_TAG=v1.1.0
    "-DPIN_REVISION=${second_revision}" -DACACIA_VENDOR_OFFLINE=ON)
file(READ "${TEST_ROOT}/vendor/fixture/includes/fixture/value.h" value)
if(NOT value STREQUAL "release\n")
    message(FATAL_ERROR "Failed preparation changed existing sources")
endif()

# Never replace a directory not owned by this setup workflow.
file(REMOVE "${TEST_ROOT}/vendor/fixture/.acacia-source")
file(WRITE "${TEST_ROOT}/vendor/fixture/user-file" "preserve\n")
run_case("Refusing to replace unmanaged native source")
if(NOT EXISTS "${TEST_ROOT}/vendor/fixture/user-file")
    message(FATAL_ERROR "Unmanaged files were deleted")
endif()
include("${CMAKE_CURRENT_LIST_DIR}/commit-tests.cmake")
message(STATUS "Native Git source setup: all cases passed")
