Feature: Adaptor switches discard stale output
  Scenario: Previous stdout cannot pass an assertion on a new adaptor
    Given a local shell adaptor
    When I execute command "echo previous"
    Given a local shell adaptor
    Then stdout should be "previous"
