set(commit_root "${TEST_ROOT}/commit-cases")
if(DEFINED COMMIT_CHILD)
    if(NOT DEFINED ACACIA_VENDOR_ROOT)
        set(ACACIA_VENDOR_ROOT "${commit_root}/${CASE_NAME}/vendor")
    endif()
    set(tag_arguments)
    if(COMMIT_TAG)
        list(APPEND tag_arguments TAG "${COMMIT_TAG}")
    endif()
    set(directory_arguments)
    if(COMMIT_SOURCE_DIR)
        list(APPEND directory_arguments SOURCE_DIR "${COMMIT_SOURCE_DIR}")
    endif()
    set(header fixture/value.h)
    if(COMMIT_SOURCE_DIR STREQUAL ".")
        set(header includes/fixture/value.h)
    endif()
    acacia_native_source(fixture
        REPOSITORY "file://${commit_root}/upstream"
        REVISION "${COMMIT_REVISION}"
        HEADER "${header}"
        ${tag_arguments} ${directory_arguments})
    if(FILTER_CASE)
        acacia_native_source(skipped
            REPOSITORY "file://${commit_root}/unavailable"
            TAG v1.0.0 REVISION "${COMMIT_REVISION}" HEADER fixture/value.h)
        acacia_validate_native_sources()
    endif()
    return()
endif()

set(commit_upstream "${commit_root}/upstream")
file(MAKE_DIRECTORY "${commit_upstream}/includes/fixture"
    "${commit_upstream}/source/custom/fixture" "${commit_upstream}/source/empty")
file(WRITE "${commit_upstream}/includes/fixture/value.h" "pinned header\n")
file(WRITE "${commit_upstream}/source/custom/fixture/value.h" "custom header\n")
file(WRITE "${commit_upstream}/source/empty/other.h" "not the declared header\n")
file(WRITE "${commit_upstream}/LICENSE" "fixture license\n")
function(commit_git)
    execute_process(COMMAND "${GIT_EXECUTABLE}" -C "${commit_upstream}"
        -c user.name=Fixture -c user.email=fixture@example.invalid
        -c commit.gpgsign=false -c tag.gpgsign=false ${ARGN}
        OUTPUT_VARIABLE output OUTPUT_STRIP_TRAILING_WHITESPACE
        COMMAND_ERROR_IS_FATAL ANY)
    set(commit_git_output "${output}" PARENT_SCOPE)
endfunction()
commit_git(init --quiet)
commit_git(add .)
commit_git(commit --quiet -m "Pinned inputs")
commit_git(rev-parse HEAD)
set(commit_revision "${commit_git_output}")
commit_git(tag -a v1.0.0 -m "Stable fixture")
file(WRITE "${commit_upstream}/unrelated" "newer history\n")
commit_git(add .)
commit_git(commit --quiet -m "Unrelated head")

function(run_commit_case expected)
    execute_process(COMMAND "${CMAKE_COMMAND}" "-DTEST_ROOT=${TEST_ROOT}"
        -DCOMMIT_CHILD=ON "-DCASE_NAME=${case}" -DCOMMIT_TAG=v1.0.0
        "-DCOMMIT_REVISION=${commit_revision}" ${ARGN}
        -P "${CMAKE_CURRENT_LIST_DIR}/tests.cmake"
        RESULT_VARIABLE result OUTPUT_VARIABLE output ERROR_VARIABLE error)
    string(REGEX REPLACE "[ \t\r\n]+" " " diagnostic "${output}${error}")
    if(expected STREQUAL "pass")
        if(NOT result EQUAL 0)
            message(FATAL_ERROR "${case}: unexpected failure: ${output}${error}")
        endif()
    elseif(result EQUAL 0 OR NOT diagnostic MATCHES "${expected}")
        message(FATAL_ERROR "${case}: expected '${expected}', received: ${output}${error}")
    endif()
endfunction()

set(commit_cases commit-pin warm-online warm-offline check-only wrong-commit
    source-directory source-root missing-header filter-selected filter-skipped filter-unknown stamp shared-cache)
if(DEFINED NATIVE_CASE)
    if(NOT NATIVE_CASE IN_LIST commit_cases)
        message(FATAL_ERROR "Unknown native test case: ${NATIVE_CASE}")
    endif()
    set(commit_cases "${NATIVE_CASE}")
