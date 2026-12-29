@parameterized
Feature: Parameterized Hello World

  Scenario Outline: Generate individual greetings

    Given my name is "<name>"
    When I generate a greeting
    Then the greeting should be "<greeting>"

    Examples:
      | name    | greeting       |
      | Stefan  | Hello Stefan!  |
      | Richard | Hello Richard! |
      | Gergely | Hello Gergely! |
      | Balazs  | Hello Balazs!  |
