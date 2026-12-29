@jsonpath
Feature: JSONPath Analyzer

  Scenario: Validate BGP neighbor attributes

    Given a local shell adaptor

    When I execute command "cat tests/data/bgp_summary.json"

    And I parse stdout as JSON

    Then the JSONPath results should satisfy

      | path                    | operator         | expected      |
      | $.neighbors[0].peer     | equals           | 192.0.2.1     |
      | $.neighbors[0].asn      | greater          | 65000         |
      | $.neighbors[0].asn      | less             | 65535         |
      | $.neighbors[0].state    | matches          | ^Established$ |
      | $.neighbors[0].prefixes | greater or equal | 100           |
      | $.neighbors[1].peer     | equals           | 192.0.2.2     |
      | $.neighbors[1].state    | equals           | Idle          |
      | $.neighbors[1].prefixes | equals           | 0             |

    And JSONPath "$.neighbors[*]" should contain 2 results


  Scenario: Validate BGP neighbors using JSONPath filters

    Given a local shell adaptor

    When I execute command "cat tests/data/bgp_summary.json"

    And I parse stdout as JSON

    Then the JSONPath results should satisfy

      | path                                       | operator | expected  |
      | $.neighbors[?@.state == 'Established'].peer | equals   | 192.0.2.1 |
      | $.neighbors[?@.state == 'Idle'].peer        | equals   | 192.0.2.2 |
      | $.neighbors[?@.prefixes > 100].asn          | equals   | 65002     |

    And JSONPath "$.neighbors[?@.state == 'Established']" should contain 1 results


  Scenario: Verify absence of a BGP neighbor

    Given a local shell adaptor

    When I execute command "cat tests/data/bgp_summary.json"

    And I parse stdout as JSON

    Then JSONPath "$.neighbors[?@.peer == '192.0.2.99']" should contain 0 results