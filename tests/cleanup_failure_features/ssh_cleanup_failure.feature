@ssh @linux @cleanup_failure
Feature: Cleanup on failed SSH scenario

  Scenario: Intentionally fail an assertion after opening an SSH connection
    Given an SSH connection to "linux"
    When I execute command "uname -s"
    Then stdout should be "INTENTIONAL_CLEANUP_TEST_FAILURE"
    When I close the SSH connection
