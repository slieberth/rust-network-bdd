@otg @otg_latency
Feature: OTG latency instrumentation

  Scenario: Validate backend latency values after a finite flow
    Given a latency mock OTG adaptor
    When I configure OTG back-to-back ports "localhost:5555" and "localhost:5556" with 2000 frames at 1000 pps and 256 bytes with latency enabled
    And I start OTG flow "b2b"
    And I wait for OTG flow "b2b" to finish 2000 frames within 30 seconds
    Then OTG flow should have transmitted 2000 frames and received 2000 frames
    When I read OTG latency for completed flow "b2b"
    Then OTG minimum latency should be at most 1000 ns
    And OTG average latency should be at most 2000 ns
    And OTG maximum latency should be at most 5000 ns
    When I stop OTG traffic
