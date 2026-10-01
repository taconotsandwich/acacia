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
    Then the package global.json selects SDK 10.0.401 with rollForward disable
    And the managed SDK distribution received exactly 0 requests
    And the Acacia SDK cache contains exactly 0 published installations

  @scenario:managed-sdk-provision-001
  @requirement:managed.sdk.acacia-owned-provisioning @criticality:critical
  @oracle:state-transition @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cli-process
  Scenario: Repeated managed fixture builds share one verified Acacia-owned SDK
    Given an empty scenario-owned Acacia SDK cache
    And a poison dotnet is first on the retained CLI PATH
    And the reviewed host SDK archive reports version 10.0.401
    When the retained Acacia CLI builds the reviewed managed fixture project
    And the managed SDK distribution goes offline
    And the retained Acacia CLI builds the reviewed managed fixture project again
    Then the reviewed SDK archive was requested exactly once
    And one complete SDK installation is published in the Acacia cache
    And every managed host invocation uses the same canonical cached executable
    And every managed host invocation has DOTNET_ROOT set to the cached SDK root
    And the poison dotnet was invoked exactly 0 times

  @scenario:managed-sdk-rejection-001
  @requirement:managed.sdk.untrusted-archive-rejection @criticality:critical
  @oracle:reference-model @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cli-process
  Scenario Outline: An untrusted managed SDK archive is rejected before publication
    Given an empty scenario-owned Acacia SDK cache
    And a poison dotnet is first on the retained CLI PATH
    And the reviewed host SDK archive has <mutation>
    When the retained Acacia CLI builds the reviewed untrusted managed fixture project
    Then managed SDK provisioning rejects it as <error_class>
    And the Acacia SDK cache contains exactly 0 published installations
    And the fixture escape path contains exactly 0 entries
    And the SDK cache contains exactly 0 partial staging artifacts
    And the poison dotnet was invoked exactly 0 times

    Examples:
      | case_id          | mutation                    | error_class       |
      | sha512-mismatch  | a mismatched SHA-512        | checksum-mismatch |
      | path-traversal   | a parent traversal entry    | archive           |
      | version-mismatch | reported version 10.0.301   | invalid-install   |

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
