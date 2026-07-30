Feature: Runtime asset lifecycle

  @scenario:asset-sync-async-parity-001
  @requirement:runtime.assets.sync-async-parity @criticality:required
  @oracle:reference-model @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:asset-server
  Scenario: Synchronous and asynchronous loads match the reviewed diamond graph
    Given a reviewed packed diamond dependency graph
    When independent asset servers load its parent synchronously and asynchronously
    Then each exact graph, payload, handle-state, and dependency projection matches the reviewed projection
    And the synchronous and asynchronous projections exactly match each other

  @scenario:asset-reload-loader-selection-001
  @requirement:runtime.assets.reload-loader-selection @criticality:required
  @oracle:reference-model @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:asset-server
  Scenario: Reload uses the loader catalogued for the asset suffix
    Given suffix-A and suffix-B loaders with distinguishable reviewed payloads
    And catalogued asset sound.b is loaded from bytes that produce b:old
    When I reload sound.b from bytes that produce b:new
    Then its handle remains loaded with the exact payload b:new
    And exactly 1 Reloaded event and 0 ReloadFailed events are observed

  @scenario:asset-failed-reload-preservation-001
  @requirement:runtime.assets.failed-reload-preservation @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:asset-server
  Scenario: An incompatible reload preserves the prior loaded content
    Given a loaded TextAsset containing old
    When a reload attempts to replace it through an incompatible asset type
    Then the typed mismatch names the asset, TextAsset, and the incompatible replacement type
    And the original handle remains loaded with old
    And exactly 1 ReloadFailed event and 0 Reloaded events are observed
