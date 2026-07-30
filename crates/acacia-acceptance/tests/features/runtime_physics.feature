Feature: Runtime physics invariants

  @scenario:runtime-physics-frame-partition-001
  @requirement:runtime.physics.frame-partition-determinism @criticality:required
  @oracle:metamorphic @independence:implementation-coupled
  @automation:automated @timestep:1/60 @randomness:none
  @environment:headless @adapter:runtime-play
  Scenario: Partitioning an equal fixed-frame count preserves the public projection
    Given the falling_body fixture and its reviewed frame-zero authored projection
    When one fresh session runs 60 fixed frames and another fresh session runs 30 then 30 fixed frames
    Then the two frame-60 canonical public node projections are bit-identical
    And both frame-60 projections differ from the frame-zero authored transform

  @scenario:runtime-physics-zero-gravity-001
  @requirement:runtime.physics.zero-gravity-invariant @criticality:required
  @oracle:metamorphic @independence:independently-derived
  @automation:automated @timestep:1/60 @randomness:none
  @environment:headless @adapter:runtime-play
  Scenario: A free body under zero gravity retains its authored transform
    Given a reviewed free dynamic body with zero gravity and no authored motion source
    And its reviewed authored position, rotation, and scale
    When I run the body for 60 fixed frames through the runtime-play adapter
    Then its position, rotation, and scale remain bit-identical to their authored values
