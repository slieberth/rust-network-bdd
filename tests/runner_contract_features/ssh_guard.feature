Feature: Named SSH endpoints require live opt-in
  Scenario: SSH must not contact a device without explicit opt-in
    Given an SSH adaptor for "linux"
