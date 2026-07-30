Feature: Unix editor sessions

  @scenario:editor-authoring-action-001
  @requirement:editor.authoring.actions @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:editor @adapter:editor-session
  @capability:unix-editor-host
  Scenario Outline: Each editor authoring action has its own reviewed transition
    Given the reviewed Unix editor project and its initial model, selection, dirty-state, and history projection
    When I perform exactly one editor-session action: <action>
    Then the model, selection, dirty state, and history exactly match the reviewed <projection> projection

    Examples:
      | case_id              | action                                          | projection               |
      | create-top-level-node | create Gameplay Root as a top-level 3D node   | created Gameplay Root    |
      | select-camera        | select Camera                                   | selected Camera          |
      | rename-camera        | rename Camera to Gameplay Camera                | renamed Gameplay Camera  |
      | disable-camera       | disable Camera                                  | disabled Camera          |
      | enable-disabled-root | enable the authored disabled root               | enabled authored root    |

  @scenario:editor-history-undo-redo-001
  @requirement:editor.history.undo-redo @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:editor @adapter:editor-session
  @capability:unix-editor-host
  Scenario: Undo and redo preserve one transaction identity
    Given the reviewed Camera-to-History-Camera rename transaction has completed
    When I undo and then redo that transaction
    Then the recorded transition trace returns to the exact initial projection and then the exact renamed projection
    And undo and redo report the same nonempty transaction identity

  @scenario:editor-save-reopen-001
  @requirement:editor.session.save-reopen @criticality:required
  @oracle:round-trip @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:editor @adapter:editor-session
  @capability:unix-editor-host
  Scenario: Saving and reopening preserves reviewed disk bytes and semantics
    Given the reviewed editor project has Camera renamed to Main Camera and is dirty
    When I save the world and reopen the project through the editor-session adapter
    Then the saved world bytes exactly match the independently reviewed canonical bytes
    And the reopened semantic projection exactly matches the reviewed Main Camera projection
    And the reopened dirty state is clear

  @scenario:editor-ndjson-parity-001
  @requirement:editor.session.ndjson-parity @criticality:required
  @oracle:reference-model @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:editor @adapter:editor-session @adapter:editor-ndjson-process
  @capability:unix-editor-host @capability:complete-descendant-containment
  Scenario: Direct control and one long-lived NDJSON process match the reviewed sequence
    Given two identical copies of the reviewed Unix editor project
    And the reviewed request sequence selects Camera, renames it to Main Camera, and enables the disabled root
    When I run the sequence once through direct editor control and once through one long-lived NDJSON child process
    Then every response from each route exactly matches the reviewed response sequence
    And each final project projection exactly matches the reviewed edited projection
    And the two response sequences and final projections exactly match each other

  @scenario:editor-malformed-route-rollback-001
  @requirement:editor.route.malformed-rollback @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:editor @adapter:editor-session @adapter:editor-ndjson-process
  @capability:unix-editor-host @capability:complete-descendant-containment
  Scenario: A malformed NDJSON rename request leaves every editor projection unchanged
    Given the reviewed world, selection, undo, redo, dirty-state, and disk projections
    When I send a rename request for Camera without the required name through the NDJSON process
    Then the response is InvalidArguments and names the missing name argument
    And the world, selection, undo, redo, dirty-state, and disk projections remain exactly unchanged
