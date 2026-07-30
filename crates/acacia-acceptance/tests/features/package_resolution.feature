Feature: Immutable local package resolution

  @scenario:package-diamond-resolution-001
  @requirement:packages.resolution.diamond @criticality:required
  @oracle:reference-model @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cli-process
  @capability:complete-descendant-containment
  Scenario: A local diamond resolves to one reviewed shared dependency
    Given an immutable local registry where c11-alpha and c11-beta depend on compatible c11-shared releases
    When the package CLI resolves, locks, caches, and checks out the diamond
    Then the graph and canonical lockfile contain exactly 1 reviewed highest-compatible c11-shared entry
    And every source identity, version, tag, commit, and dependency edge matches the reviewed graph
    And every owned cache and read-only checkout matches the reviewed files and commit identity

  @scenario:package-cycle-rejection-001
  @requirement:packages.resolution.cycle @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cli-process
  @capability:complete-descendant-containment
  Scenario: A local package cycle fails without publication
    Given local packages c11-cycle-a and c11-cycle-b form the directed cycle A to B to A
    When the package resolver resolves the cycle through the package CLI boundary
    Then a typed circular-dependency error names exactly c11-cycle-a, c11-cycle-b, c11-cycle-a
    And no lockfile, cache, checkout, or build artifact is created
    And the project and immutable registry inventories remain byte-for-byte unchanged
