@textfsm
Feature: TextFSM Analyzer

  Scenario: Parse a simulated BGP neighbor table
    Given a local shell adaptor
    When I execute command "echo '192.0.2.1 65002 Established'; echo '192.0.2.2 65003 Idle'"
    And I parse stdout using TextFSM template "tests/templates/bgp_summary.textfsm"
    Then TextFSM should contain 2 records
    And TextFSM record 0 field "NEIGHBOR" should be "192.0.2.1"
    And TextFSM record 0 field "AS" should be "65002"
    And TextFSM record 0 field "STATE" should be "Established"
    And TextFSM record 1 field "NEIGHBOR" should be "192.0.2.2"
    And TextFSM record 1 field "STATE" should be "Idle"
