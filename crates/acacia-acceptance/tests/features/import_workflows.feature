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
