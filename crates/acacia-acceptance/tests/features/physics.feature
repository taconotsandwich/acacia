Feature: Deterministic physics

  @scenario:runtime-physics-gravity-001 @requirement:runtime.physics.deterministic-gravity @oracle:metamorphic @environment:headless @physics @deterministic
  Scenario: A falling body integrates gravity and re-runs bit-identically
    Given the fixture project falling_body
    And the world is loaded into play mode
    When I step 60 frames
    Then the falling body has dropped below y 9.5
    And re-entering play mode and stepping 60 frames yields a bit-identical height
