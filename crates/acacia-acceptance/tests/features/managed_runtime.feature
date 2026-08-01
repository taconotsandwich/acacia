Feature: Managed runtime boundaries

  @scenario:managed-abi-marker-001
  @requirement:managed.runtime.abi-marker @criticality:critical
  @oracle:external-conformance @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:managed @adapter:managed-coreclr
  @capability:native-ffi @capability:dotnet @capability:complete-descendant-containment
  Scenario: Managed play reports the reviewed ABI marker from the real editor assembly
    Given the provenance-recorded real editor Acacia.Engine assembly
    When managed play initializes through the CoreCLR adapter
    Then the public handshake reports exactly MANAGED_ABI_V1 with the editor capability = 65537
    And the managed session reports ready
    And the resolved Acacia.Engine assembly path, length, and digest exactly match the recorded producer artifact

  @scenario:managed-lifecycle-001
  @requirement:managed.runtime.lifecycle @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @timestep:1/60 @randomness:none
  @environment:managed @adapter:managed-coreclr
  @capability:native-ffi @capability:dotnet @capability:complete-descendant-containment
  Scenario: A real managed script follows the reviewed two-frame self-destroy lifecycle
    Given one real managed lifecycle recorder whose script destroys itself after its second update
    When managed play runs exactly 2 fixed frames
    Then the lifecycle trace is exactly Awake, OnEnable, Start, Update(1), Update(2), OnDisable, OnDestroy
    And exactly 1 managed attachment is consumed
    And the managed session tears down before the fixture workspace is removed

  @scenario:managed-field-boundary-001
  @requirement:managed.runtime.field-boundary @criticality:required
  @oracle:external-conformance @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:managed @adapter:managed-coreclr
  @capability:native-ffi @capability:dotnet @capability:complete-descendant-containment
  Scenario: Managed scalar and string fields cross the public registration boundary exactly
    Given reviewed scalar and string fields on a real managed script
    When the managed script attaches through the exported transactional registration boundary
    Then the public managed result and native world contain the exact reviewed script identity, field identities, layout, and values
    And the wrong-layout and swapped-field-identity controls quarantine only the mismatched script while the missing-export control rejects before native mutation
