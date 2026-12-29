@regex
Feature: RegEx Analyzer

  Scenario: Validate a greeting
    Given a local shell adaptor
    When I execute command "echo Hello TestExecutor"
    Then stdout should match "Hello.*"
    And stdout should not match "Goodbye"

  Scenario: Validate a numeric value
    Given a local shell adaptor
    When I execute command "echo 42"
    Then stdout should match "^[0-9]+"
    And stdout should not match "[a-zA-Z]"

  Scenario: Validate simulated BGP session output
    Given a local shell adaptor
    When I execute command "echo 'BGP state = Established'"
    Then stdout should match "BGP state.*Established"
    And stdout should not match "Idle|Active"