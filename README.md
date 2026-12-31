# Rust Network BDD — v0.2.0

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
- Native SSH adaptor using `router-connect-rs` v1.0.0 (Linux and Zebra-RS; live-qualified on Ubuntu ARM64)
- Regular expression, TextFSM and JSONPath analyzers
- Generic and data-table-driven validation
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

## SSH live tests

The SSH adaptor uses the Rust API (SessionManager, Hybrid completion, verified
echo, bounded session cleanup). Each command opens its own authenticated PTY.
Persistent sessions, additional vendor profiles and the YAML host dictionary
are follow-up work. No automatic privilege change or pager handling is enabled.

Live features are deliberately outside the default Cucumber test directory.
They require a dedicated authorized unencrypted lab key and independently
verified host fingerprint. Do not commit keys, passwords or sensitive output.
The existing stdout-based analyzers and Allure attachments are reused: use
only non-sensitive read-only commands in this initial lab suite. PTY output
is normalized CLI payload; stderr is not independently available and exit
code is `None` (never infer it from prompt detection).

Example for the existing Zebra-RS loopback lab on the Ubuntu VM:

```bash
export BDD_SSH_HOST=127.0.0.1
export BDD_SSH_PORT=2222
export BDD_SSH_USERNAME=tester
export BDD_SSH_KEY="$HOME/.ssh/bdd_lab_ed25519"
export BDD_SSH_FINGERPRINT="$(sudo docker exec zebra-ssh-lab \
  ssh-keygen -lf /etc/ssh/hostkeys/ssh_host_ed25519_key.pub | awk '{print $2}')"

BDD_SSH_LIVE=1 cargo test --locked --test cucumber -- --tags @zebra
```

For Ubuntu/OpenSSH, set the corresponding port, authorized user and trusted
host fingerprint, then use `--tags @linux`. Set `BDD_SSH_LIVE=1` only for
these live tests. The default `cargo test --locked --test cucumber` remains
offline. Run `cargo test --locked --lib` for local adapter validation tests.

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
- [x] TextFSM analyzer
- [ ] MiniJinja macro processing
- [x] Data table driven validation
- [x] JSONPath analyzer
- [x] SSH adaptor (one authenticated session per command)
- [ ] Persistent SSH sessions
- [ ] YAML host dictionary
- [ ] Structured JSON result model
- [ ] Web user interface
- [x] GitHub Actions integration

## Project Status

Release 0.2.0 includes the initial native SSH adaptor. Qualification:
GitHub Actions locked build, 3 library tests, 17 offline scenarios (69 steps);
Ubuntu ARM64 lab regression and live tests with Zebra-RS (1 scenario, 4 steps)
and Ubuntu/OpenSSH (1 scenario, 3 steps), reported on 2026-12-31.
Allure attachments were generated for both live tests.

The interactive PTY does not expose a reliable per-command POSIX exit status.
Persistent SSH sessions, YAML host configuration, additional vendor profiles
and HTTP REST remain follow-up work.

## Author

Stefan Lieberth
