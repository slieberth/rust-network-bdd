# Rust Network BDD — v0.6.0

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
- Scenario-scoped persistent SSH sessions with asynchronous cleanup
- Ansible-inspired YAML inventory and environment / HashiCorp Vault credential providers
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
The optional persistent-session adaptor below reuses the same PTY via
SessionRegistry. Both adaptors support YAML inventory and credential providers.
Additional vendor profiles remain follow-up work. No automatic privilege change or pager handling is enabled.

Live features are deliberately outside the default Cucumber test directory.
They require a dedicated authorized unencrypted lab key and independently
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
use bdd_hello_world::inventory::Inventory;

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
Only the documented connection fields and Linux/Zebra-RS SSH profiles are
accepted. Credentials are atomic typed references: `vault` (mount/path)
or `environment` (username/key environment variable names).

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
`EnvironmentCredentialProvider` reads the named username and key-path environment
variables without loading key files. `VaultCredentialProvider<B>` provides the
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
- [x] Persistent SSH sessions — qualified in Linux and Zebra-RS lab
- [x] YAML host dictionary: qualified offline resolver
- [x] Credential provider interface, environment provider and injectable Vault KV v2 backend contract
- [x] Inventory-to-SSH adaptor integration
- [x] Concrete vaultrs client, token authentication and TLS configuration
- [x] Live Vault and inventory-to-SSH qualification (local development lab)
- [x] Vault AppRole login and live AppRole-to-SSH qualification (local development lab)
- [ ] Vault automatic token renewal
- [ ] Structured JSON result model
- [ ] Web user interface
- [x] GitHub Actions integration

## Project Status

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

## Author

Stefan Lieberth
