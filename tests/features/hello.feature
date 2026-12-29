@hello
Feature: Hello World

  Scenario: Generate a greeting

    Given my name is "Stefan"
    When I generate a greeting
    Then the greeting should be "Hello Stefan!"
