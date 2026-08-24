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

  @scenario:build-android-staging-001
  @requirement:build.android.staging @criticality:required
  @oracle:structural-inspection @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:platform @target:android-arm64 @adapter:platform-build
  @capability:android-toolchain @capability:complete-descendant-containment
  Scenario: Android arm64 packaging stages the exact producer artifacts
    Given all retained producer artifacts come from the same Android arm64 release build
    When the platform-build adapter builds and bundles the isolated Android project
    Then the Gradle project has the exact reviewed settings, manifest, sources, and assets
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
