Feature: Deterministic network replication

  @scenario:runtime-network-loopback-replication-001
  @requirement:runtime.network.loopback-replication @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:network @adapter:runtime-play @adapter:loopback
  Scenario: One deterministic loopback tick applies exactly one reviewed component delta
    Given one mapped server and client entity with an exact Health component
    When the server changes Health and I pump exactly 1 deterministic loopback tick
    Then the client retains exactly 1 entity mapping
    And the client contains the exact changed Health component
    And no unrelated applied message is observed
