Feature: Unix editor import workflows

  @scenario:import-supported-gltf-001
  @requirement:editor.import.supported-gltf @criticality:required
  @oracle:reference-model @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:editor @adapter:import-process
  @capability:unix-editor-host @capability:complete-descendant-containment
  Scenario: A textured glTF matches its hand-authored import projection
    Given a textured glTF with reviewed geometry, image, and dependency bytes
    When I import it through the real worker process
    Then source and staged dependency paths and digests exactly match the hand-authored projection
    And hierarchy, mesh fields, material binding, and texture key exactly match the hand-authored projection
    And the registry dependency graph and every published object digest exactly match the hand-authored projection

  @scenario:import-rejected-input-001
  @requirement:editor.import.rejection @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:editor @adapter:import-process
  @capability:unix-editor-host @capability:complete-descendant-containment
  Scenario Outline: Rejected model inputs publish no import state
    Given an isolated Unix editor project and the reviewed <input> model input
    When I submit the input through the real import worker process
    Then the typed import failure has phase <phase> and kind <kind>
    And its source context exactly matches <source_context>
    And no registry, manifest, object, imported source, dependency, or staging publication is created

    Examples:
      | case_id              | input                           | phase       | kind             | source_context                                      |
      | unsupported-extension | unsupported file extension     | Preparation | InvalidInput      | no source key, asset ID, or importer identity       |
      | malformed-gltf       | malformed glTF                  | Analysis    | ImporterRejected  | malformed source key, asset ID, and gltf importer   |
      | missing-dependency   | glTF with one missing buffer    | Analysis    | ImporterRejected  | source key, asset ID, and gltf importer              |

  @scenario:import-settings-reimport-001
  @requirement:editor.import.settings-reimport @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:editor @adapter:import-process
  @capability:unix-editor-host @capability:complete-descendant-containment
  Scenario: Changing terrain settings republishes the same asset identity with new output
    Given terrain is current after import with tile_world_size 1
    When I change tile_world_size to 8 and run reimport through the worker process
    Then the source asset ID remains unchanged
    And the decoded terrain output reports tile_world_size 8
    And the action digest and object digest both change
    And the asset is absent from the stale set after publication

  @scenario:import-noop-reimport-001
  @requirement:editor.import.noop-reimport @criticality:required
  @oracle:metamorphic @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:editor @adapter:import-process
  @capability:unix-editor-host @capability:complete-descendant-containment
  Scenario: An unchanged terrain reimport preserves every publication identity
    Given a current terrain import with recorded generation SHA, project-import HEAD bytes, artifact projection, and empty stale set
    When I run reimport without changing source, settings, target, or importer
    Then the product import result is Skipped
    And the generation SHA and project-import HEAD bytes remain exactly unchanged
    And the changed asset ID set is empty
    And every artifact identity, dependency, and object digest remains exactly unchanged
    And the stale set remains empty
