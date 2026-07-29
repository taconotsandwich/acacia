Feature: Play-mode smoke

  @scenario:runtime-play-smoke-001 @requirement:runtime.play-mode.snapshot @criticality:required @oracle:state-transition @independence:independently-derived @environment:headless @smoke @deterministic @randomness:none @timestep:1/60
  Scenario: The core sample loads into play mode and yields a live world
    Given the shared sample project core
    And the world is loaded into play mode
    When I step 5 frames
    Then the snapshot contains at least one node after frame 5
