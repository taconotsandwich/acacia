Feature: Play-mode smoke

  @smoke @deterministic
  Scenario: The core sample loads into play mode and yields a live world
    Given the fixture project core
    And the world is loaded into play mode
    When I step 5 frames
    Then the snapshot contains at least one node
