Feature: Build and platform packaging

  @scenario:build-invalid-request-001
  @requirement:build.request.invalid-rollback @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cli-process
  @capability:complete-descendant-containment
  Scenario Outline: Invalid build requests fail before publishing any output
    Given an isolated project and an empty output location
    When the build CLI receives target <target> and profile <profile>
    Then the typed build rejection is <error_class> with exact message <error_message>
    And the project inventory and output location remain byte-for-byte unchanged
    And no artifact, manifest, lockfile, or partial staging tree is published

    Examples:
      | case_id        | target   | profile  | error_class     | error_message                                                                                                                    |
      | invalid-target | switch-2 | release  | unknown-platform | unknown target platform 'switch-2'. Valid targets: windows, linux, macos, steamos, fedora, ubuntu, android, ios, ios-sim, web, bare |
      | invalid-profile | web      | shipping | unknown-profile  | unknown profile 'shipping'. Valid profiles: dev, release                                                                         |

  @scenario:build-host-invalid-request-001
  @requirement:build.host.invalid-rollback @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cli-process
  @capability:complete-descendant-containment
  Scenario Outline: Host profile selection rejects invalid requests before any output
    Given an isolated project declaring the reviewed host profiles
    When the build CLI is invoked with <flags> after applying <manifest_tweak>
    Then the typed host rejection has exact message <error_message>
    And the project inventory and output location remain byte-for-byte unchanged
    And no artifact, manifest, lockfile, or partial staging tree is published

    Examples:
      | case_id             | flags                                                    | manifest_tweak          | error_message                                                                                                                                                                           |
      | unknown-host        | --target macos --host x --profile release               | none                    | unknown host profile 'x'; declared profiles: a, b (or the builtin 'std')                                                                                                                |
      | reserved-name       | --target macos --host std --profile release             | reserved-std            | host profile name 'std' is reserved                                                                                                                                                     |
      | bare-without-profile | --target bare --profile release                          | none                    | target 'bare' requires a [build.host.&lt;name&gt;] profile with target = "&lt;bare triple&gt;" (for example "aarch64-unknown-none"), selected with --host or [build.host] default            |
      | non-bare-triple     | --target bare --host a --profile release                | profile-a-linux-target  | [build.host.a].target "aarch64-unknown-linux-gnu" is not a bare-metal triple (expected an OS component of "none", like "aarch64-unknown-none")                                       |
      | explicit-unwind     | --target macos --host a --profile release               | release-unwind          | host profile 'a' is no-std and requires [build.release] panic = "abort" (or leaving panic unset); no_std hosts cannot unwind                                                           |
      | server-host         | --target macos --host a --profile release --server      | none                    | no_std hosts cannot be servers; use --host std for a dedicated server build                                                                                                             |
      | unsupported-target  | --target windows --host a --profile release             | none                    | host profile 'a' is no-std and supports the macos, linux and bare targets; 'windows' needs a std host                                                                                   |
      | std-heap-bytes      | --target macos --host a --profile release               | std-heap-bytes          | host profile 'a' is std and does not take heap_bytes; the field sizes the bare no_std arena                                                                                             |

  @scenario:build-android-staging-001
  @requirement:build.android.staging @criticality:required
  @oracle:structural-inspection @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:platform @target:android-arm64 @adapter:platform-build
  @capability:android-toolchain @capability:complete-descendant-containment
  Scenario: Android arm64 packaging stages the exact producer artifacts
    Given all retained producer artifacts come from the same Android arm64 release build
    When the platform-build adapter builds and bundles the isolated Android project
    Then the Gradle project has the required settings, manifest entries, sources, and assets
    And arm64-v8a/libacacia_runtime.so is the independently inspected AArch64 producer artifact
    And every producer-derived staged runtime, data, and script file exactly matches its retained producer artifact

  @scenario:build-web-export-001
  @requirement:build.web.export @criticality:required
  @oracle:structural-inspection @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:platform @target:web-wasm32 @adapter:platform-build
  @capability:web-toolchain @capability:complete-descendant-containment
  Scenario: A Web release bundle exposes the real runtime entry and exact producer inventory
    Given an isolated Web project with the reviewed public sentinel and no managed scripts
    When the platform-build adapter builds and bundles its Web release
    Then the real WebAssembly artifact exports the function acacia_runtime_run_web
    And the generated JavaScript directly exports a function whose body contains a call to that exact WebAssembly member
    And index.html, main.js, asset-manifest.json, data files, file references, and digests match the reviewed producer projection
    And no managed boot script is present
