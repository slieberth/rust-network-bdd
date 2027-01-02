@generated @bgp
Feature: BGP neighbor validation from captured JSON

  Background:
    Given a local shell adaptor
    When I execute command "cat tests/data/bgp_summary.json"
    And I parse stdout as JSON

  Scenario: Neighbor 192.0.2.1 is established with the required AS
    Then the JSONPath results should satisfy
      | path                                         | operator | expected    |
      | $.neighbors[?@.peer == '192.0.2.1'].state    | equals   | Established |
      | $.neighbors[?@.peer == '192.0.2.1'].asn      | equals   | 65002       |

  Scenario: Neighbor 192.0.2.1 is listed exactly once
    Then JSONPath "$.neighbors[?@.peer == '192.0.2.1']" should contain 1 results
