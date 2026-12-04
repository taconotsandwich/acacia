# The Android build finds its NDK as ndk/<version> in the Android SDK that
# ANDROID_HOME names: acacia-build, the acceptance probes and
# .config/just/android-ndk all look there. This lays the pinned NDK out as
# such an SDK root, with the file `sdkmanager --licenses` writes for the
# Android SDK License, which the user accepted for this repo-managed NDK, and
# nothing else of the SDK.
function(acacia_local_android_ndk version platform)
    acacia_local_pin(android-ndk-linux-zip zip)
    acacia_local_pin(android-ndk-linux-sha256 hash)
    string(REGEX REPLACE "-linux\\.zip$" "" top "${zip}")
    set(license 24333f8a63b6825ea9c5514f83c2829b004d1fee)
    set(receipt "android-ndk ${version}\n${platform}\nSHA256=${hash}\nlicense=${license}\n")
    set(driver "ndk/${version}/toolchains/llvm/prebuilt/linux-x86_64/bin/clang")
    acacia_local_ready(android-ndk "${version}" "${receipt}" "${driver}" ready)
    if(ready)
        return()
    endif()
    set(staging "${ACACIA_LOCAL_ROOT}/.staging/android-ndk")
    acacia_local_archive(android-ndk "${version}" "${platform}"
        "https://dl.google.com/android/repository/${zip}"
        SHA256 "${hash}" "${top}" "" "${staging}" source)
    file(STRINGS "${source}/source.properties" revision REGEX "^Pkg\\.Revision *= *")
    string(REGEX REPLACE "^Pkg\\.Revision *= *" "" revision "${revision}")
    if(NOT revision STREQUAL version)
        file(REMOVE_RECURSE "${staging}")
        message(FATAL_ERROR "android-ndk ${version}: ${zip} is NDK ${revision}")
    endif()
    set(sdk "${staging}/sdk")
    file(MAKE_DIRECTORY "${sdk}/ndk" "${sdk}/licenses")
    file(RENAME "${source}" "${sdk}/ndk/${version}")
    file(WRITE "${sdk}/licenses/android-sdk-license" "\n${license}")
    if(NOT EXISTS "${sdk}/${driver}")
        file(REMOVE_RECURSE "${staging}")
        message(FATAL_ERROR "android-ndk ${version}: ${zip} holds no ${driver}")
    endif()
    acacia_local_publish(android-ndk "${version}" "${sdk}" "${receipt}")
    file(REMOVE_RECURSE "${staging}")
endfunction()
