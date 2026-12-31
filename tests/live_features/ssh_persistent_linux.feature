@ssh @linux @persistent
Feature: Persistent Linux SSH session

  Scenario: Reuse the same shell and close explicitly
    Given an SSH connection to "linux"
    Then the SSH connection should be ready
    When I execute command "export BDD_PERSISTENT_PROBE=rust-bdd-session"
    And I execute command "printenv BDD_PERSISTENT_PROBE"
    Then stdout should be "rust-bdd-session"
    And the SSH connection should be ready
    When I close the SSH connection
    Then the SSH connection should be closed
