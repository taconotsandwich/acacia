Feature: Deterministic physics

  @scenario:runtime-physics-gravity-001 @requirement:runtime.physics.deterministic-gravity @criticality:required @oracle:property @independence:independently-derived @automation:automated @timestep:1/60 @randomness:none @environment:headless @adapter:runtime-play @physics
  Scenario: A falling body integrates gravity
    Given the local fixture project falling_body
    And the world is loaded into play mode
    When I step 60 frames
    Then the falling body has dropped below y 9.5

  @scenario:runtime-play-reset-001 @requirement:runtime.play-mode.authored-state-reset @criticality:required @oracle:state-transition @independence:independently-derived @automation:automated @timestep:1/60 @randomness:none @environment:headless @adapter:runtime-play @physics
  Scenario: Re-entering play mode discards state mutated by the prior run
    Given the local fixture project falling_body
    And the world is loaded into play mode
    When I step 60 frames
    Then exiting and re-entering play mode restores the authored body transform bit-identically

  @scenario:runtime-physics-frame-partition-001 @requirement:runtime.physics.frame-partition-determinism @criticality:required @oracle:metamorphic @independence:independently-derived @automation:automated @timestep:1/60 @randomness:none @environment:headless @adapter:runtime-play @physics
  Scenario: Partitioning an equal frame count does not change the simulated body state
    Given the local fixture project falling_body
    And the world is loaded into play mode
    When I step 60 frames
    Then stepping the same authored world as 30 and 30 frames yields a bit-identical body transform
