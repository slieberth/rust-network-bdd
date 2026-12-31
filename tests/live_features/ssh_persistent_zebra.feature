@ssh @zebra @persistent
Feature: Persistent Zebra-RS SSH session

  Scenario: Execute repeated routing commands and clean up at scenario end
    Given an SSH connection to "zebra-rs"
    Then the SSH connection should be ready
    When I execute command "show ip route"
    Then stdout should match "Codes:"
    When I execute command "show ip route"
    Then stdout should match "Codes:"
    And the SSH connection should be ready
