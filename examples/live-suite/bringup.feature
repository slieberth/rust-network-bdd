# Adapt to your authorized lab; never run the OTG scenario on shared ports.
Feature: Network lab bring-up

  @lab_ssh
  Scenario: Inspect the Zebra-RS routing table
    Given an SSH connection to "zebra-rs"
    When I execute command "show ip route"
    Then stdout should match "Codes:"
    When I close the SSH connection
    Then the SSH connection should be closed

  @lab_rest
  Scenario: Verify the configured lab HTTP endpoint
    Given a REST adaptor for "lab-api"
    When I send a GET request to "/"
    Then the HTTP status code should be 200

  @lab_otg
  Scenario: Verify finite lossless traffic on dedicated OTG ports
    Given an OTG adaptor for "otg"
    When I read the OTG version
    And I configure OTG back-to-back ports "localhost:5555" and "localhost:5556"
    And I start OTG flow "b2b"
    And I wait for OTG flow "b2b" to finish 1000 frames within 30 seconds
    Then OTG flow should have transmitted 1000 frames and received 1000 frames
    When I stop OTG traffic
