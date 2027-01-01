@runtime_variables
Feature: Scenario-local runtime variables

  Scenario: Capture a CLI value and use it in another command
    Given runtime variable resolution is enabled
    And a local shell adaptor
    When I execute command "echo 'peer=192.0.2.1'"
    And I save stdout regex "peer=([0-9.]+)" group 1 as runtime variable "peer"
    Then runtime variable "peer" should equal JSON '"192.0.2.1"'
    When I execute command "echo 'neighbor ${peer}'"
    Then stdout should be "neighbor ${peer}"
    When I save stdout as runtime variable "line"
    Then runtime template "result=${line}" should resolve to "result=neighbor 192.0.2.1"
    When I remove runtime variable "line"
    Then runtime variable "line" should be undefined

  Scenario: Capture typed JSONPath values and reuse in validation tables
    Given runtime variable resolution is enabled
    And a local shell adaptor
    When I execute command "cat tests/data/bgp_summary.json"
    And I parse stdout as JSON
    And I save JSONPath "$.neighbors[0].asn" as runtime variable "asn"
    And I save JSONPath "$.neighbors[0].peer" as runtime variable "peer"
    Then runtime variable "asn" should equal JSON "65002"
    And the JSONPath results should satisfy
      | path                | operator | expected |
      | $.neighbors[0].asn  | equals   | ${asn}   |
      | $.neighbors[0].peer | equals   | ${peer}  |

  Scenario: Capture a TextFSM value and reuse it across adaptors
    Given runtime variable resolution is enabled
    And a local shell adaptor
    When I execute command "echo '192.0.2.1 65002 Established'"
    And I parse stdout using TextFSM template "tests/templates/bgp_summary.textfsm"
    And I save TextFSM record 0 field "NEIGHBOR" as runtime variable "peer"
    Then the TextFSM results should satisfy
      | record | field    | operator | expected |
      | 0      | NEIGHBOR | equals   | ${peer}  |
    Given a mock REST adaptor returning 200
    When I send a GET request to "/api/peers/${peer}"
    Then the HTTP status code should be 200
    And JSONPath "$.path" should be "/api/peers/${peer}"
    When I parse the HTTP response as JSON
    And I save JSONPath "$.status" as runtime variable "status"
    Then runtime variable "status" should equal JSON '"running"'
    And runtime variable "peer" should equal JSON '"192.0.2.1"'

  Scenario: A new World has no previous runtime values
    Then runtime variable "peer" should be undefined
    Given runtime variable "peer" is "other"
    And runtime variable "count" is JSON "18446744073709551615"
    Then runtime template "${peer}:${count}" should resolve to "other:18446744073709551615"

  Scenario: Shell expansion remains unchanged without opt-in
    Given a local shell adaptor
    And runtime variable "peer" is "runtime"
    When I execute command "peer=shell; echo ${peer}"
    Then stdout should be "shell"
    Given runtime variable resolution is enabled
    When I execute command "peer=shell; echo $${peer}"
    Then stdout should be "shell"
    When I execute command "echo ${peer}"
    Then stdout should be "runtime"
