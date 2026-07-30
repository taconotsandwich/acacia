Feature: Unix editor hierarchy UI

  @scenario:editor-hierarchy-multiple-roots-001
  @requirement:editor.hierarchy.multiple-roots @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:editor @adapter:editor-ui
  @capability:unix-editor-host @capability:complete-descendant-containment
  Scenario: Dragging a child before its parent promotes it to an ordered root
    Given the real hierarchy UI shows World as a root and Camera as its child
    When I drag Camera before World through the real hierarchy callback
    Then Camera and World are two valid ordered roots in that order
    And the original World subtree remains intact
    And Camera is selected

  @scenario:editor-hierarchy-invalid-dimension-001
  @requirement:editor.hierarchy.invalid-dimension @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:editor @adapter:editor-ui
  @capability:unix-editor-host @capability:complete-descendant-containment
  Scenario: A mixed-dimension hierarchy drop is rejected atomically
    Given independent 2D Sprite and 3D World roots in the real hierarchy UI
    When I drag Sprite inside World through the real hierarchy callback
    Then a typed dimension-validation error is returned
    And hierarchy, selection, undo, redo, and world state remain exactly unchanged
    And the reviewed public UI diagnostic is presented
