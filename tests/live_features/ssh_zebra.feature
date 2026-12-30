@ssh @zebra
Feature: Zebra-RS CLI execution

  Scenario: Validate the IPv4 routing table over SSH
    Given an SSH adaptor for "zebra-rs"
    When I execute command "show ip route"
    Then stdout should match "Codes:"
    And stdout should not match "% No such command"
