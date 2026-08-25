Feature: No-std host packaging

  @scenario:build-nostd-desktop-001
  @requirement:build.nostd.desktop-packaging @criticality:required
  @oracle:structural-inspection @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cli-process
  @capability:native-ffi @capability:complete-descendant-containment
  Scenario: A no-std desktop release stages only the content image and runs to a clean exit
    Given an isolated project from the nostd-minimal template
    When the build CLI builds its release with the manifest-default host profile
    Then the linked tree is exactly the acacia-runtime executable and data/content.image
    And the executable run with --ticks 60 exits 0
    And the generated host graph contains no acacia-runtime std crate

  @scenario:build-nostd-bare-001
  @requirement:build.nostd.bare-packaging @criticality:required
  @oracle:structural-inspection @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cli-process
  @capability:bare-toolchain @capability:complete-descendant-containment
  Scenario: A bare release stages the staticlib host with its reviewed C ABI surface
    Given the same project with acacia-platform-build and acacia-platform-bare enabled
    When the build CLI builds --target bare
    Then the linked tree is exactly libacacia_host.a, acacia_host.h, acacia-runtime-linkcheck, and data/content.image
    And llvm-nm on the staticlib shows acacia_host_init, acacia_host_tick, acacia_host_shutdown, acacia_host_exit_code, and _acacia_scripts
