Feature: Native scripting boundaries

  @scenario:runtime-native-script-lifecycle-001
  @requirement:runtime.scripting.native-lifecycle @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @timestep:1/60 @randomness:none
  @environment:headless @adapter:runtime-play
  @capability:native-ffi @capability:complete-descendant-containment
  Scenario: A real native script follows the reviewed self-destroy lifecycle
    Given one real native script whose second update despawns its entity
    When the fixture runs exactly 2 fixed frames through the runtime-play adapter
    Then the native trace is exactly Attach, Update(1), Update(2), Destroy
    And the scripted entity is absent
    And no native script failure is observed

  @scenario:runtime-unroutable-script-001
  @requirement:runtime.scripting.unroutable-diagnostic @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @timestep:1/60 @randomness:none
  @environment:headless @adapter:runtime-play
  Scenario: An unroutable authored script reports once without stopping later systems
    Given authored script Game.Renamed has no registered script type
    And a later sentinel system begins at 0
    When the fixture runs exactly 3 fixed frames
    Then exactly 1 structured unroutable-script diagnostic names Game.Renamed
    And the sentinel value is exactly 3
    And the authored script field remains present

  @scenario:runtime-native-attachment-retry-001
  @requirement:runtime.scripting.attachment-retry @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @timestep:1/60 @randomness:none
  @environment:headless @adapter:runtime-play
  @capability:native-ffi @capability:complete-descendant-containment
  Scenario: A typed native attachment failure retries on the next frame
    Given native attachment returns ColumnNotRegistered on its first attempt
    And the required column becomes registered before the next frame
    When the fixture runs exactly 2 fixed frames
    Then exactly 1 typed attachment failure is reported
    And the second attempt attaches exactly 1 native script instance
    And that instance receives exactly 1 update
    And pending attachment state is consumed only after the successful attachment