endif()
foreach(case IN LISTS commit_cases)
    set(prepared "${commit_root}/${case}/vendor/fixture")
    if(case STREQUAL "commit-pin")
        run_commit_case(pass -DCOMMIT_TAG=)
        set(cache "${commit_root}/${case}/vendor/.repos/fixture.git")
        execute_process(COMMAND "${GIT_EXECUTABLE}" --git-dir "${cache}"
            rev-list --count --all OUTPUT_VARIABLE count OUTPUT_STRIP_TRAILING_WHITESPACE
            COMMAND_ERROR_IS_FATAL ANY)
        execute_process(COMMAND "${GIT_EXECUTABLE}" --git-dir "${cache}"
            for-each-ref --format=%\(refname\) refs/tags OUTPUT_VARIABLE tags
            COMMAND_ERROR_IS_FATAL ANY)
        execute_process(COMMAND "${GIT_EXECUTABLE}" --git-dir "${cache}"
            rev-parse refs/acacia/pinned OUTPUT_VARIABLE fetched
            OUTPUT_STRIP_TRAILING_WHITESPACE COMMAND_ERROR_IS_FATAL ANY)
        if(NOT count STREQUAL "1" OR NOT tags STREQUAL ""
                OR NOT fetched STREQUAL commit_revision
                OR EXISTS "${prepared}/source" OR EXISTS "${prepared}/unrelated")
            message(FATAL_ERROR "Commit fetch included unrelated inputs, history, or tags")
        endif()
    elseif(case MATCHES "^(warm-online|warm-offline|check-only)$")
        run_commit_case(pass -DCOMMIT_TAG=)
        file(WRITE "${prepared}/warm-marker" "preserve\n")
        if(case STREQUAL "warm-online")
            run_commit_case(pass -DCOMMIT_TAG=)
        else()
            file(RENAME "${commit_upstream}" "${commit_root}/unavailable-upstream")
            if(case STREQUAL "warm-offline")
                run_commit_case(pass -DCOMMIT_TAG= -DACACIA_VENDOR_OFFLINE=ON)
            else()
                run_commit_case(pass -DCOMMIT_TAG= -DACACIA_VENDOR_CHECK_ONLY=ON)
            endif()
            file(RENAME "${commit_root}/unavailable-upstream" "${commit_upstream}")
        endif()
        if(NOT EXISTS "${prepared}/warm-marker")
            message(FATAL_ERROR "Warm commit setup replaced prepared inputs")
        endif()
    elseif(case STREQUAL "wrong-commit")
        run_commit_case(pass)
        file(WRITE "${prepared}/warm-marker" "preserve\n")
        run_commit_case("cannot fetch pinned commit" -DCOMMIT_TAG=
            -DCOMMIT_REVISION=0000000000000000000000000000000000000000)
        run_commit_case("pinned Git commit unavailable in offline mode" -DCOMMIT_TAG=
            -DCOMMIT_REVISION=0000000000000000000000000000000000000000
            -DACACIA_VENDOR_OFFLINE=ON)
        if(NOT EXISTS "${prepared}/warm-marker")
            message(FATAL_ERROR "Wrong commit damaged prepared sources")
        endif()
    elseif(case STREQUAL "shared-cache")
        run_commit_case(pass -DCOMMIT_TAG=)
        set(shared "${commit_root}/${case}/vendor")
        set(disposable "${commit_root}/${case}/snapshot/vendor")
        file(RENAME "${commit_upstream}" "${commit_root}/unavailable-upstream")
        run_commit_case(pass -DCOMMIT_TAG= -DACACIA_VENDOR_OFFLINE=ON
            "-DACACIA_VENDOR_CACHE_ROOT=${shared}" "-DACACIA_VENDOR_ROOT=${disposable}")
        run_commit_case(pass -DCOMMIT_TAG= -DACACIA_VENDOR_CHECK_ONLY=ON
            "-DACACIA_VENDOR_ROOT=${disposable}")
        run_commit_case("pinned Git commit unavailable in offline mode" -DCOMMIT_TAG=
            -DCOMMIT_REVISION=0000000000000000000000000000000000000000
            -DACACIA_VENDOR_OFFLINE=ON
            "-DACACIA_VENDOR_CACHE_ROOT=${shared}" "-DACACIA_VENDOR_ROOT=${disposable}")
        run_commit_case("external native Git cache requires offline mode" -DCOMMIT_TAG=
            "-DACACIA_VENDOR_CACHE_ROOT=${shared}" "-DACACIA_VENDOR_ROOT=${disposable}")
        file(RENAME "${commit_root}/unavailable-upstream" "${commit_upstream}")
        file(READ "${disposable}/fixture/includes/fixture/value.h" value)
        file(READ "${disposable}/fixture/.acacia-source" receipt)
        file(READ "${shared}/fixture/.acacia-source" original_receipt)
        if(NOT value STREQUAL "pinned header\n" OR NOT receipt STREQUAL original_receipt
                OR NOT EXISTS "${disposable}/fixture/LICENSE"
                OR EXISTS "${disposable}/.repos")
            message(FATAL_ERROR "Offline cache reuse did not isolate the exact pinned sources")
        endif()
    elseif(case STREQUAL "source-directory")
        run_commit_case(pass -DCOMMIT_SOURCE_DIR=source/custom)
        if(NOT EXISTS "${prepared}/source/custom/fixture/value.h"
                OR EXISTS "${prepared}/includes" OR EXISTS "${prepared}/source/empty")
            message(FATAL_ERROR "SOURCE_DIR export changed layout or included other trees")
        endif()
        run_commit_case(pass -DCOMMIT_SOURCE_DIR=source/custom -DACACIA_VENDOR_CHECK_ONLY=ON)
    elseif(case STREQUAL "source-root")
        run_commit_case(pass -DCOMMIT_SOURCE_DIR=.)
        foreach(input includes/fixture/value.h source/custom/fixture/value.h LICENSE)
            if(NOT EXISTS "${prepared}/${input}")
                message(FATAL_ERROR "Root source export lost ${input}")
            endif()
        endforeach()
        set(shared "${commit_root}/${case}/vendor")
        run_commit_case(pass -DCOMMIT_SOURCE_DIR=. -DACACIA_VENDOR_CHECK_ONLY=ON)
        run_commit_case(pass -DCOMMIT_SOURCE_DIR=. -DACACIA_VENDOR_OFFLINE=ON
            "-DACACIA_VENDOR_CACHE_ROOT=${shared}"
            "-DACACIA_VENDOR_ROOT=${commit_root}/${case}/copy")
    elseif(case STREQUAL "missing-header")
        run_commit_case(pass)
        file(WRITE "${prepared}/warm-marker" "preserve\n")
        run_commit_case("missing the declared header" -DCOMMIT_SOURCE_DIR=source/empty)
        if(NOT EXISTS "${prepared}/warm-marker")
            message(FATAL_ERROR "Missing header damaged prepared sources")
        endif()
    elseif(case STREQUAL "filter-selected")
        run_commit_case(pass -DFILTER_CASE=ON -DACACIA_VENDOR_SOURCES=fixture)
        if(EXISTS "${commit_root}/${case}/vendor/skipped"
                OR EXISTS "${commit_root}/${case}/vendor/.repos/skipped.git")
            message(FATAL_ERROR "Name filter touched the skipped source")
        endif()
    elseif(case STREQUAL "filter-skipped")
        run_commit_case(pass)
        run_commit_case(pass -DFILTER_CASE=ON -DACACIA_VENDOR_SOURCES=fixture
            -DACACIA_VENDOR_CHECK_ONLY=ON)
        run_commit_case(pass -DFILTER_CASE=ON -DACACIA_VENDOR_SOURCES=fixture
            -DACACIA_VENDOR_OFFLINE=ON)
    elseif(case STREQUAL "filter-unknown")
        run_commit_case("Unknown native source.*unknown" -DFILTER_CASE=ON
            -DACACIA_VENDOR_SOURCES=unknown)
        run_commit_case("Unknown native source.*unknown" -DFILTER_CASE=ON
            -DACACIA_VENDOR_SOURCES=unknown -DACACIA_VENDOR_CHECK_ONLY=ON)
        if(EXISTS "${commit_root}/${case}/vendor")
            message(FATAL_ERROR "Unknown filter wrote native inputs")
        endif()
    elseif(case STREQUAL "stamp")
        run_commit_case(pass)
        file(READ "${prepared}/.acacia-source" stamp)
        if(NOT stamp STREQUAL "fixture v1.0.0\nfile://${commit_upstream}\n${commit_revision}\n")
            message(FATAL_ERROR "Tagged receipt changed bytes")
        endif()
        # A filter must accept a warm tagged receipt without rewriting it.
        run_commit_case(pass -DFILTER_CASE=ON -DACACIA_VENDOR_SOURCES=fixture
            -DACACIA_VENDOR_CHECK_ONLY=ON)
    endif()
    message(STATUS "Native source case passed: ${case}")
endforeach()
