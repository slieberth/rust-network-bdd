@otg @otg_rate_window
Feature: OTG bounded active rate window

  Scenario: Validate the minimum RX rate across multiple active samples
    Given a rate window mock OTG adaptor
    When I configure OTG back-to-back ports "localhost:5555" and "localhost:5556" with 3000 frames at 1000 pps and 256 bytes
    And I start OTG flow "b2b"
    And I collect 3 OTG rate samples for flow "b2b" every 250 ms within 5 seconds
    Then every OTG rate sample should have RX rate at least 900 pps
    And every OTG rate sample should have RX rate at least 1800000 bps
    When I wait for OTG flow "b2b" to finish 3000 frames within 30 seconds
    Then OTG flow should have transmitted 3000 frames and received 3000 frames
    And OTG flow loss should be at most 0 basis points
    When I stop OTG traffic
