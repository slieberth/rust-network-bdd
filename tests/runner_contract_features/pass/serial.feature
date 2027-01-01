@runner_contract
Feature: Custom features are serialized even with CLI concurrency

  Scenario: First exclusive use of a lab resource
    Given a local shell adaptor
    When I execute command "mkdir $BDD_CONTRACT_LOCK && sleep 0.3 && rmdir $BDD_CONTRACT_LOCK"
    Then the exit code should be 0

  Scenario: Second exclusive use of a lab resource
    Given a local shell adaptor
    When I execute command "mkdir $BDD_CONTRACT_LOCK && sleep 0.3 && rmdir $BDD_CONTRACT_LOCK"
    Then the exit code should be 0
