@otg @otg_rate_window_live
Feature: Dedicated OTG rate window lab

  Scenario: Validate five active receive-rate observations and final loss
    Given an OTG adaptor for "otg"
    When I configure OTG back-to-back ports "localhost:5555" and "localhost:5556" with 10000 frames at 1000 pps and 256 bytes
    And I start OTG flow "b2b"
    And I collect 5 OTG rate samples for flow "b2b" every 500 ms within 8 seconds
    Then every OTG rate sample should have RX rate at least 800 pps
    And every OTG rate sample should have RX rate at least 1600000 bps
    When I wait for OTG flow "b2b" to finish 10000 frames within 30 seconds
    Then OTG flow should have transmitted 10000 frames and received 10000 frames
    And OTG flow loss should be at most 0 basis points
    When I stop OTG traffic
