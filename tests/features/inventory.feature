@inventory
Feature: YAML inventory resolution
  Scenario: Resolve a router with a host-specific port and Vault reference
    Given an inventory file "inventory/lab.example.yml"
    When I resolve inventory host "zebra-rs"
    Then the inventory host should use port 2222
    And the inventory host platform should be "zebra-rs"
    And the inventory credential provider should be "vault"

  Scenario: Resolve a Linux host with inherited port and environment reference
    Given an inventory file "inventory/lab.example.yml"
    When I resolve inventory host "linux"
    Then the inventory host should use port 22
    And the inventory host platform should be "linux"
    And the inventory credential provider should be "environment"
