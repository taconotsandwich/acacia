Feature: Native scripting boundaries

  @scenario:runtime-native-script-lifecycle-001
  @requirement:runtime.scripting.native-lifecycle @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @timestep:1/60 @randomness:none
  @environment:headless @adapter:runtime-play
  @capability:complete-descendant-containment
  Scenario: A real native script follows the reviewed self-destroy lifecycle
    Given one real native script whose second update despawns its entity
    When the fixture runs exactly 2 fixed frames through the runtime-play adapter
    Then the native trace is exactly Attach, Update(1), Update(2), Destroy
    And the scripted entity is absent
    And no native script failure is observed
