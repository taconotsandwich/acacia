Feature: Runtime play sessions

  @scenario:runtime-play-smoke-001
  @requirement:runtime.play-mode.snapshot @criticality:advisory
  @oracle:structural-inspection @independence:implementation-coupled
  @automation:automated @timestep:1/60 @randomness:none
  @environment:headless @adapter:runtime-play
  Scenario: The shared core sample matches its reviewed frame-five projection
    Given the shared sample project sample-core
    And the reviewed core projection for this fixture contains world main with exactly the root node Root
    When I run the project for 5 fixed frames through the runtime-play adapter
    Then the observed world and root-node projection exactly matches the reviewed core projection
    And the fixture source digest remains unchanged

  @scenario:runtime-play-reset-001
  @requirement:runtime.play-mode.authored-state-reset @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @timestep:1/60 @randomness:none
  @environment:headless @adapter:runtime-play
  Scenario: A fresh play session discards state from the prior session
    Given the reviewed authored FallingBody projection
    And an active play session has advanced 60 fixed frames
    When I exit play mode and enter a fresh play session
    Then the fresh session begins at frame 0
    And its public node projection exactly matches the reviewed authored FallingBody projection
    And the prior session's changed frame-60 FallingBody position projection is absent

  @scenario:runtime-play-lifecycle-001
  @requirement:runtime.play-mode.lifecycle @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @timestep:1/60 @randomness:none
  @environment:headless @adapter:runtime-play
  Scenario: One complete play lifecycle follows the reviewed state sequence
    Given the runtime_lifecycle fixture and its reviewed authored and frame-three projections
    When I execute one enter, three-fixed-frame, and exit lifecycle through the runtime-play adapter
    Then the public state sequence is inactive, active at frame 0, active at frame 3, and inactive
    And the frame-three projection exactly matches the reviewed frame-three projection
    And the authored fixture bytes remain unchanged
