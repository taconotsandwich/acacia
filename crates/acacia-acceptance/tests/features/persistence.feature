Feature: Runtime persistence

  @scenario:runtime-persistence-semantic-save-001
  @requirement:runtime.persistence.semantic-save @criticality:required
  @oracle:external-conformance @independence:independently-derived
  @automation:automated @clock:wall @randomness:none
  @environment:headless @adapter:persistence-store
  Scenario: Saving publishes the reviewed semantic state without mutating live state
    Given exact reviewed live values for level, score, health, and inventory
    And an empty scenario-owned save slot
    When I save the live state to that slot
    Then an independent ACSV artifact inspector reports the exact typed fields and container metadata
    And the live state remains exactly unchanged

  @scenario:runtime-persistence-semantic-load-001
  @requirement:runtime.persistence.semantic-load @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:persistence-store
  Scenario: Loading an independently authored save replaces live sentinel values
    Given an independently authored approved save with the reviewed typed projection
    And live state contains distinct sentinel values
    When I load the approved save
    Then the live typed state exactly matches the reviewed save projection

  @scenario:runtime-persistence-corrupt-rollback-001
  @requirement:runtime.persistence.corrupt-rollback @criticality:critical
  @oracle:state-transition @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:persistence-store
  Scenario: Corrupt save data leaves live state and slot bytes unchanged
    Given live state has a recorded typed projection
    And the save slot contains a corrupt payload with recorded digest D
    When I load the corrupt save slot
    Then a typed invalid-data error is returned
    And the live state exactly matches its recorded projection
    And the save slot digest remains D

  @scenario:runtime-persistence-unsupported-schema-rollback-001
  @requirement:runtime.persistence.unsupported-schema-rollback @criticality:critical
  @oracle:external-conformance @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:persistence-store
  Scenario: A structurally valid unsupported save schema rolls back atomically
    Given live state has a recorded typed projection
    And the save slot contains a structurally valid maximum-schema container with recorded digest D
    When I load the unsupported-schema save slot
    Then a typed unsupported-schema error identifies the maximum schema version
    And the live state exactly matches its recorded projection
    And the save slot digest remains D
