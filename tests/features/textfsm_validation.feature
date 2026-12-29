@textfsm @textfsm_validation
Feature: Data Table Driven TextFSM Validation

  Scenario: Validate multiple BGP neighbor attributes

    Given a local shell adaptor

    When I execute command "echo '192.0.2.1 65002 Established'; echo '192.0.2.2 65003 Idle'"

    And I parse stdout using TextFSM template "tests/templates/bgp_summary.textfsm"

    Then the TextFSM results should satisfy
      | record | field    | operator         | expected      |
      | 0      | NEIGHBOR | equals           | 192.0.2.1     |
      | 0      | AS       | greater          | 65000         |
      | 0      | AS       | less             | 65535         |
      | 0      | AS       | greater or equal | 65002         |
      | 0      | STATE    | matches          | ^Established$ |
      | 1      | NEIGHBOR | equals           | 192.0.2.2     |
      | 1      | AS       | equals           | 65003         |
      | 1      | STATE    | equals           | Idle          |
      | 1      | STATE    | not match        | Established   |