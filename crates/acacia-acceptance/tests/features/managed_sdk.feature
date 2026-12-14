Feature: Acacia-owned managed SDK

  Background:
    Given the local fixture directory managed_sdk

  @scenario:managed-sdk-project-pin-001
  @requirement:managed.sdk.project-pin @criticality:required
  @oracle:structural-inspection @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cli-process
  Scenario: A new C# package pins the exact Acacia SDK without downloading it
    Given an empty scenario-owned Acacia SDK cache
    When the retained Acacia CLI scaffolds the reviewed C# package
    Then the package global.json selects SDK 10.0.403 with rollForward disable
    And the managed SDK distribution received exactly 0 requests
    And the Acacia SDK cache contains exactly 0 published installations

  @scenario:managed-sdk-rust-inert-001
  @requirement:managed.sdk.rust-project-inert @criticality:required
  @oracle:structural-inspection @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cli-process
  Scenario: A Rust-only project never requests or provisions a managed SDK
    Given an empty scenario-owned Acacia SDK cache
    And the managed SDK distribution is unavailable
    When the retained Acacia CLI scaffolds an asset-free Rust-only project and reaches the managed-source absence boundary
    Then the Rust-only project has no managed SDK pin
    And the managed SDK distribution received exactly 0 requests
    And the Acacia SDK cache contains exactly 0 published installations
