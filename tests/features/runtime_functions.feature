@runtime_functions
Feature: Typed runtime functions and expressions

  Scenario: Calculate exact counters and use results in existing steps
    Given runtime variable resolution is enabled
    And runtime variable "tx" is JSON "2000"
    And runtime variable "rx" is JSON "1995"
    When I call runtime function "subtract" with JSON arguments '[{"var":"tx"},{"var":"rx"}]' into "lost"
    Then runtime variable "lost" should equal JSON "5"
    When I evaluate runtime expression '{"call":"multiply","args":[{"var":"lost"},2]}' into "double_loss"
    Then runtime variable "double_loss" should equal JSON "10"
    And runtime template "lost=${lost}, double=${double_loss}" should resolve to "lost=5, double=10"
    When I call runtime function "loss_basis_points_ceil" with JSON arguments '[{"var":"tx"},{"var":"rx"}]' into "loss_bps"
    Then runtime variable "loss_bps" should equal JSON "25"

  Scenario: Transform a captured CLI value with nested functions
    Given runtime variable resolution is enabled
    And a local shell adaptor
    When I execute command "echo 'state=  established  '"
    And I save stdout regex "state=(.*)" group 1 as runtime variable "state"
    And I evaluate runtime expression '{"call":"upper","args":[{"call":"trim","args":[{"var":"state"}]}]}' into "normalized"
    Then runtime variable "normalized" should equal JSON '"ESTABLISHED"'
    When I execute command "echo 'state=${normalized}'"
    Then stdout should be "state=ESTABLISHED"

  Scenario: Calculate IPv4 membership and validate typed results
    Given runtime variable "peer" is "192.0.2.1"
    And runtime variable "prefix" is "192.0.2.0/24"
    When I call runtime function "ipv4_in_subnet" with JSON arguments '[{"var":"peer"},{"var":"prefix"}]' into "member"
    Then runtime variable "member" should equal JSON "true"
    When I call runtime function "ipv4_in_subnet" with JSON arguments '[{"var":"peer"},"192.0.3.0/24"]' into "member"
    Then runtime variable "member" should equal JSON "false"
    When I call runtime function "to_integer" with JSON arguments '["18446744073709551615"]' into "counter"
    Then runtime variable "counter" should equal JSON "18446744073709551615"

  Scenario: Function outputs are isolated and string literals are not expanded
    Then runtime variable "lost" should be undefined
    When I evaluate runtime expression '{"call":"concat","args":["literal=","${missing}"]}' into "literal"
    Then runtime variable "literal" should equal JSON '"literal=${missing}"'
    And runtime template "${literal}" should resolve to "literal=${missing}"
