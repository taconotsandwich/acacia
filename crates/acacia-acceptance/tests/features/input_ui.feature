Feature: Runtime input and semantic UI

  @scenario:runtime-input-frame-routing-001
  @requirement:runtime.input.frame-routing @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @timestep:1/60 @randomness:none
  @environment:headless @adapter:input-frame
  Scenario: Space routes only to Jump on the reviewed input frames
    Given Space is bound to Jump, Enter is bound to Unrelated, and input state is neutral
    When I drive neutral, Space press, Space held, Space release, and neutral across frames 1 through 5
    Then Jump phases are exactly Waiting, Performed, Performed, Canceled, and Waiting
    And Jump emits events exactly on frames 2, 3, and 4 with the reviewed values
    And Unrelated remains Waiting and emits no event on every frame

  @scenario:runtime-input-malformed-rollback-001
  @requirement:runtime.input.malformed-rollback @criticality:required
  @oracle:state-transition @independence:independently-derived
  @automation:automated @timestep:1/60 @randomness:none
  @environment:headless @adapter:input-frame
  Scenario: A malformed custom input payload is skipped without reaching input state
    Given a recorded input projection for the HandJoint custom value schema
    When I submit a HandJoint payload with a mismatched schema hash
    Then a typed malformed-input error is reported
    And devices, raw controls, actions, and pending events remain exactly unchanged while the frame advances

  @scenario:runtime-ui-semantic-hit-testing-001
  @requirement:runtime.ui.semantic-hit-testing @criticality:required
  @oracle:reference-model @independence:independently-derived
  @automation:automated @clock:none @randomness:none
  @environment:headless @adapter:semantic-ui
  Scenario Outline: Semantic UI dispatch matches the reviewed geometry and focus model
    Given the hand-authored <setup> semantic UI projection
    When I inject the reviewed <input> input sequence
    Then the exact reviewed dispatch result is <result>
    And every ineligible element satisfies <exclusion>

    Examples:
      | case_id           | setup                                                | input                                             | result                                      | exclusion                                             |
      | ancestor-clipping | clipped overflowing child above a background        | click at point 60,10                              | background receives exactly 1 activation    | overflowing child receives no activation              |
      | z-order           | high and low controls with overlapping geometry     | click at point 10,10                              | high control receives exactly 1 activation  | low control receives no activation                    |
      | disabled-state    | disabled control and one enabled peer                | click disabled control then click enabled peer    | enabled peer receives exactly 1 activation  | disabled control receives none and receives no focus  |
      | focus-routing     | two independently positioned focusable text inputs  | type A in first then type B in second              | first contains A and second contains B       | neither input receives the other input's text         |
