# The Android build reads one SDK root from ANDROID_HOME: acacia-build, the
# acceptance probes and .config/just/android-ndk find the NDK in it as
# ndk/<version>, and the Android Gradle plugin finds there the platform it
# compiles against and the build-tools it packages with. This lays the pinned
# packages out as such a root, each unpacked from Google's repository where
# sdkmanager installs it and checked against its pin, with the file
# `sdkmanager --licenses` writes for the Android SDK License, which the user
# accepted for these packages, and nothing else of the SDK. As in the Fedora
# image, the platform and the build-tools get the package.xml sdkmanager
# would write, through which the plugin finds them. The version folder names
# every package, so a changed pin lands beside the root it replaces instead of
# over a root another checkout may be using.

# Reads `key`, a regular expression, from the package's source.properties.
function(acacia_local_android_property directory key result)
    file(STRINGS "${directory}/source.properties" line REGEX "^${key} *=")
    string(REGEX REPLACE "^${key} *= *" "" value "${line}")
    string(STRIP "${value}" value)
    set("${result}" "${value}" PARENT_SCOPE)
endfunction()

# Unpacks the package zip `zip` to `destination`: the zip's one top folder,
# whatever it is named. Reads `tool`, `version` and `host` from the caller.
function(acacia_local_android_package zip hash staging destination)
    acacia_local_archive("${tool}" "${version}" "${host}"
        "https://dl.google.com/android/repository/${zip}"
        SHA256 "${hash}" . "" "${staging}/${zip}" source)
    file(GLOB top LIST_DIRECTORIES true "${source}/*")
    list(LENGTH top count)
    if(NOT count EQUAL 1 OR NOT IS_DIRECTORY "${top}")
        file(REMOVE_RECURSE "${staging}")
        message(FATAL_ERROR "${tool} ${version}: ${zip} holds more than one top folder")
    endif()
    file(RENAME "${top}" "${destination}")
    file(REMOVE_RECURSE "${staging}/${zip}")
endfunction()

# Writes the package.xml sdkmanager writes for the package in `directory`.
function(acacia_local_android_package_xml directory path display details)
    acacia_local_android_property("${directory}" "Pkg\\.Revision" revision)
    string(REPLACE "." ";" parts "${revision}")
    set(tags major minor micro)
    set(xml "")
    set(index 0)
    foreach(part IN LISTS parts)
        list(GET tags ${index} tag)
        string(APPEND xml "<${tag}>${part}</${tag}>")
        math(EXPR index "${index} + 1")
    endforeach()
    file(WRITE "${directory}/package.xml"
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n"
        "<ns2:repository xmlns:ns2=\"http://schemas.android.com/repository/android/common/02\" "
        "xmlns:ns5=\"http://schemas.android.com/repository/android/generic/02\" "
        "xmlns:ns8=\"http://schemas.android.com/sdk/android/repo/repository2/03\" "
        "xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\n"
        "<localPackage path=\"${path}\" obsolete=\"false\">${details}<revision>${xml}</revision>"
        "<display-name>${display}</display-name></localPackage>\n"
        "</ns2:repository>\n")
endfunction()

function(acacia_local_android_sdk_root host)
    set(tool android-sdk-root)
    acacia_local_pin(android-ndk ndk)
    acacia_local_pin(android-ndk-linux-zip ndk_zip)
    acacia_local_pin(android-ndk-linux-sha256 ndk_hash)
    acacia_local_pin(android-platform api)
    acacia_local_pin(android-platform-zip api_zip)
    acacia_local_pin(android-platform-sha256 api_hash)
    acacia_local_pin(android-build-tools build_tools)
    acacia_local_pin(android-build-tools-linux-zip build_tools_zip)
    acacia_local_pin(android-build-tools-linux-sha256 build_tools_hash)
    set(version "${api}_build-tools-${build_tools}_ndk-${ndk}")
    set(license 24333f8a63b6825ea9c5514f83c2829b004d1fee)
    set(receipt "${tool} ${version}\n${host}\n${ndk_zip} SHA256=${ndk_hash}\n${api_zip} SHA256=${api_hash}\n")
    string(APPEND receipt "${build_tools_zip} SHA256=${build_tools_hash}\nlicense=${license}\n")
    set(driver "ndk/${ndk}/toolchains/llvm/prebuilt/linux-x86_64/bin/clang")
    acacia_local_ready("${tool}" "${version}" "${receipt}" "${driver}" ready)
    if(ready)
        return()
    endif()
    set(staging "${ACACIA_LOCAL_ROOT}/.staging/${tool}")
    set(sdk "${staging}/sdk")
    file(REMOVE_RECURSE "${staging}")
    file(MAKE_DIRECTORY "${sdk}/ndk" "${sdk}/platforms" "${sdk}/build-tools" "${sdk}/licenses")

    acacia_local_android_package("${ndk_zip}" "${ndk_hash}" "${staging}" "${sdk}/ndk/${ndk}")
    acacia_local_android_property("${sdk}/ndk/${ndk}" "Pkg\\.Revision" revision)
    if(NOT revision STREQUAL ndk)
        file(REMOVE_RECURSE "${staging}")
        message(FATAL_ERROR "${tool} ${version}: ${ndk_zip} is NDK ${revision}")
    endif()
    if(NOT EXISTS "${sdk}/${driver}")
        file(REMOVE_RECURSE "${staging}")
        message(FATAL_ERROR "${tool} ${version}: ${ndk_zip} holds no ${driver}")
    endif()

    set(directory "${sdk}/platforms/${api}")
    acacia_local_android_package("${api_zip}" "${api_hash}" "${staging}" "${directory}")
    acacia_local_android_property("${directory}" "AndroidVersion\\.ApiLevel" level)
    if(NOT "android-${level}" STREQUAL api)
        file(REMOVE_RECURSE "${staging}")
        message(FATAL_ERROR "${tool} ${version}: ${api_zip} is API level ${level}")
    endif()
    acacia_local_android_property("${directory}" "AndroidVersion\\.ExtensionLevel" extension)
    acacia_local_android_property("${directory}" "AndroidVersion\\.IsBaseSdk" base)
    acacia_local_android_property("${directory}" "Layoutlib\\.Api" layoutlib)
    string(CONCAT details "<type-details xsi:type=\"ns8:platformDetailsType\">"
        "<api-level>${level}</api-level><extension-level>${extension}</extension-level>"
        "<base-extension>${base}</base-extension><layoutlib api=\"${layoutlib}\"/></type-details>")
    acacia_local_android_package_xml("${directory}" "platforms;${api}" "Android SDK Platform ${level}" "${details}")

    set(directory "${sdk}/build-tools/${build_tools}")
    acacia_local_android_package("${build_tools_zip}" "${build_tools_hash}" "${staging}" "${directory}")
    acacia_local_android_property("${directory}" "Pkg\\.Revision" revision)
    if(NOT revision STREQUAL build_tools)
        file(REMOVE_RECURSE "${staging}")
        message(FATAL_ERROR "${tool} ${version}: ${build_tools_zip} is build-tools ${revision}")
    endif()
    acacia_local_android_package_xml("${directory}" "build-tools;${build_tools}"
        "Android SDK Build-Tools ${build_tools}" "<type-details xsi:type=\"ns5:genericDetailsType\"/>")

    file(WRITE "${sdk}/licenses/android-sdk-license" "\n${license}")
    acacia_local_publish("${tool}" "${version}" "${sdk}" "${receipt}")
    file(REMOVE_RECURSE "${staging}")
endfunction()
