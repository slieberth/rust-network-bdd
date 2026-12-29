# Rust Network BDD

[![CI](https://github.com/slieberth/rust-network-bdd/actions/workflows/ci.yml/badge.svg)](https://github.com/slieberth/rust-network-bdd/actions/workflows/ci.yml)

A Rust-based Behavior-Driven Development (BDD) framework
for network test automation.

The project combines Gherkin-based test specifications
with modular network adaptors, output analyzers and
interactive Allure reporting.

## Features

- Cucumber/Gherkin test execution
- Parameterized test scenarios
- Modular adaptor architecture
- LocalShell adaptor
- Regular expression analyzer
- Interactive Allure reporting
- Inline CLI output attachments
- Command, stdout, stderr and exit code capture

## Architecture

```mermaid
flowchart LR
    A[Gherkin Features] --> B[Cucumber Runner]
    B --> C[Adaptors]
    C --> D[Command Output]
    D --> E[Analyzers]
    E --> F[Test Results]
    D --> G[Attachments]
    F --> H[Allure Report]
    G --> H
```

## Example

```gherkin
@regex
Feature: BGP validation

  Scenario: Validate simulated BGP session output
    Given a local shell adaptor
    When I execute command "echo 'BGP state = Established'"
    Then stdout should match "BGP state.*Established"
    And stdout should not match "Idle|Active"
```

## Installation

### Prerequisites

- Rust and Cargo
- Node.js and npm
- Linux

### Install Dependencies

```bash
npm ci
cargo build
```

## Test Execution

Execute all scenarios:

```bash
cargo test --test cucumber
```

Execute selected scenarios using tags:

```bash
cargo test --test cucumber -- --tags "@regex"
```

## Allure Reporting

Generate the report:

```bash
npx allure generate allure-results --clean
```

Open the report:

```bash
npx allure open --port 8088
```

The Allure report provides:

- Interactive scenario and step visualization
- Individual test results
- Execution times
- Feature and tag filtering
- Inline CLI output attachments
- Attachment download and copy functionality

## Roadmap

- [x] Cucumber Hello World
- [x] Parameterized tests
- [x] LocalShell adaptor
- [x] RegEx analyzer
- [x] Allure reporting
- [x] Inline CLI attachments
- [ ] TextFSM analyzer
- [ ] MiniJinja macro processing
- [ ] SSH adaptor
- [ ] YAML host dictionary
- [ ] Structured JSON result model
- [ ] Web user interface
- [ ] GitHub Actions integration

## Project Status

Early development and proof of concept.

The project explores the use of Rust and Behavior-Driven
Development for modular network test automation.

## Author

Stefan Lieberth
