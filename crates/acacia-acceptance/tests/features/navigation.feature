Feature: Navigation query reference model

  @scenario:runtime-navigation-sub-unit-costs-001
  @requirement:runtime.navigation.sub-unit-area-costs @criticality:required
  @oracle:reference-model @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:navigation-query
  Scenario: Sub-unit area costs select the independent Dijkstra route
    Given a reviewed two-route navigation graph whose passable area costs are below one
    When I request a path through the public navigation query boundary
    Then its selected route equals the independently reconstructed Dijkstra route
    And its independently accumulated traversal cost equals the Dijkstra minimum
