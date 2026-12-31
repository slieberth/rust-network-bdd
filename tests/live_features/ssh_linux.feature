@ssh @linux
Feature: SSH Linux CLI execution

  Scenario: Execute a read-only Linux command over SSH
    Given an SSH adaptor for "linux"
    When I execute command "uname -s"
    Then stdout should be "Linux"
