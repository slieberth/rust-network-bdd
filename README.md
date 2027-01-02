# network-bdd-rs — v1.1.1

[![CI](https://github.com/slieberth/network-bdd-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/slieberth/network-bdd-rs/actions/workflows/ci.yml)

**Behavior-driven network test automation in Rust**

A Rust-based Behavior-Driven Development (BDD) framework
for network test automation. Formerly known as `rust-network-bdd`.
Existing `BDD_*` environment variables, inventory formats and Vault configuration
remain compatible; no credential migration is required.

The project combines Gherkin-based test specifications
with modular network adaptors, output analyzers and
interactive Allure reporting.

## Use case and architecture

network-bdd-rs is designed for multivendor network testing, with a focus on
real network hardware and end-to-end service validation. Test engineers and
CI/CD pipelines execute Gherkin feature files against an authorized physical
or virtual lab. YAML inventories select the devices, API endpoints and
traffic controllers without embedding credentials in test specifications.

```mermaid
flowchart TD
    CLI["Network test engineer / CLI"] --> RUN["Cucumber BDD Runner"]
    CI["CI/CD - Jenkins / GitHub Actions"] --> RUN
    G["Network Test Features - Gherkin"] --> RUN

    RUN --> STEP["Rust Step Definitions"]
    INV["YAML Inventories"] --> STEP
    STEP <--> VAR["Runtime Variables<br/>Store, Resolver and Functions"]
    STEP <--> ANA["Output Analyzers<br/>Regex, TextFSM, JSONPath"]

    VAULT["HashiCorp Vault<br/>KV v2 Credential Store"] -->|Token or AppRole login and lookup| AUTH["Credential Providers"]
    ENV["Environment Credentials"] --> AUTH

    STEP --> SSH["SSH"]
    STEP --> REST["REST / HTTP"]
    STEP --> OTG["OTG"]
    STEP --> SHELL["Local Shell"]
    AUTH --> SSH
    AUTH --> REST
    AUTH --> OTG

    SSH --> DUT["Network Elements / Systems under Test"]
    REST --> DUT
    OTG --> TG["Traffic Generator"]
    TG <-->|Test traffic| DUT
    SHELL --> LAB["Local Lab Tools"]

    RUN --> JSON["Cucumber JSON<br/>Test Results and Attachments"]
    JSON --> ALLURE["Allure HTML Report"]
    ALLURE --> ARCHIVE["Interactive Report / HTML Archive"]
    JSON -.-> PDF["PDF Test Report - planned"]
    JSON -.-> XRAY["Jira / Xray - future"]
```

- **Execution:** Cucumber calls reusable Rust step definitions to access network
  elements over SSH or HTTP/REST, control OTG traffic generators, and run local
  lab tools. The steps validate device state, protocol behavior and traffic
  measurements.
- **Authentication:** inventory references resolve through environment or
  HashiCorp Vault credential providers. Vault KV v2 supplies username/password
  credentials using token or AppRole authentication; SSH keys or passwords can be referenced
  through the environment. REST and OTG share the same HTTP authentication
  mechanism.
- **Test data:** analyzers extract values from command output and JSON responses.
  Optional scenario-local typed runtime variables, template resolution and
  functions allow measured values to be reused in later steps. Prefer
  domain-specific Gherkin assertions when possible. Credentials and runtime
  test variables serve different purposes; never put secrets in feature files,
  runtime variables or report attachments.
- **Reporting:** Cucumber JSON is the machine-readable result format. Allure
  renders the interactive report, including supported test evidence and
  attachments. A static PDF export for formal test documentation is planned;
  Jira/Xray integration is deferred. No proprietary intermediate result
  format is required.

Solid arrows indicate current framework functionality and typical client/lab
connections; dashed arrows indicate planned reporting integrations. The
framework is invoked through the CLI; Jenkins and other CI systems can run
that CLI rather than requiring a separate execution REST API or web frontend.

## Features

- Cucumber/Gherkin test execution
- Parameterized test scenarios
- Modular adaptor architecture
- LocalShell adaptor
- Native HTTP/REST adaptor (reqwest, typed HTTP responses, named REST endpoints)
- Native OTG adaptor (parameterized finite traffic, control state, port/flow counters, active rate samples and exact loss thresholds)
- Native SSH adaptor using `router-connect-rs` v1.1.0 (Linux, Zebra-RS and Cisco IOS XE live-qualified)
- Scenario-scoped persistent SSH sessions with asynchronous cleanup
- Ansible-inspired YAML inventory and environment / HashiCorp Vault credential providers
- Regular expression, TextFSM and JSONPath analyzers
- Generic and data-table-driven validation
- Scenario-local typed runtime variables and opt-in template resolution
- Allow-listed runtime function dispatcher and typed nested expressions
- Interactive Allure reporting
- Inline CLI output attachments
- Command, stdout, stderr and exit code capture
- Custom feature suites, live endpoint opt-ins and isolated Allure result directories
- Static feature lint (`BDD_LINT=1`) that checks every step without executing it
- [AI-assisted test generation](#ai-assisted-test-generation) with a reviewable Claude Code skill

## Use Cases

Use Case 01 runs against an authorized real or virtual Cisco device. Follow
the [Quick Start](#quick-start) first to install the framework. Use Case 02
is an offline example if no network device is available.

### Use Case 01 — Cisco IOS XE: SSH login and software version validation

**Objective:** log in to a Cisco IOS XE device, execute `show version`,
verify the expected software version and close the SSH session. The second
scenario validates the same version via a one-shot SSH command.

**Validated environment:** Cisco IOL (IOS XE 26.02.1), Cisco Modeling Labs
2.11, Ubuntu 24.04.5 LTS x86_64. Both SSH modes passed the live qualification.

#### Feature file

[`examples/cisco-ios/show-version.feature`](examples/cisco-ios/show-version.feature)

```gherkin
@cisco @ssh @version
Feature: Cisco IOS XE version validation

  Scenario: Verify IOS XE 26.02.1 using an explicit SSH session
    Given an SSH connection to "R1"
    Then the SSH connection should be ready
    When I execute command "show version"
    Then stdout should match "Cisco IOS Software"
    And stdout should match "Version 26[.]02[.]1,"
    When I close the SSH connection
    Then the SSH connection should be closed

  Scenario: Verify IOS XE 26.02.1 using a one-shot SSH command
    Given an SSH adaptor for "R1"
    When I execute command "show version"
    Then stdout should match "Version 26[.]02[.]1,"
```

#### Configure the lab inventory

Connect the CML IOL management interface to the external connector so the
test workstation can reach the device via SSH. Use an authorized lab user
with SSH access to the EXEC prompt. Copy the example inventory only if
a private override does not already exist:

```bash
test -f inventory/ios.local.yml || cp inventory/ios.example.yml inventory/ios.local.yml
nano inventory/ios.local.yml
```

Replace the example IP address and fingerprint with the actual lab values.
Independently verify the device's SSH host-key fingerprint before connecting.
The inventory has this structure (illustrative values only):

```yaml
all:
  vars:
    adaptor: ssh
    platform: ios
    port: 22
    connect_timeout: 10
    prepare: true
  hosts:
    R1:
      host: 192.0.2.10
      host_fingerprint: "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
      credentials:
        provider: environment-password
        username_env: BDD_IOS_USERNAME
        password_env: BDD_IOS_PASSWORD
```

`prepare: true` opts in to session-local terminal preparation in both SSH
modes (`terminal length 0` and `terminal width 200`); it requires an EXEC
prompt and does not elevate privileges. Omit the field to disable preparation.
Vault KV v2 remains an alternative to the environment password provider.

#### Run the feature and view the result

```bash
export BDD_IOS_USERNAME=tester
read -rs -p "IOS password: " BDD_IOS_PASSWORD; echo
export BDD_IOS_PASSWORD
BDD_FEATURE_PATH=examples/cisco-ios/show-version.feature \
BDD_SSH_INVENTORY=inventory/ios.local.yml BDD_SSH_LIVE=1 \
BDD_ALLURE_RESULTS_DIR=lab-results/cisco-ios \
  cargo test --locked --test cucumber -- --tags @cisco
unset BDD_IOS_PASSWORD

npx --no-install allure generate lab-results/cisco-ios \
  --clean -o allure-report/cisco-ios
```

Expected for IOS XE 26.02.1: **2 scenarios, 10 steps, 2 CLI attachments**.
Adjust the expected version in a private copy of the feature for another
release. For a remote Linux host, serve the HTML report locally:

```bash
python3 -m http.server 8088 --bind 127.0.0.1 --directory allure-report
```

Then, in a terminal on the workstation (replace the login and host):

```bash
ssh -N -L 18088:127.0.0.1:8088 user@lab-host
```

Open `http://localhost:18088/cisco-ios/` in your workstation browser.
The report includes the CLI payload and scenario durations. Keep the private
inventory, passwords and sensitive reports out of Git. The sample live
feature is outside the default offline regression suite.

### Use Case 02 — Validate BGP output using a local shell

**Objective:** learn the Gherkin workflow and validate a BGP state using
positive and negative regular-expression assertions. This simulates CLI output;
it does not establish a real BGP session or need a router.

Run the included example by tag:

```bash
cargo test --locked --test cucumber -- --tags @regex
```

The feature uses these reusable steps:

```gherkin
@regex
Feature: BGP validation

  Scenario: Validate simulated BGP session output
    Given a local shell adaptor
    When I execute command "echo 'BGP state = Established'"
    Then stdout should match "BGP state.*Established"
    And stdout should not match "Idle|Active"
```

**Write your own test:** save the feature above as
`lab-features/bgp.feature` (create the directory first), then run it
independently of the bundled regression suite:

```bash
mkdir -p lab-features
# Save the Gherkin example as lab-features/bgp.feature before running:
run_dir="lab-results/$(date -u +%Y%m%dT%H%M%SZ)-bgp"
BDD_FEATURE_PATH=lab-features/bgp.feature \
BDD_ALLURE_RESULTS_DIR="$run_dir" \
cargo test --locked --test cucumber -- --tags @regex

npx --no-install allure generate "$run_dir" --clean -o "$run_dir/report"
npx --no-install allure open "$run_dir/report" --port 8088
```

User-owned feature files and per-run results in these directories are ignored
by Git. A failed assertion produces a nonzero process exit status.

### Continue with a live network lab

For the next steps, use authorized lab endpoints and private inventories.
Read the relevant guide:

- [Run your own network tests](#run-your-own-network-tests-v100)
- [SSH live tests](#ssh-live-tests) and [persistent SSH sessions](#persistent-ssh-sessions)
- [YAML inventory](#yaml-inventory-resolver) and [credential providers](#credential-providers)
- [HTTP/REST testing](#native-http--rest-adaptor-v070)
- [OTG traffic testing](#native-open-traffic-generator-otg-adaptor-v080)

Live tests require an explicit opt-in and trusted authentication material.
Never commit private keys, passwords, tokens or sensitive reports. Linux,
Zebra-RS and Cisco IOS XE (IOL 26.02.1) SSH profiles are currently qualified; other network operating systems
require separate qualification.

## Quick Start

Install and run network-bdd-rs on a Linux test workstation or server.
The following steps use Ubuntu 24.04 LTS and Bash. The first test run is
offline with respect to network devices: no CML instance, traffic generator,
SSH credentials or Vault server is required. Internet access is needed to
download the toolchains and project dependencies.

### 1. Install system dependencies

```bash
sudo apt update
sudo apt install -y git build-essential pkg-config libssl-dev \
  curl ca-certificates cmake clang jq
```

### 2. Install Rust and Cargo

Use the current stable Rust toolchain from [rustup](https://rustup.rs/).
The project uses Rust edition 2024; the original Ubuntu 24.04 Rust 1.75
package is too old. Accept the default rustup installation when prompted.

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
rustup default stable
rustc --version
cargo --version
```

### 3. Install Node.js 24 and npm

Node.js is used for Allure reporting. Node.js 24 is also used in CI.
Install it using [nvm](https://github.com/nvm-sh/nvm):

```bash
curl -fsSL https://raw.githubusercontent.com/nvm-sh/nvm/v0.40.7/install.sh | bash
export NVM_DIR="$HOME/.nvm"
source "$NVM_DIR/nvm.sh"
nvm install 24
nvm alias default 24
nvm use 24
node --version
npm --version
```

If Rust or Node is not found in a new terminal, reload the corresponding
environment script or open a fresh Bash login session.

### 4. Clone and build the framework

```bash
git clone https://github.com/slieberth/network-bdd-rs.git
cd network-bdd-rs
npm ci
cargo build --locked
```

Cargo fetches the pinned Rust dependencies, including
`router-connect-rs`. npm installs the locked Allure dependencies locally.
No separate installation of the SSH library or global Allure CLI is needed.

### 5. Verify the installation

Run from the repository root in a shell without live endpoint opt-ins or custom suite settings:

```bash
unset BDD_SSH_LIVE BDD_REST_LIVE BDD_OTG_LIVE BDD_SSH_CLEANUP_FAILURE
unset BDD_FEATURE_PATH BDD_ALLURE_RESULTS_DIR
cargo test --locked --lib
cargo test --locked --test cucumber
bash scripts/check-runner.sh
```

Reference results from the maintainer's Ubuntu 24.04.5 LTS x86_64 installation
on 2027-01-01 (v1.0.0, Rust/Cargo 1.101.0, Node.js 24.24.0, npm 11.21.3):

| Check | Result |
| --- | --- |
| Library tests | 71 passed, 0 failed, 1 intentionally ignored live Vault test |
| Cucumber tests | 15 features, 35 scenarios, 220 steps; all passed |
| Formatted Allure CLI attachments | 51 |
| Runner contract checks | 9/9 passed |

The runner contract includes deliberately failing scenarios and verifies that
the runner reports failures and enforces live endpoint guards correctly.
Its final summary should report all nine checks passed.

### 6. View the test report

```bash
npx --no-install allure generate allure-results --clean
npx --no-install allure open allure-report --port 8088
```

Open the URL printed by Allure in a browser. On a headless server, use an SSH
local port forward to reach the report from your workstation rather than
exposing it to the Internet. Cucumber JSON remains available in
`allure-results/cucumber.json`. See [Allure Reporting](#allure-reporting)
for report archiving and PDF limitations.

## SSH live tests

The SSH adaptor uses the Rust API (SessionManager, Hybrid completion, verified
echo, bounded session cleanup). Each command opens its own authenticated PTY.
The optional persistent-session adaptor below reuses the same PTY via
SessionRegistry. Both adaptors support YAML inventory and credential providers.
Cisco IOS XE supports explicitly opted-in terminal preparation via the inventory.
No automatic privilege change is enabled; other vendor profiles remain follow-up work.

Live features are deliberately outside the default Cucumber test directory.
They require dedicated authorized SSH credentials and an independently
verified host fingerprint. Do not commit keys, passwords or sensitive output.
The existing stdout-based analyzers and Allure attachments are reused: use
only non-sensitive read-only commands or ephemeral test-shell variables. PTY output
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

## Persistent SSH sessions

The existing `Given an SSH adaptor for "linux"` step still opens one session
per command. Use the new `Given an SSH connection to "linux"` step to hold a
single registry entry until explicit close or scenario teardown. The driver
and authentication are the same as for the one-shot adapter.

```gherkin
Given an SSH connection to "linux"
When I execute command "export BDD_PERSISTENT_PROBE=rust-bdd-session"
And I execute command "printenv BDD_PERSISTENT_PROBE"
Then stdout should be "rust-bdd-session"
When I close the SSH connection
Then the SSH connection should be closed
```

The shell-local variable demonstrates actual session continuity. The Zebra-RS
feature deliberately leaves the connection open for the asynchronous Cucumber
after hook, which cleans up each scenario even after failed steps. A cleanup
error fails the hook; there is no automatic command replay or reconnect.
The ready step checks the last confirmed state and idle expiry, not a fresh
network health check.

Set the same environment variables as for the corresponding live lab and run:

```bash
BDD_SSH_LIVE=1 cargo test --locked --test cucumber -- --tags '@linux and @persistent'
BDD_SSH_LIVE=1 cargo test --locked --test cucumber -- --tags '@zebra and @persistent'
```

For the intentional failure/cleanup check only (Linux lab configuration):
```bash
BDD_SSH_LIVE=1 BDD_SSH_CLEANUP_FAILURE=1 cargo test --locked --test cucumber -- --tags @cleanup_failure
```
Expect a **nonzero** exit, one failed assertion, the explicit close step skipped,
and a log entry `SSH scenario cleanup: closed 1 session(s)`. This test is
isolated from the normal offline and live feature directories.

Initial scope: one persistent SSH session per scenario, default 300-second
registry idle expiry, verified Hybrid completion, no implicit reconnect,
no automatic pager or privilege transitions. Asynchronous teardown is bounded
and cannot be guaranteed if the test process is forcibly terminated.

## YAML Inventory Resolver

The inventory module parses and validates an Ansible-inspired YAML subset
without opening network connections or accessing credentials.

```rust
use network_bdd_rs::inventory::Inventory;

let inventory = Inventory::from_file("inventory/lab.example.yml")?;
let host = inventory.resolve("zebra-rs")?;
assert_eq!(host.port, 2222);

```

See [inventory/lab.example.yml](inventory/lab.example.yml). It contains
fictional fingerprints and example addresses/ports; it is for offline tests,
not a usable SSH configuration. A local `inventory/lab.yml` or
`inventory/*.local.yml` is ignored by Git.

Supported schema: one root `all` group, nested `children`, group `vars`,
and `hosts` maps with optional per-host overrides (null means no overrides).
Group names are globally unique; hosts can belong to multiple groups.
Only documented connection fields and the Linux, Zebra-RS and IOS SSH profiles
are accepted. Credentials are atomic typed references: `vault` (mount/path),
`environment` (username/key environment variable names), or
`environment-password` (username/password environment variable names).
The optional `prepare` boolean defaults to false and may only be enabled for IOS.

Precedence: built-in defaults (SSH, port 22, timeout 10s), root vars, deeper
groups, then explicit host vars. Equal-depth groups or repeated host
definitions must agree on overlapping fields; even a higher-priority
override cannot silently hide an equal-priority conflict. The inventory
is fully validated before exposing any host. Duplicate YAML keys,
unknown fields, invalid values and unresolved required fields fail closed.

The resolver validates fingerprint syntax, not the authenticity of a
fingerprint. Independently verify real device fingerprints before connecting.
The inventory parser itself does not read tokens, environment credentials,
private keys or Vault. The credential provider and inventory-to-SSH bridge
below are available in v0.5.0.

```bash
cargo test --locked --lib inventory::
cargo test --locked --test cucumber -- --tags @inventory
# With dependencies already cached, enforce Cargo offline mode too:
cargo test --locked --offline --lib inventory::
cargo test --locked --offline --test cucumber -- --tags @inventory
```

## Credential providers

The object-safe async `CredentialProvider` resolves typed inventory references.
`EnvironmentCredentialProvider` reads the named username and key-path or
password environment variables without loading key files. `VaultCredentialProvider<B>` provides the
KV v2 lookup contract against an injected `VaultKv2Backend`, with mock coverage
for mount/path, password credentials and sanitized error mapping. The pinned
`vaultrs` 0.8.0 client now supplies `VaultrsBackend`, selected only for Vault
references. It reads KV v2 username/password fields, not private keys; no
fallback to environment credentials. Native AppRole login is available in
v0.6.0; automatic token renewal is not implemented.

`SshAdaptor::from_inventory` constructs an SSH adaptor from the resolved host
and the selected provider (validating connection metadata before resolving
credentials). Both one-shot and scenario-scoped sessions use the selected
private-key or password authentication. Passwords held by this framework are
wrapped with Zeroizing and debug output redacts credentials. The current
router-connect-rs API consumes an owned password String; memory held in the
transport or OS environment is outside that zeroization guarantee. CLI output
attachments are not secret filters; use only non-sensitive read-only commands.

The existing SSH Gherkin steps use the selected inventory if loaded through
`Given an inventory file "inventory/lab.yml"` or through the
`BDD_SSH_INVENTORY` environment variable. Otherwise the legacy BDD_SSH_*
configuration remains unchanged. Missing hosts or credentials in a selected
inventory are errors, never a fallback.

For a real environment-provider test, create an ignored inventory/lab.yml
with actual lab addresses, ports and independently verified fingerprints.
Use the environment provider in that file and point its username_env and
key_env at the existing lab variables. Do not use the fictitious example
fingerprints or Vault references for this live check.

```bash
cargo test --locked --lib credentials::
cargo test --locked --lib adaptors::ssh::
cargo test --locked --test cucumber
# Optional authorized Linux lab (requires actual inventory and lab key):
BDD_SSH_INVENTORY=inventory/lab.yml BDD_SSH_LIVE=1 \
  cargo test --locked --test cucumber -- --tags '@linux and @persistent'
```

### Native Vault KV v2 (token authentication by default)

Configure the Vault client through environment variables, not the inventory:

- `VAULT_ADDR`: HTTPS origin, e.g. `https://vault.example:8200` (no path).
- `BDD_VAULT_AUTH_METHOD`: `token` (default) or `approle`.
- `VAULT_TOKEN`: short-lived, minimally privileged token supplied securely in token mode.
- `VAULT_CACERT`: optional PEM CA bundle; replaces system roots if supplied.
- `VAULT_NAMESPACE`: optional Vault namespace.
- `BDD_VAULT_ALLOW_HTTP_LOOPBACK=1`: explicit local-only HTTP development
  exception for a literal loopback IP (127.0.0.1 or ::1), never a remote host.

TLS verification cannot be disabled; proxies and redirects are disabled.
Only KV v2 reads and AppRole login are implemented. Each request times out after 10 seconds
(5-second connect timeout). The two token copies owned by the client are
zeroized on drop; HTTP-library and OS environment copies are outside that
guarantee. Upstream tracing is muted during the Vault request; framework
errors contain fixed categories instead of raw Vault error bodies.
Do not enable HTTP/debug traffic logs around real secrets. Never commit tokens.

For an isolated read test, use an existing authorized KV v2 secret that
contains string fields username and password. The following example does
not print either field:

```bash
export VAULT_ADDR=https://vault.example:8200
export BDD_VAULT_AUTH_METHOD=token
# For a private CA, set VAULT_CACERT to its verified PEM file.
read -rs -p 'Vault token: ' VAULT_TOKEN; echo
export VAULT_TOKEN
export BDD_VAULT_MOUNT=secret
export BDD_VAULT_PATH=network/linux
cargo test --locked --lib credentials::native_vault::tests::live_kv2_credentials -- --ignored
```

For a Vault-to-SSH test, use an ignored inventory file with real host,
port, platform and verified fingerprint; replace the credential reference:

```yaml
credentials:
  provider: vault
  mount: secret
  path: network/linux
```

Then run the existing explicit live test through the inventory:

```bash
BDD_SSH_INVENTORY=inventory/lab.yml BDD_SSH_LIVE=1 \
  cargo test --locked --test cucumber -- --tags '@linux and @persistent'
unset VAULT_TOKEN
```

### AppRole authentication (v0.6.0)

Keep the same YAML inventory and Vault transport settings. Explicitly select
AppRole and provide both IDs through the process environment:

```bash
export BDD_VAULT_AUTH_METHOD=approle
unset VAULT_TOKEN
read -rs -p 'Vault Role ID: ' VAULT_ROLE_ID; echo
read -rs -p 'Vault Secret ID: ' VAULT_SECRET_ID; echo
export VAULT_ROLE_ID VAULT_SECRET_ID
# Optional custom AppRole auth mount (default: approle):
# export BDD_VAULT_APPROLE_MOUNT=bdd-auth
export BDD_VAULT_MOUNT=secret
export BDD_VAULT_PATH=network/linux
cargo test --locked --lib credentials::native_vault::tests::live_kv2_credentials -- --ignored
unset VAULT_ROLE_ID VAULT_SECRET_ID BDD_VAULT_AUTH_METHOD
```

The server administrator must provision a minimally privileged AppRole, with
finite token TTL, appropriate SecretID TTL and sufficient permitted logins.
On each logical credential lookup the native client logs in at
`/v1/auth/<mount>/login`, then reads KV v2 with the issued token. It never reads
the static token in AppRole mode; a failed login cannot fall back. The
framework clears its token copies after the read (also on cancellation);
server-side tokens are not revoked by the framework; use short TTLs.
No token cache, automatic renewal, response wrapping, or server-side revocation
is implemented in v0.6.0. RoleID and SecretID are held in
zeroizing strings; upstream library and environment copies are outside that
guarantee. Use verified TLS outside the explicitly enabled loopback lab.

The example credentials in tests are fictitious. The native client tests
use a mock HTTP server bound only to loopback; the explicit ignored live
test is not part of CI. No real Vault or SSH server is required for CI.

## Native HTTP / REST adaptor (v0.7.0)

The native reqwest adaptor reuses the existing async Rust stack. HTTP is not
a CLI transport: the typed response contains a status code, headers and a
UTF-8 body, including non-2xx responses. No shell command or external curl
process is used. Supported methods: GET, POST, PUT, PATCH, DELETE, HEAD, OPTIONS.

REST endpoints use a separate strictly validated named YAML inventory to
preserve the existing SSH inventory contract. See
[inventory/rest.example.yml](inventory/rest.example.yml); copy it to
`inventory/rest.local.yml` (ignored by Git). The endpoint base URL must be an
origin only, with no userinfo, query or fragment. Request paths must begin with
a single slash and stay on the selected origin. Defaults: 10 second request
timeout, at most 5 seconds to connect, 1 MiB request and response body limits,
no proxies, no automatic redirects or application-level retries. TLS
verification is mandatory for HTTPS; optionally provide a PEM CA bundle
via `ca_cert` (replaces default roots). HTTP is disabled unless
`allow_http: true` is set. Authenticated HTTP is limited to literal loopback
IPs; use verified HTTPS for real credentials. Remote lab HTTP is permitted
only with the endpoint's `type: none` authentication. Never place secrets
in request URLs, headers or bodies of cleartext requests.

Select exactly one auth type per endpoint:
- `none`: no credentials.
- `basic-env`: username_env and password_env name environment variables.
- `bearer-env`: token_env names an environment variable.
- `basic-vault`: mount and path refer to Vault KV v2 username/password.
  Reuses the existing Vault provider, including token or AppRole mode.
  No implicit credential fallback. Vault bearer tokens and arbitrary secret
  fields are follow-up work.

No passwords/tokens in YAML, feature files, command lines or logs.
Credential strings held by the adaptor are zeroized; transport and environment
copies are outside that guarantee. Allure HTTP attachments contain method,
status and byte counts, never the request URL, raw headers or bodies.
The Cucumber report retains the literal Gherkin step text and existing generic
JSON validation steps log values. Use only non-sensitive paths, bodies,
header values and response fields in feature files and validation steps.
Authorization, host, cookie and protocol framing headers cannot be overridden
by scenario headers. Request headers and bodies are staged for one request
and cleared after use.

```gherkin
Given a REST inventory file "inventory/rest.local.yml"
And a REST adaptor for "lab-api"
When I send a GET request to "/api/status"
Then the HTTP status code should be 200
And JSONPath "$.status" should be "running"
```

```gherkin
Given a REST adaptor for "lab-api"
And REST request header "accept" is "application/json"
And the REST JSON body is '{"name":"r1"}'
When I send a POST request to "/api/devices"
Then the HTTP status code should be 201
```

Use `I parse the HTTP response as JSON` to reuse the existing JSONPath count
and table validators, or use `JSONPath {string} should be {string}` for a
single response value. Regex and header assertions are also available.

Offline qualification (local mock sockets only):

```bash
cargo test --locked --lib
cargo test --locked --test cucumber -- --tags @rest
```

Optional live test: configure `lab-api` in an ignored inventory file with an
authorized endpoint whose GET / returns 200. This is separate from SSH live
features. No external API is called by the default offline tests.

```bash
BDD_REST_INVENTORY=inventory/rest.local.yml BDD_REST_LIVE=1 \
  cargo test --locked --test cucumber -- --tags @rest_live
```

OTG and Keysight-specific data models are deferred to v0.8.0. REST inventory
group inheritance, binary/streaming payloads and RESTCONF-specific behavior
are outside this initial scope.

## Native Open Traffic Generator (OTG) adaptor (v0.8.0)

The vendor-neutral Rust adaptor wraps the v0.7.0 REST transport and implements
the initial subset of the [OTG OpenAPI v1.73.0](https://github.com/open-traffic-generator/models/blob/v1.73.0/artifacts/openapi.yaml)
contract:

| API | HTTP | Purpose |
| --- | --- | --- |
| /capabilities/version | GET | Read API/controller version |
| /config | POST / GET | Replace / read back traffic-generator configuration |
| /control/state | POST | Start and stop explicitly named flows |
| /monitor/metrics | POST | Flow and port counters |

The library accepts OTG JSON configuration objects and provides a typed
`BackToBack` builder for two ports and one finite Ethernet/IPv4/UDP flow.
The example sends 1000 frames of 128 bytes at 1000 packets/s.
Flow and port counters support JSON uint64 numbers or decimal strings.
The bounded polling loop requires a stopped flow with at least the expected
TX count and two identical samples; the BDD assertion then checks exact TX/RX.
Port counters are checked as lower bounds because they may include unrelated
control frames. No aggregate assumptions about multi-RX flow rows are made.
Other protocol emulations, continuous traffic, and full generated OTG models
are not implemented here.

**Use an isolated, dedicated traffic generator and dedicated test links.**
Setting OTG config replaces the controller's existing configuration.
Only named flows are started/stopped, and the scenario after-hook attempts
stop even after an ambiguous start failure or failed assertion.
A stop error fails the scenario; verify traffic manually if cleanup fails.
Process termination or network failure can defeat cleanup, so the example
uses fixed packets rather than continuous traffic. No automatic config restore.
Do not connect these test ports to a production network.

The standard REST inventory, verified TLS, optional CA bundle and authentication
are reused unchanged. The example inventory is
[inventory/otg.example.yml](inventory/otg.example.yml); use an ignored
`inventory/otg.local.yml` for actual lab details. No TLS bypass is provided.
The OTG attachments contain only selected counters/metadata, not raw credentials
or arbitrary config/response bodies.

### Offline mock qualification

```bash
cargo test --locked --lib
cargo test --locked --test cucumber -- --tags @otg
```

The scripted loopback HTTP mock verifies exact methods, paths and JSON request
payloads, including explicit start and stop, initial zero/stopped counters,
and real polling transitions. It does not generate traffic.

### Optional Keysight Ixia-c back-to-back lab

Use the upstream [Ixia-c Docker Compose back-to-back lab](https://github.com/open-traffic-generator/otg-examples/tree/main/docker-compose/b2b)
on a dedicated Linux VM. It runs one controller and two traffic engines with
a dedicated veth pair. The example uses engine locations localhost:5555 and
localhost:5556 and an HTTPS controller on port 8443. Check the
[compatible release versions](https://ixia-c.dev/releases/) for your platform.
For ARM64, the vendor lists controller and traffic engine ARM64 variants
for release 1.73.0-12; do not assume the default upstream compose images are
ARM64. Verify the manifests before deployment. Review applicable vendor
terms/EULA before starting containers (no automatic acceptance in this repo).
Limit access to the controller/engine ports to the isolated lab.

Before live execution, verify connectivity to the controller and its TLS
certificate against a trusted CA; adjust `base_url` and `ca_cert` in the
local inventory as needed. Ensure the two example traffic-engine locations
are valid for the controller. To use different locations edit a **local**
copy of the live feature. The isolated live feature directory is never run
during normal offline CI.

```bash
cp -n inventory/otg.example.yml inventory/otg.local.yml
# Edit local inventory and install a verified CA if required, then:
BDD_OTG_INVENTORY=inventory/otg.local.yml BDD_OTG_LIVE=1 \
  cargo test --locked --test cucumber -- --tags @otg_live
```

Expected flow metrics: frames_tx=1000, frames_rx=1000 and transmit=stopped.
The example also checks TX/RX port counters and explicitly calls stop.
The mock runs only against the subset of the versioned standard described above.

#### Validated ARM64 lab configuration

The maintainer's Ubuntu 24.04 ARM64 VM used the following image tags:

| Service | Image |
| --- | --- |
| Controller | `ghcr.io/open-traffic-generator/keng-controller-arm64:1.73.0-12` |
| Traffic engines (two instances) | `ghcr.io/open-traffic-generator/ixia-c-traffic-engine-arm64:1.8.0.921` |

The isolated Compose deployment published only 127.0.0.1:8443 to the
host. Both traffic engines shared the controller's network namespace;
TCP 5555/5556 and gRPC 40051 were not published to the host. The veth pair
`otg-b2b-tx` / `otg-b2b-rx` existed only in that namespace.
The engines ran with their vendor-required elevated privileges, AF_PACKET
and no hugepages. Use a disposable dedicated lab VM; privileged containers
are not a security boundary.

Example Compose configuration for this layout (prepare the TLS files
described below first):

```yaml
services:
  controller:
    image: ghcr.io/open-traffic-generator/keng-controller-arm64:1.73.0-12
    command:
      - "${KENG_EULA_FLAG:?Review and accept vendor EULA first}"
      - "--http-port"
      - "8443"
      - "--disable-app-usage-reporter"
    ports:
      - "127.0.0.1:8443:8443"
    volumes:
      - ./pki/server:/home/ixia-c/controller/certs:ro
  traffic_engine_1:
    image: ghcr.io/open-traffic-generator/ixia-c-traffic-engine-arm64:1.8.0.921
    network_mode: "service:controller"
    privileged: true
    environment:
      OPT_LISTEN_PORT: "5555"
      ARG_IFACE_LIST: "virtual@af_packet,otg-b2b-tx"
      OPT_NO_HUGEPAGES: "Yes"
  traffic_engine_2:
    image: ghcr.io/open-traffic-generator/ixia-c-traffic-engine-arm64:1.8.0.921
    network_mode: "service:controller"
    privileged: true
    environment:
      OPT_LISTEN_PORT: "5556"
      ARG_IFACE_LIST: "virtual@af_packet,otg-b2b-rx"
      OPT_NO_HUGEPAGES: "Yes"
```

The bundled controller certificate lacks a localhost SAN. In the qualified
lab, a dedicated local CA signed a server certificate with
`subjectAltName=DNS:localhost,IP:127.0.0.1` and `extendedKeyUsage=serverAuth`.
The controller's supported certs directory was mounted read-only with
`server.crt`, `server.key` and `server.csr`. Restrict the private server
key to the controller's runtime UID (mode 0600); keep the CA private key
outside the mount with restrictive permissions. Never commit private keys.
Only the public CA certificate is supplied to the Rust inventory.
The lab CA and certificate are not distributed with this project.

After personally reviewing and accepting the vendor EULA, explicitly set
`KENG_EULA_FLAG` to `--accept-eula` in your local shell. Start the controller
first, then create the dedicated links before starting the traffic engines.
Run in the dedicated Compose directory:

```bash
dc() { sudo --preserve-env=KENG_EULA_FLAG docker compose "$@"; }
dc up -d controller
PID=$(sudo docker inspect -f '{{.State.Pid}}' "$(dc ps -q controller)")
# On first startup in a fresh controller namespace:
sudo nsenter -t "$PID" -n ip link add otg-b2b-tx type veth peer name otg-b2b-rx
sudo nsenter -t "$PID" -n ip link set otg-b2b-tx up
sudo nsenter -t "$PID" -n ip link set otg-b2b-rx up
dc up -d --no-deps traffic_engine_1 traffic_engine_2
dc ps -a
sudo nsenter -t "$PID" -n ss -ltnp
curl -sS -i --cacert pki/ca/ca.crt https://127.0.0.1:8443/capabilities/version
```

Ensure both veth interfaces are UP and engines listen on 5555 and 5556
before running the live test. A controller recreation requires recreating
the veth pair in the new namespace before starting the engines. HTTP 500
with connection refused at an engine location indicates that the engine
listener/connectivity should be investigated first.

The qualified inventory used this shape (substitute the actual absolute
path to the local public CA certificate):

```yaml
endpoints:
  otg:
    base_url: https://127.0.0.1:8443
    timeout_seconds: 10
    auth:
      type: none
    ca_cert: /absolute/path/to/pki/ca/ca.crt
```

#### Live qualification — 2026-12-31

Maintainer-reported run on Ubuntu ARM64 against KENG 1.73.0-12
(SDK 1.73.0, spec 1.*), Ixia-c traffic engine 1.8.0.921,
with verified TLS using the local CA:

| Metric | Observed |
| --- | --- |
| Configured frame size / rate | 128 bytes / 1000 pps |
| Flow state | stopped |
| Flow TX / RX | 1000 / 1000 |
| Frame loss | 0% |
| TX port counters (TX / RX) | 1000 / 0 |
| RX port counters (TX / RX) | 0 / 1000 |
| Config / start / stop warnings | 0 / 0 / 0 |
| Cucumber | 1 feature, 1 scenario, 10 steps passed |
| Formatted Allure attachments | 3 |

This is a functional finite-flow qualification over a virtual back-to-back
link, not a throughput or physical interface benchmark. The local OTG mock
scenario also passed on ARM64 (1 feature, 1 scenario, 10 steps, 3 attachments).
Other OTG vendors and protocol emulations have not been live-qualified.

## Advanced Traffic Validation (v0.9.0)

The first extension preserves the v0.8.0 minimal counter polling API and
adds parameterized finite back-to-back flows, a separate active rate sample
and exact unicast loss budgets. The dedicated OTG controller is still
required; live OTG scenarios are serialized because each replaces its
configuration.

```gherkin
Given an OTG adaptor for "otg"
When I configure OTG back-to-back ports "localhost:5555" and "localhost:5556" with 10000 frames at 1000 pps and 256 bytes
And I start OTG flow "b2b"
And I sample active OTG flow "b2b" within 8 seconds
Then OTG sampled RX rate should be at least 100 pps
And OTG sampled RX rate should be at least 100000 bps
When I wait for OTG flow "b2b" to finish 10000 frames within 30 seconds
Then OTG flow should have transmitted 10000 frames and received 10000 frames
And OTG flow loss should be at most 0 basis points
When I stop OTG traffic
```

The existing two-port configuration step retains its default values.
The new step accepts frame count, packets/s and fixed frame size (64–1518 bytes).
Loss is computed for completed single-direction flows with one RX copy
expected per TX frame: lost = TX - RX. Zero TX or RX > TX is invalid.
Loss limits are integer basis points (1 = 0.01%, 25 = 0.25%); comparisons
use exact u128 arithmetic, not rounded floating-point percentages.
The mock specifically exercises 2000 TX / 1995 RX and a 25-basis-point limit.

OTG v1.73.0 rate columns are current samples, not averages across the run:
`frames_tx_rate` / `frames_rx_rate` in packets/s and `tx_rate_bps` /
`rx_rate_bps` in bits/s. The sampler waits for a started flow, nonzero TX
count/rate and a present RX rate, within a bounded deadline. Optional byte
counters and rates remain absent if not returned; missing metrics cannot
satisfy an assertion. The selected sample is **one observation**, not
a sustained or RFC 2544 throughput benchmark. Rate limits in the live test
are smoke-test thresholds, not performance guarantees. Allure attachments
show selected numeric metrics and loss validation, never raw config or credentials.

Offline tests:

```bash
cargo test --locked --lib
cargo test --locked --test cucumber -- --tags @otg_advanced
```

Live opt-in, using the existing isolated and TLS-verified ARM64 lab and inventory:

```bash
BDD_OTG_INVENTORY=inventory/otg.keng.local.yml BDD_OTG_LIVE=1 \
  cargo test --locked --test cucumber -- --tags @otg_advanced_live
```

The old `@otg_live` scenario remains available unchanged.

Maintainer-reported advanced test on Ubuntu ARM64, 2027-01-01, with the
previously qualified Keysight KENG controller 1.73.0-12 and engine 1.8.0.921:

| Observation | Result |
| --- | --- |
| Mock | 1 scenario / 10 steps passed; 3 attachments; 2000 TX / 1995 RX (0.25% loss) |
| Configured live flow | 10,000 frames, 1000 pps, 256 bytes |
| Active sample | 255 TX / 255 RX, 65,280 bytes each |
| Active TX / RX rate | 999.191 / 999.223 pps |
| Active TX / RX bitrate | 2,046,343.1 / 2,046,408.8 bps |
| Completed flow | 10,000 TX / 10,000 RX, 0% loss |
| Live Cucumber / attachments | 1 scenario / 10 steps passed; 3 attachments |

Locked push CI [#61](https://github.com/slieberth/network-bdd-rs/actions/runs/53094030105)
on `fa5794d` passed 52 library tests (one ignored Vault live test),
11 features, 24 scenarios, 116 steps and 29 attachments.

### Optional latency instrumentation

The new explicit configuration step enables OTG `metrics.latency` in
`cut_through` mode (first-bit to first-bit in the OTG model); configuration
read-back must confirm enable and mode. Instrumentation may change the
packet payload. Existing flows do not enable latency. Read latency only
after the same completed flow is verified with nonzero received frames.
An empty metric_names array requests all standard flow metrics because
OTG v1.73.0 does not include latency in the metric_names filter enum.

The typed result exposes `minimum_ns`, `average_ns` and `maximum_ns`.
Missing, empty or all-zero results are treated as unavailable for this lab;
partial, negative, unordered or duplicate metrics fail closed. Reported
counters must match the completed flow. The bounds are user-selectable
integer nanoseconds. A virtual AF_PACKET measurement is not a calibrated
physical wire latency measurement. Min/max/avg alone cannot establish
jitter; no jitter value is fabricated.

```gherkin
When I configure OTG back-to-back ports "localhost:5555" and "localhost:5556" with 2000 frames at 1000 pps and 256 bytes with latency enabled
And I start OTG flow "b2b"
And I wait for OTG flow "b2b" to finish 2000 frames within 30 seconds
Then OTG flow should have transmitted 2000 frames and received 2000 frames
When I read OTG latency for completed flow "b2b"
Then OTG average latency should be at most 10000000 ns
And OTG maximum latency should be at most 100000000 ns
When I stop OTG traffic
```

```bash
cargo test --locked --test cucumber -- --tags @otg_latency
BDD_OTG_INVENTORY=inventory/otg.keng.local.yml BDD_OTG_LIVE=1 \
  cargo test --locked --test cucumber -- --tags @otg_latency_live
```

The latency scenario is a separate opt-in smoke test (10 ms average,
100 ms maximum), not a performance guarantee.

Maintainer-reported Keysight ARM64 latency qualification (2027-01-01):
2,000 TX / 2,000 RX, 256 bytes, 1000 pps, zero loss, cut-through enabled
and read back; 1 scenario / 9 steps passed; 2 formatted attachments.

| Latency metric | Backend value |
| --- | ---: |
| Minimum | 0 ns |
| Average | 506,287 ns |
| Maximum | 7,481,580 ns |

The zero minimum is reported by the backend, not evidence of physical
zero latency. Locked push CI [#63](https://github.com/slieberth/network-bdd-rs/actions/runs/53095148422)
on `0a675a3` passed 54 library tests (one ignored Vault live test),
12 features, 25 scenarios, 126 steps and 31 attachments.

### Bounded multi-sample rate window

A separate opt-in scenario observes 5 active flow samples with at least
500 ms between observations, and checks that every sampled RX rate
exceeds the configured lower bounds. The measured samples are current
backend rates, not continuously monitored rates or an RFC 2544 benchmark.

```gherkin
When I configure OTG back-to-back ports "localhost:5555" and "localhost:5556" with 10000 frames at 1000 pps and 256 bytes
And I start OTG flow "b2b"
And I collect 5 OTG rate samples for flow "b2b" every 500 ms within 8 seconds
Then every OTG rate sample should have RX rate at least 800 pps
And every OTG rate sample should have RX rate at least 1600000 bps
When I wait for OTG flow "b2b" to finish 10000 frames within 30 seconds
Then OTG flow should have transmitted 10000 frames and received 10000 frames
And OTG flow loss should be at most 0 basis points
When I stop OTG traffic
```

Window bounds: 2–60 samples, intervals of 100–5000 ms, total deadline up
to 300 seconds (must exceed the nominal sample interval times count minus
one). Warm-up is included in the deadline. The first active sample follows
the existing warm-up rule. Subsequent samples require a started flow,
strictly increasing TX count, nondecreasing RX count, positive TX rate
and present RX pps. A stale/stopped/reset/ambiguous row fails rather than
being silently discarded. Missing optional bitrate fields cannot satisfy
a bitrate assertion. The report lists each sample and min/arithmetic
mean/max per direction for pps and bps, when all samples contain the
metric. No time-weighted average or continuous monitoring guarantee.

```bash
cargo test --locked --test cucumber -- --tags @otg_rate_window
BDD_OTG_INVENTORY=inventory/otg.keng.local.yml BDD_OTG_LIVE=1 \
  cargo test --locked --test cucumber -- --tags @otg_rate_window_live
```

The window live test uses conservative smoke-test thresholds, not a
performance guarantee. No continuous traffic is added.

Maintainer-reported rate-window qualification (Ubuntu ARM64, 2027-01-01):
10,000 frames at 1000 pps, 256 bytes, 5 active observations at intervals
of at least 500 ms. All sample thresholds passed; completed flow 10,000
TX / 10,000 RX, zero loss.

| Metric | Minimum | Arithmetic mean | Maximum |
| --- | ---: | ---: | ---: |
| TX pps | 999.88367 | 1000.000086 | 1000.11646 |
| RX pps | 999.45 | 1000.002978 | 1000.60486 |
| TX bps | 2047761.8 | 2048000.18 | 2048238.5 |
| RX bps | 2046873.6 | 2048006.1 | 2049238.8 |

ARM64 mock: 1 scenario / 10 steps passed (6 formatted attachments).
ARM64 live: 1 scenario / 10 steps passed (8 formatted attachments).
Intermediate TX/RX counts differed by up to two frames but the completed
flow was lossless. Locked push CI [#65](https://github.com/slieberth/network-bdd-rs/actions/runs/53095941735)
at `bbb985c` passed 56 library tests (one ignored Vault live test),
13 features, 26 scenarios, 136 steps and 37 formatted attachments.
 Jitter requires packet-level measurements or a
backend-provided standard metric not available in the v1.73.0 flow
metric schema; it is deferred rather than derived from latency spread.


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


### Report archiving and PDF export

Allure 3 also supports a standalone interactive HTML file using its Awesome
report plugin:

```bash
npx --no-install allure awesome --single-file allure-results
```

See the [Allure 3 plugin CLI documentation](https://allurereport.org/docs/v3/configure/)
for options. Retain the original Cucumber JSON and associated attachments
alongside the generated HTML report. Reports may contain sensitive lab
information; store them in access-controlled locations.

Printing the displayed Allure page from a browser to PDF is possible,
but it is not a complete export of the interactive report (for example,
collapsed steps and attachments may not be included). A full native PDF
export has not been verified in the official Allure CLI.

**Planned requirement:** an optional, noninteractive PDF export from the
existing Cucumber JSON, with a run summary, feature/scenario/step statuses,
durations, failure details and printable test evidence. The original JSON
and Allure HTML remain the reporting sources; no second result schema is
needed. The PDF should be suitable for archiving and handing over formal
network test results, including failed test runs.

## Roadmap

- [x] Cucumber Hello World
- [x] Parameterized tests
- [x] LocalShell adaptor
- [x] RegEx analyzer
- [x] Allure reporting
- [x] Inline CLI attachments
- [x] TextFSM analyzer
- [ ] MiniJinja macro processing (optional, deferred)
- [x] Data table driven validation
- [x] JSONPath analyzer
- [x] SSH adaptor (one authenticated session per command)
- [x] Persistent SSH sessions — qualified in Linux, Zebra-RS and Cisco IOS XE labs
- [x] YAML host dictionary: qualified offline resolver
- [x] Credential provider interface, environment provider and injectable Vault KV v2 backend contract
- [x] Inventory-to-SSH adaptor integration
- [x] Concrete vaultrs client, token authentication and TLS configuration
- [x] Live Vault and inventory-to-SSH qualification (local development lab)
- [x] Vault AppRole login and live AppRole-to-SSH qualification (local development lab)
- [x] Native HTTP/REST adaptor (v0.7.0)
- [x] OTG REST adaptor / scripted back-to-back mock (v0.8.0)
- [x] Keysight Ixia-c back-to-back live qualification (Ubuntu ARM64, verified HTTPS)
- [x] Parameterized finite OTG flows, exact frame-loss budgets, active rate sample and selected Allure attachments (v0.9.0)
- [x] Advanced Keysight finite flow, rate and loss live qualification (Ubuntu ARM64)
- [x] Explicit OTG latency instrumentation and mock validation (v0.9.0)
- [x] Latency live qualification (Ubuntu ARM64, cut-through)
- [x] Bounded multi-sample rate window and Allure sample summary (v0.9.0)
- [x] Rate-window live qualification (Ubuntu ARM64)
- [ ] Jitter and calibrated throughput benchmark (future scope)
- [x] Runtime variable store and variable resolver (v0.10.0; offline ARM64 qualification)
- [x] Runtime function dispatcher and expressions (v0.11.0; offline ARM64 qualification)
- [ ] Vault automatic token renewal
- [ ] Static PDF test report for archival and formal acceptance (from Cucumber JSON; optional post-processing)
- [ ] Xray integration (deferred; use existing Cucumber JSON and Allure for v1.0.0)
- [ ] Web user interface (future scope)
- [x] GitHub Actions integration
- [x] v1.0.0 release hardening (locked CI and offline ARM64 qualification passed)
- [x] Cisco IOS XE integration and CML live qualification (v1.1.0)
- [x] Static feature lint and AI-assisted test generation (Claude Code skill)
- [ ] Qualify AI-assisted generation with a local model

## Runtime Variable Store and Variable Resolver (v0.10.0)

The runtime store lives inside each Cucumber World. It persists across adaptor
changes within that scenario, but not across scenarios, retries or processes.
The library module `variables` provides `VariableStore` (set/get/remove/resolve)
without any new dependencies. Names are case-sensitive ASCII identifiers
`[A-Za-z_][A-Za-z0-9_]*`. Values are JSON scalars (strings, numbers, booleans
and null); arrays and objects are rejected. Integer counters retain their full
64-bit precision. Assignments replace prior values. A missing variable,
invalid name or unclosed placeholder is an error, never an empty substitution.

`${name}` interpolation is single-pass; values containing placeholders are
not expanded recursively. `$${name}` yields literal `${name}`.
`Given runtime variable resolution is enabled` opts the scenario into
resolution for command text (local shell, one-shot/persistent SSH), REST
request paths, stdout/stderr exact expected strings, REST JSONPath exact
expected strings, TextFSM exact expected strings and the expected column of
JSONPath/TextFSM validation tables. Other arguments (including credentials,
inventory, regex capture patterns, JSONPath selectors, REST bodies/headers and
OTG numeric parameters) are not interpolated. The standalone template
assertion always resolves explicitly, independently of this opt-in.

**Trust boundary:** interpolation is text replacement, not shell escaping,
URL encoding or JSON encoding. Only interpolate trusted, non-sensitive data
into executable commands or request paths; validate and encode untrusted
data first. Existing command/output and validation attachments can expose
resolved values. Runtime variables are not a credential store, and are not
automatically populated from the environment or Vault. Store Debug output
omits values. The existing reporting pipeline remains unchanged.

~~~gherkin
@runtime_variables
Feature: Reuse discovered network values

  Scenario: Capture and validate a BGP peer
    Given runtime variable resolution is enabled
    And a local shell adaptor
    When I execute command "cat tests/data/bgp_summary.json"
    And I parse stdout as JSON
    And I save JSONPath "$.neighbors[0].peer" as runtime variable "peer"
    And I save JSONPath "$.neighbors[0].asn" as runtime variable "asn"
    Then runtime variable "asn" should equal JSON "65002"
    And the JSONPath results should satisfy
      | path                | operator | expected |
      | $.neighbors[0].peer | equals   | ${peer}  |
      | $.neighbors[0].asn  | equals   | ${asn}   |
~~~

Supported capture sources: trimmed stdout, exactly one regex match and
specified capture group (0 is the full match), a scalar from exactly one
JSONPath result in a parsed CLI or REST JSON document, TextFSM record field,
and completed OTG flow counters (`frames_tx`, `frames_rx`, `lost_frames`).
TextFSM and regex captures are strings; JSONPath captures preserve JSON type;
OTG counters are unsigned integers. Use explicit typed JSON assertions to
distinguish a numeric value from a string.

~~~bash
cargo test --locked --lib variables::
cargo test --locked --test cucumber -- --tags @runtime_variables
~~~

## Function Dispatcher and Runtime Expressions (v0.11.0)

### BDD-first design principle

Prefer domain-specific, readable Given/When/Then steps implemented in Rust.
They encapsulate technical computations and express test intent instead of
implementation details. Runtime variables provide optional cross-adaptor
data exchange; generic functions and JSON expressions are an escape hatch
for dynamic scenarios, not a replacement for domain step definitions.
Do not grow Gherkin into a general-purpose scripting language.

The `functions::FunctionDispatcher` library evaluates explicit, typed JSON
expressions against the scenario-local `VariableStore`. Expressions do not
enable implicit template interpolation or execute external code. Results
are written to the named destination only after successful evaluation.
An error (including invalid destination) leaves the store unchanged.

Expression grammar:

- Any JSON scalar is a literal; strings are not interpreted as templates.
- `{"var":"name"}` reads a typed runtime variable.
- `{"call":"function","args":[...]}` evaluates its argument expressions,
  then calls an allow-listed function. Unknown keys and bare arrays are rejected.

| Function | Arguments | Result |
| --- | --- | --- |
| `add`, `subtract`, `multiply`, `divide` | two JSON integers | checked integer (division truncates toward zero) |
| `concat` | 1–32 strings | joined string |
| `trim`, `upper`, `lower` | one string | Unicode string transform |
| `to_integer` | one decimal integer string | checked integer |
| `equals` | two scalars | JSON value equality, no type coercion |
| `loss_basis_points_ceil` | TX and RX unsigned integers | integer basis points, rounded **up** |
| `ipv4_in_subnet` | IPv4 address and IPv4 CIDR strings | boolean |

Integer operations preserve the full range from i64::MIN to u64::MAX.
Floating-point arithmetic is deliberately not included; non-integer numeric
arguments to arithmetic fail. Loss requires TX > 0 and RX <= TX and uses
exact u128 arithmetic; rounding upward means that a positive fractional
basis point is not silently discarded. The OTG adaptor's exact loss-budget
assertion remains the authority for comparing raw counters. IPv4 membership
uses the prefix mask (host bits in the CIDR address are ignored), including
/0 and /32. IPv6 and more network functions are follow-up work.

The dispatcher has no access to the shell, filesystem, network, environment
or credential providers. It rejects unknown functions, wrong arity, wrong
types, integer overflow and division by zero. Expressions have at most 128
nodes, a maximum depth of 16 (root at zero), 32 arguments per call and a
64 KiB UTF-8 string limit. Resolved values remain subject to the existing
runtime variable trust boundary when passed to commands or request paths.

~~~gherkin
@runtime_functions
Feature: Calculate and reuse traffic loss

  Scenario: Calculate missing frames from typed counters
    Given runtime variable resolution is enabled
    And runtime variable "tx" is JSON "2000"
    And runtime variable "rx" is JSON "1995"
    When I call runtime function "subtract" with JSON arguments '[{"var":"tx"},{"var":"rx"}]' into "lost"
    Then runtime variable "lost" should equal JSON "5"
    When I evaluate runtime expression '{"call":"multiply","args":[{"var":"lost"},2]}' into "double_loss"
    Then runtime variable "double_loss" should equal JSON "10"
    And runtime template "lost=${lost}" should resolve to "lost=5"
~~~

The explicit function step accepts a JSON array of argument expressions.
The expression step accepts a full scalar, variable reference or nested
function call. Neither requires template opt-in; enabling it is needed only
for interpolation in the existing command and assertion steps.

~~~bash
cargo test --locked --lib functions::
cargo test --locked --test cucumber -- --tags @runtime_functions
~~~

## Run your own network tests (v1.0.0)

The stable release uses Cucumber JSON and Allure directly. No proprietary
result model, tE4 result format, Xray exporter or new reporting engine is
required. Xray integration is deferred.

Run from the repository root. Create your own trusted `.feature` files
in a separate directory, and use private, untracked inventory files.
The repository's example features use the existing Rust step definitions;
additional domain-specific steps can be implemented in `tests/steps/`.

| Environment variable | Purpose |
| --- | --- |
| `BDD_FEATURE_PATH` | Existing directory of feature files or one `.feature` file; overrides bundled suite selection |
| `BDD_ALLURE_RESULTS_DIR` | Output directory for `cucumber.json`; defaults to `allure-results` |
| `BDD_SSH_LIVE=1` | Explicit opt-in before selecting a real SSH endpoint |
| `BDD_REST_LIVE=1` | Explicit opt-in before selecting a real REST endpoint |
| `BDD_OTG_LIVE=1` | Explicit opt-in before selecting a real OTG controller |
| `BDD_SSH_INVENTORY`, `BDD_REST_INVENTORY`, `BDD_OTG_INVENTORY` | Private endpoint inventory files |

The three live modes remain mutually exclusive when selecting bundled
suites. With `BDD_FEATURE_PATH` set, multiple live opt-ins are permitted
for combined tests. All custom and live scenarios are serialized within
one runner process, even with a CLI concurrency override. Do not execute
multiple processes against the same controller or device at the same time.
Offline default regression and loopback mock scenarios require no live flags.

Example: copy and adapt the sample suite; use trusted lab inventory values.

~~~bash
mkdir -p lab-features
cp examples/live-suite/bringup.feature lab-features/

# Test only the Zebra-RS scenario against your own authorized SSH lab.
# Configure inventory/ssh.local.yml first, including verified fingerprints.
run_dir="lab-results/$(date -u +%Y%m%dT%H%M%SZ)-ssh"
BDD_FEATURE_PATH=lab-features \
BDD_ALLURE_RESULTS_DIR="$run_dir" \
BDD_SSH_LIVE=1 \
BDD_SSH_INVENTORY=inventory/ssh.local.yml \
cargo test --locked --test cucumber -- --tags @lab_ssh

npx --no-install allure generate "$run_dir" --clean -o "$run_dir/report"
npx --no-install allure open "$run_dir/report" --port 8088
~~~

For REST or OTG set the corresponding live opt-in and inventory and select
`@lab_rest` or `@lab_otg`. The OTG example replaces configuration on the
selected controller and transmits finite traffic: use exclusively reserved
test ports and a dedicated controller, never a shared production generator.
Adjust all example values to the lab before execution.

Test failures, parser errors, after-hook errors, skipped/undefined steps
and a run with zero matched steps return a nonzero process exit status.
Cucumber JSON is retained for completed runs, including test failures.
A new output directory per invocation avoids report overwrite; startup
configuration/build errors may occur before a report is generated.
Scenario cleanup attempts OTG stop and persistent SSH shutdown independently.
Abrupt process termination is not a guarantee of remote cleanup; manually
verify state when needed. Commands, output and feature literals may be
attached to the report; do not include passwords, tokens or sensitive data.

The currently BDD-live-qualified SSH profiles are Linux, Zebra-RS and
Cisco IOS XE (IOL 26.02.1 in CML 2.11). Juniper and other network OS driver
qualification remains follow-up work. OTG traffic is live-qualified on the dedicated Keysight
Ixia-c lab, not on all vendors or physical line-rate hardware. REST and
OTG endpoints require the existing transport security configuration.

~~~bash
cargo test --locked --lib
cargo test --locked --test cucumber
bash scripts/check-runner.sh
~~~

The last command checks a custom directory and single file, serialization,
intentional failures, empty selection, stale CLI state and all three live
opt-in guards. These intentionally failing features are outside the default
regression directory and use no external devices.

## AI-assisted test generation

An AI assistant can draft Gherkin features from a requirement. It works at
authoring time only: the generated `.feature` file is reviewed and then executed
by the same deterministic runner. Test runs and CI need no AI service or API key.

```text
Requirement -> AI drafts feature -> BDD_LINT=1 -> human review -> test run
```

### Generate a feature with Claude Code

The skill in `.claude/skills/bdd-generate/SKILL.md` tells Claude Code to use the
existing step definitions, to ask for missing expected values, and never to start
live tests. [Claude Code](https://code.claude.com/docs/en/setup) requires a paid
Claude plan or an API account. Start `claude` in the repository root and enter:

```text
/bdd-generate On R1, Ethernet0/0 must be up/up and the next hop 192.0.2.1 must answer ping with 100 percent success. Topic: mgmt_r1
```

The result is written to `lab-features/generated/`, which Git ignores. Other
coding assistants can use the text of `SKILL.md` as a prompt.

### Check a feature without executing it

`BDD_LINT=1` parses the features and matches every step against the registered
step definitions. It opens no connection and executes no command. Undefined or
ambiguous steps and syntax errors return a nonzero exit status.

```bash
BDD_LINT=1 BDD_FEATURE_PATH=lab-features/generated \
  cargo test --locked --test cucumber
```

The lint does not judge whether a command is safe or an expected value is correct.

### Review before the first run

- **Commands:** a generated feature can contain any command, and the local shell
  adaptor runs it through `/bin/sh`. Read the feature first.
- **Expected values:** they must come from the requirement, not from the current
  device output or from the model.
- **Confidential data:** prompts and the files the assistant reads are sent to the
  AI provider. Remove confidential data, and keep device credentials out of the
  shell that runs the assistant.

Run the reviewed feature as described in
[Run your own network tests](#run-your-own-network-tests-v100).
[`examples/ai-generated`](examples/ai-generated) contains an offline example and
an IOS BGP example. The IOS BGP example has been checked against simulated output only.

On 2027-01-02 the maintainer ran a first feature generated with this skill against
Cisco IOS XE in CML: 3 scenarios, 13 steps passed. Generation with a local model
has not been tested yet.

## Project Status

Version 1.1.0 integrates Cisco IOS XE via `router-connect-rs` v1.1.0
and adds optional IOS session preparation and an explicit environment-password
credential reference. The maintainer's live qualification on 2027-01-01
used CML 2.11, Cisco IOL IOS XE 26.02.1 and Ubuntu 24.04.5 LTS x86_64.

| Check | Result |
| --- | --- |
| Library regression | 74 passed, 0 failed, 1 intentionally ignored live Vault test |
| Persistent and one-shot IOS SSH | 2 scenarios, 10 steps passed |
| CLI attachments | 2 positive test attachments |
| Invalid IOS command | Expected failure, exit status 1; after-hook closed 1 SSH session |
| Allure HTML report | Both positive scenarios visible, 100% passed |
| Implementation CI | [Run #99](https://github.com/slieberth/network-bdd-rs/actions/runs/53164324574), passed on `6fd4a70` |

See the [v1.1.0 release notes](docs/releases/v1.1.0.md) for scope and
reproduction instructions. No qualification is claimed for physical Catalyst
hardware or other IOS XE releases. Static PDF export and Jira/Xray integration
remain follow-up requirements.

<details>
<summary>Previous release qualification and development history</summary>

Release 1.0.0 enables execution of customer-owned Gherkin features with
existing Cucumber JSON and Allure reporting, isolated result directories,
explicit live endpoint opt-ins, serialized custom/live scenarios and
strict failure handling.

Locked GitHub Actions [push #89](https://github.com/slieberth/network-bdd-rs/actions/runs/53131381996)
and [pull request #90](https://github.com/slieberth/network-bdd-rs/actions/runs/53131386496)
passed on `08ccc8d`. Maintainer-reported Ubuntu ARM64 offline qualification
on 2027-01-01:

| Check | Result |
| --- | --- |
| Library regression | 71 passed, 0 failed, 1 intentionally ignored live Vault test |
| Cucumber regression | 15 features, 35 scenarios, 220 steps; all passed |
| Formatted Allure CLI attachments | 51 |
| Runner contracts | 9/9 passed |

Existing live qualification for Linux/Zebra-RS SSH, BNG Blaster REST,
Vault and Keysight Ixia-c remains documented below. No new live
hardware qualification is claimed for 1.0.0. Static PDF export and
Jira/Xray integration are follow-up requirements.

Release 0.11.0 adds the allow-listed Function Dispatcher and typed,
bounded runtime expressions with checked integer arithmetic, text
transformation, IPv4 prefix checks and conservative integer traffic loss
basis points. Domain-specific BDD step definitions remain the preferred
interface; expressions are optional.

Locked GitHub Actions [push #79](https://github.com/slieberth/network-bdd-rs/actions/runs/53101032519)
and [pull request #80](https://github.com/slieberth/network-bdd-rs/actions/runs/53101052828)
passed on implementation commit `bd9f9b5`. Maintainer-reported Ubuntu ARM64
offline qualification on 2027-01-01:

| Check | Passed | Formatted Allure attachments |
| --- | ---: | ---: |
| Runtime function library tests | 8/8 | — |
| Runtime function Cucumber tests | 5 scenarios, 48 steps | 5 |
| Full library regression | 71 passed, 1 intentionally ignored Vault live test | — |
| Full Cucumber regression | 15 features, 35 scenarios, 220 steps | 51 |

No new dependencies. The release is qualified against local CLI, fixtures
and loopback REST/OTG mocks; new live variable or function workflows are not
claimed. The existing unused OTG mock helper warning is non-blocking.

Release 0.10.0 adds typed, scenario-local runtime variables, result extraction
from stdout, regex, TextFSM, JSONPath and completed OTG counters, and opt-in
resolution for command text, REST paths and supported validation expectations.

Locked GitHub Actions [push #72](https://github.com/slieberth/network-bdd-rs/actions/runs/53098799771)
and [pull request #73](https://github.com/slieberth/network-bdd-rs/actions/runs/53098817598)
passed on implementation commit `897fc4b`. Maintainer-reported Ubuntu ARM64
offline qualification on 2027-01-01:

| Check | Passed | Formatted Allure attachments |
| --- | ---: | ---: |
| Runtime variable library tests | 7/7 | — |
| Runtime variable Cucumber tests | 6 scenarios, 62 steps | 15 |
| Full library regression | 63 passed, 1 intentionally ignored Vault live test | — |
| Full Cucumber regression | 14 features, 31 scenarios, 188 steps | 49 |

No additional dependencies. The new cross-adaptor functionality was tested
using local commands, fixtures and loopback REST/OTG mocks; live SSH, REST
and physical OTG variable workflows are not newly qualified in this release.
The existing unused OTG mock helper warning is non-blocking.

Release 0.9.0 adds advanced traffic validation: parameterized finite flows,
exact frame-loss budgets, active rate samples and bounded multi-sample windows,
explicit cut-through latency instrumentation, and extended Allure attachments.
Rate/loss, latency and rate-window live tests passed on the maintainer's Ubuntu
ARM64 Keysight lab; see the advanced traffic section for observed metrics and
qualification limits. Jitter and calibrated throughput benchmarking remain
future work.

Release 0.8.0 adds the initial native OTG REST adaptor. Locked push CI
[run #54](https://github.com/slieberth/network-bdd-rs/actions/runs/53015324326)
at `391fb93` passed 50 library tests (one explicitly ignored live Vault
test), 10 offline features, 23 scenarios (106 steps), and produced 26
formatted Allure attachments. The maintainer's ARM64 Keysight live qualification
on 2026-12-31 passed with verified TLS, 1000 TX / 1000 RX frames and no loss;
see the OTG lab section for the measured counters and test scope.

Release 0.7.0 introduces the native HTTP/REST adaptor, separate endpoint
inventory, typed HTTP responses, authentication, and REST Gherkin steps.
Locked CI [run #47](https://github.com/slieberth/network-bdd-rs/actions/runs/52973500923)
at `e2a1e70` passed 46 library tests (one explicitly ignored live Vault
test), 9 offline features, 22 scenarios (96 steps), and produced
23 formatted Allure attachments.

Maintainer-reported Ubuntu ARM64 lab qualification on 2026-12-31:
the offline REST tests passed. The BNG Blaster Controller 1.1.2 with
BNG Blaster 1.3.0 was accessed on literal loopback HTTP without authentication.

| Live check | Scenarios | Steps | Allure attachments |
| --- | ---: | ---: | ---: |
| GET / (HTML, HTTP 200, chunked response) | 1 | 3 | 1 |
| GET /api/v1/version and /api/v1/instances (JSON, HTTP status, header and JSONPath validation) | 2 | 14 | 2 |

The BNG Blaster-specific assertions were run using a local lab feature,
not part of the default offline suite. No live HTTPS, REST authentication
or mutating HTTP method qualification is claimed; OTG/Keysight support
remains follow-up work.

Release 0.6.0 adds explicit AppRole authentication in the native Vault
backend without changing the existing token mode, inventory schema or
Gherkin steps. Locked CI at `f3d4d78` passed 39 library tests (including
five AppRole tests; one explicitly ignored live Vault test), 19 offline
Cucumber scenarios (79 steps) and produced 20 CLI attachments.

Maintainer-reported Ubuntu lab qualification on 2026-12-31: native KV v2
read via AppRole passed (1/1); AppRole inventory to Linux one-shot and
persistent password-authenticated SSH passed (2 features, 2 scenarios,
11 steps, 3 CLI attachments). The static VAULT_TOKEN was unset. The lab
AppRole used the existing narrowly scoped bdd-read policy, batch tokens
with 15-minute TTL, and a SecretID limited to ten logins within one hour.
The live server was a disposable loopback HTTP dev instance. Production
TLS deployment, persistent Vault storage and token lifecycle extensions
remain outside this qualification.

Release 0.5.0 adds the async credential-provider architecture, environment-based
SSH key configuration, native HashiCorp Vault KV v2 password retrieval, and
inventory integration for one-shot and persistent SSH sessions. Locked CI at
`ea5272a` passed 34 library tests (one explicitly ignored live Vault test),
19 offline Cucumber scenarios (79 steps), and produced 20 CLI attachments.
Maintainer-reported Ubuntu lab qualification on 2026-12-31:

| Live check | Scenarios | Steps | CLI attachments |
| --- | ---: | ---: | ---: |
| Vault inventory, one-shot Linux SSH | 1 | 3 | 1 |
| Vault inventory, persistent Linux SSH | 1 | 8 | 2 |
| Environment inventory, both Linux SSH modes | 2 | 11 | 3 |

The explicitly invoked native Vault KV v2 integration test also passed (1/1).
The live Vault server was a disposable loopback HTTP dev-mode instance;
production TLS deployment, persistent Vault storage, AppRole and token renewal
are not live-qualified in this release. No real credentials or tokens belong
in Git, feature files, or test output.

Release 0.4.0 adds the offline YAML inventory resolver. Locked CI passed
19 library unit tests (14 inventory tests), 8 features, 19 scenarios (79 steps),
and generated 20 CLI attachments. Maintainer-reported Ubuntu lab inventory
run on 2026-12-31: 1 feature, 2 scenarios, 10 steps passed; no CLI attachments
(expected). Credential retrieval and SSH inventory integration are follow-up work.

Release 0.3.0 adds scenario-scoped persistent SSH sessions. Locked CI passed
5 library tests and 17 offline scenarios (69 steps). Lab qualification on
2026-12-31: Linux session continuity and explicit close (1 scenario, 8 steps),
Zebra-RS command reuse without explicit close (1 scenario, 7 steps), and an
isolated intentional Linux assertion failure (expected exit 1), with the
after-hook log confirming cleanup of one session. Zebra-RS cleanup was not
independently confirmed from its log. All lab results were maintainer-reported.

Release 0.2.0 includes the initial native SSH adaptor. Qualification:
GitHub Actions locked build, 3 library tests, 17 offline scenarios (69 steps);
Ubuntu ARM64 lab regression and live tests with Zebra-RS (1 scenario, 4 steps)
and Ubuntu/OpenSSH (1 scenario, 3 steps), reported on 2026-12-31.
Allure attachments were generated for both live tests.

The interactive PTY does not expose a reliable per-command POSIX exit status.
Additional vendor profiles, Vault token lifecycle extensions and HTTP REST remain
follow-up work.

</details>

## Author

Stefan Lieberth
