@otg @otg_advanced
Feature: Advanced finite OTG traffic validation

  Scenario: Validate parameterized traffic, active rates and a nonzero loss budget
    Given an advanced mock OTG adaptor
    When I configure OTG back-to-back ports "localhost:5555" and "localhost:5556" with 2000 frames at 500 pps and 256 bytes
    And I start OTG flow "b2b"
    And I sample active OTG flow "b2b" within 5 seconds
    Then OTG sampled RX rate should be at least 450 pps
    And OTG sampled RX rate should be at least 900000 bps
    When I wait for OTG flow "b2b" to finish 2000 frames within 30 seconds
    Then OTG flow should have transmitted 2000 frames and received 1995 frames
    And OTG flow loss should be at most 25 basis points
    When I stop OTG traffic
