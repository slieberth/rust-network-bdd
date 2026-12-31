@rest @rest_live
Feature: Authorized REST lab status check

  Scenario: GET the configured API origin
    Given a REST adaptor for "lab-api"
    When I send a GET request to "/"
    Then the HTTP status code should be 200
