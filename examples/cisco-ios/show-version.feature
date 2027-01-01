@cisco @ssh @version
Feature: Cisco IOS XE version validation

  Scenario: Verify IOS XE 26.02.1 using an explicit SSH session
    Given an SSH connection to "R1"
    Then the SSH connection should be ready
    When I execute command "show version"
    Then stdout should match "Cisco IOS Software"
    And stdout should match "Version 26[.]02[.]1,"
    When I close the SSH connection
    Then the SSH connection should be closed

  Scenario: Verify IOS XE 26.02.1 using a one-shot SSH command
    Given an SSH adaptor for "R1"
    When I execute command "show version"
    Then stdout should match "Version 26[.]02[.]1,"
