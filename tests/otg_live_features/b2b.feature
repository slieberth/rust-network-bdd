@otg @otg_live
Feature: Dedicated OTG back-to-back lab

  Scenario: Verify finite lossless traffic on two dedicated test ports
    Given an OTG adaptor for "otg"
    When I read the OTG version
    And I configure OTG back-to-back ports "localhost:5555" and "localhost:5556"
    And I start OTG flow "b2b"
    And I wait for OTG flow "b2b" to finish 1000 frames within 30 seconds
    Then OTG flow should have transmitted 1000 frames and received 1000 frames
    When I read OTG port metrics for "tx" and "rx"
    Then OTG port "tx" should have transmitted at least 1000 frames
    And OTG port "rx" should have received at least 1000 frames
    When I stop OTG traffic
