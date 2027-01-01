@otg @otg_advanced @runtime_variables @runtime_functions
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
    When I save completed OTG flow frames_tx as runtime variable "tx"
    And I save completed OTG flow frames_rx as runtime variable "rx"
    And I save completed OTG flow lost_frames as runtime variable "lost"
    Then runtime variable "tx" should equal JSON "2000"
    And runtime variable "rx" should equal JSON "1995"
    And runtime variable "lost" should equal JSON "5"
    When I call runtime function "loss_basis_points_ceil" with JSON arguments '[{"var":"tx"},{"var":"rx"}]' into "loss_bps"
    Then runtime variable "loss_bps" should equal JSON "25"
    When I stop OTG traffic
