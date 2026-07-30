Feature: Tier-two runtime launches

  @scenario:platform-windows-runtime-launch-001
  @requirement:runtime.platform.windows-launch @criticality:required
  @oracle:external-conformance @independence:independently-derived
  @automation:automated @timestep:1/60 @randomness:none
  @environment:platform @target:windows @adapter:platform-build
  @capability:target-device @capability:complete-descendant-containment
  Scenario: The Windows runtime emits the reviewed three-frame semantic probe
    Given the packaged Windows runtime fixture contains the reviewed semantic probe
    When it launches on an actual Windows target and runs exactly 3 controlled frames
    Then the target probe emits the exact reviewed frame and world projection
    And the launched package and executable identities exactly match their retained producer artifacts
    And the execution target and device identity exactly match the retained target-device capability lease

  @scenario:platform-ios-runtime-launch-001
  @requirement:runtime.platform.ios-launch @criticality:required
  @oracle:external-conformance @independence:independently-derived
  @automation:automated @timestep:1/60 @randomness:none
  @environment:platform @target:ios @adapter:platform-build
  @capability:target-device @capability:complete-descendant-containment
  Scenario: The iOS runtime emits the reviewed three-frame semantic probe
    Given the packaged iOS runtime fixture contains the reviewed semantic probe
    When it launches on an actual iOS target and runs exactly 3 controlled frames
    Then the target probe emits the exact reviewed frame and world projection
    And the launched package and executable identities exactly match their retained producer artifacts
    And the execution target and device identity exactly match the retained target-device capability lease

  @scenario:platform-android-runtime-launch-001
  @requirement:runtime.platform.android-launch @criticality:required
  @oracle:external-conformance @independence:independently-derived
  @automation:automated @timestep:1/60 @randomness:none
  @environment:platform @target:android @adapter:platform-build
  @capability:target-device @capability:complete-descendant-containment
  Scenario: The Android runtime emits the reviewed three-frame semantic probe
    Given the packaged Android runtime fixture contains the reviewed semantic probe
    When it launches on an actual Android target and runs exactly 3 controlled frames
    Then the target probe emits the exact reviewed frame and world projection
    And the launched package and executable identities exactly match their retained producer artifacts
    And the execution target and device identity exactly match the retained target-device capability lease
