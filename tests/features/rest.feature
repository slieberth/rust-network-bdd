@rest
Feature: Native HTTP REST validation

  Scenario: Validate a JSON status response
    Given a mock REST adaptor returning 200
    When I send a GET request to "/api/status"
    Then the HTTP status code should be 200
    And the HTTP response header "content-type" should be "application/json"
    And the HTTP response body should match "running"
    And JSONPath "$.status" should be "running"
    When I parse the HTTP response as JSON
    Then JSONPath "$.status" should contain 1 results

  Scenario: Send JSON using POST
    Given a mock REST adaptor returning 201
    And REST request header "accept" is "application/json"
    And the REST JSON body is '{"name":"r1"}'
    When I send a POST request to "/api/devices"
    Then the HTTP status code should be 201
    And JSONPath "$.name" should be "r1"

  Scenario: Negative HTTP status is a valid response
    Given a mock REST adaptor returning 404
    When I send a GET request to "/missing"
    Then the HTTP status code should be 404
