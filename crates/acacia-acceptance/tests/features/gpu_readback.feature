Feature: Low-level GPU texture readback

  @scenario:gpu-quadrant-readback-001
  @requirement:render.gpu.quadrant-readback @criticality:required
  @oracle:reference-model @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:gpu @adapter:gpu-readback
  @capability:gpu @capability:complete-descendant-containment
  Scenario: An RGBA8 quadrant texture matches the independent CPU byte reference
    Given four reviewed 4-by-3 solid RGBA8 source textures and an empty 8-by-6 TextureStore target
    When the GPU adapter copies the sources into four target quadrants and captures tight and 256-byte-row readbacks
    Then both readbacks report the exact reviewed width, height, and row layout
    And every active RGBA8 pixel matches the independent CPU quadrant reference
    And the tight readback has no trailing byte and every padding byte in each padded row retains the sentinel value

  @scenario:gpu-resize-integrity-001
  @requirement:render.gpu.resize-integrity @criticality:required
  @oracle:reference-model @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:gpu @adapter:gpu-readback
  @capability:gpu @capability:complete-descendant-containment
  Scenario: Replacing a TextureStore target exposes no stale pre-replacement data
    Given a live 4-by-3 TextureStore target cleared red with recorded tight and padded readbacks
    When I release its handle, allocate a distinct 7-by-2 target, clear it blue, and capture tight and padded readbacks
    Then the released handle remains invalid and the replacement handle has a distinct identity
    And the replacement readbacks contain exactly 7 by 2 blue pixels
    And no old row, red pixel, or tight tail is observed, and every padding byte retains the staging sentinel
