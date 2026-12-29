@localshell
Feature: LocalShell Adaptor

  Scenario: Execute a shell command

    Given a local shell adaptor
    When I execute command "echo Hello TestExecutor"
    Then stdout should be "Hello TestExecutor"
    And the exit code should be 0

  Scenario: Execute an arithmetic operation

    Given a local shell adaptor
    When I execute command "echo $((21 * 2))"
    Then stdout should be "42"
    And the exit code should be 0

  Scenario: Verify unsuccessful command execution

    Given a local shell adaptor
    When I execute command "exit 7"
    Then the exit code should be 7

  Scenario: Capture standard error

    Given a local shell adaptor
    When I execute command "echo Error >&2"
    Then stderr should be "Error"
    And the exit code should be 0
