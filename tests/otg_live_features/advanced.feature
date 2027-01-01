@otg @otg_advanced_live
Feature: Dedicated advanced OTG traffic lab

  Scenario: Validate a parameterized finite flow and active receive rates
    Given an OTG adaptor for "otg"
    When I configure OTG back-to-back ports "localhost:5555" and "localhost:5556" with 10000 frames at 1000 pps and 256 bytes
    And I start OTG flow "b2b"
    And I sample active OTG flow "b2b" within 8 seconds
    Then OTG sampled RX rate should be at least 100 pps
    And OTG sampled RX rate should be at least 100000 bps
    When I wait for OTG flow "b2b" to finish 10000 frames within 30 seconds
    Then OTG flow should have transmitted 10000 frames and received 10000 frames
    And OTG flow loss should be at most 0 basis points
    When I stop OTG traffic
