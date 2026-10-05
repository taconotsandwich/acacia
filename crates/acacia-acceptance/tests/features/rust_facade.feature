Feature: Rust facade consumption

  Background:
    Given the local fixture project rust_facade

  @scenario:rust-facade-core-001
  @requirement:rust.facade.core-only @criticality:required
  @oracle:structural-inspection @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cargo-process
  Scenario: A core-only Rust crate uses Acacia through one dependency
    Given the facade probe disables defaults and selects no optional package features
    And the core probe imports App, ECS, assets, nodes, and mathematics only through acacia
    When retained Cargo builds and runs the facade probe
    Then the probe reports the exact reviewed core sentinel
    And acacia is the probe's only direct first-party dependency
    And the core dependency closure contains no optional facade package, authoring lane, editor crate, or C# scripting host

  @scenario:rust-facade-default-001
  @requirement:rust.facade.default-selection @criticality:required
  @oracle:structural-inspection @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cargo-process
  Scenario: The default facade exposes the existing windowed 3D lane
    Given the facade probe keeps the acacia default features
    And the default probe composes existing input, window, and rendering3d APIs through acacia
    When retained Cargo builds the facade probe
    Then the default facade feature closure matches the reviewed windowed 3D projection
    And every linked first-party implementation belongs to an existing engine crate

  @scenario:rust-facade-dimension-001
  @requirement:rust.facade.dimension-isolation @criticality:required
  @oracle:structural-inspection @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cargo-process
  Scenario Outline: A dimension-specific facade selection stays isolated
    Given the facade probe disables defaults and selects <features>
    When retained Cargo builds the reviewed <dimension> facade probe
    Then every probe import resolves only through acacia
    And the dependency closure contains <required>
    And the dependency closure excludes <forbidden>

    Examples:
      | case_id       | dimension | features                           | required                           | forbidden                          |
      | dimension-2d  | 2D        | acacia-rendering2d,acacia-physics2d   | acacia-rendering2d,acacia-physics2d   | acacia-rendering3d,acacia-physics3d   |
      | dimension-3d  | 3D        | acacia-rendering3d,acacia-physics3d   | acacia-rendering3d,acacia-physics3d   | acacia-rendering2d,acacia-physics2d   |

  @scenario:rust-facade-prerequisites-001
  @requirement:rust.facade.package-prerequisites @criticality:required
  @oracle:reference-model @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cargo-process
  Scenario Outline: A high-level facade feature activates its reviewed prerequisites
    Given the facade probe disables defaults and selects <feature>
    When retained Cargo resolves the facade probe
    Then its activated facade prerequisite set is exactly <prerequisites>
    And no authoring, editor, internal runtime, or C# scripting feature is activated

    Examples:
      | case_id       | feature              | prerequisites                       |
      | tilemap       | acacia-tilemap       | acacia-core,acacia-rendering,acacia-rendering2d                                              |
      | light2d       | acacia-lighting2d    | acacia-core,acacia-rendering,acacia-rendering2d                                              |
      | terrain       | acacia-terrain3d     | acacia-core,acacia-post,acacia-rendering,acacia-rendering3d                                  |
      | cloth         | acacia-cloth         | acacia-core,acacia-physics3d,acacia-post,acacia-rendering,acacia-rendering3d                 |
      | graph         | acacia-graph         | acacia-core,acacia-input,acacia-rendering,acacia-ui,acacia-window                         |
      | video         | acacia-video         | acacia-audio,acacia-core,acacia-input,acacia-rendering,acacia-ui,acacia-window            |
      | timeline      | acacia-timeline      | acacia-animation3d,acacia-audio,acacia-core,acacia-tweening                            |
      | particles2d   | acacia-particles2d   | acacia-core,acacia-rendering,acacia-rendering2d                                              |
      | particles3d   | acacia-particles3d   | acacia-core,acacia-post,acacia-rendering,acacia-rendering3d                                  |

  @scenario:rust-facade-surface-001
  @requirement:rust.facade.complete-surface @criticality:required
  @oracle:structural-inspection @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cargo-process
  Scenario: Every facade module exposes an existing engine API
    Given the facade probe enables every declared facade feature
    And the complete probe imports one reviewed existing public symbol from every facade module
    When retained Cargo builds the facade probe
    Then every reviewed facade import compiles without a direct underlying engine dependency
    And acacia remains the probe's only direct first-party dependency
    And the dependency graph contains no facade-owned replacement implementation
    And the dependency graph contains no authoring, editor, or C# scripting host dependency

  @scenario:rust-facade-dual-dimension-001
  @requirement:rust.facade.dual-dimension-runtime @criticality:required
  @oracle:metamorphic @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:cargo-process
  Scenario: One facade-only application runs 2D and 3D physics independently
    Given the facade probe enables acacia-physics2d and acacia-physics3d
    And the dual-dimension probe creates one reviewed dynamic body in each physics world
    When retained Cargo builds and runs the facade probe for 60 simulation updates
    Then both bodies fall below their reviewed authored height
    And their fall distances agree within 0.1 world units
    And neither physics world contains the other dimension's body
