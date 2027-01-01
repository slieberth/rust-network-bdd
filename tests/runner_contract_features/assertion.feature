Feature: Failed assertions fail the runner
  Scenario: Intentional failure
    Given a local shell adaptor
    When I execute command "echo actual"
    Then stdout should be "different"
