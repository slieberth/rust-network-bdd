@generated @bgp @cisco @ssh
Feature: BGP sessions on R1

  Scenario Outline: Neighbor <neighbor> is established in AS <asn>
    Given an SSH adaptor for "R1"
    When I execute command "show ip bgp neighbors <neighbor>"
    Then stdout should match "BGP neighbor is <pattern>, +remote AS <asn>,"
    And stdout should match "BGP state = Established"

    Examples:
      | neighbor  | pattern         | asn   |
      | 192.0.2.1 | 192[.]0[.]2[.]1 | 65002 |
      | 192.0.2.2 | 192[.]0[.]2[.]2 | 65003 |
