---
name: bdd-generate
description: Generate Gherkin features and, if needed, Rust step definitions for network-bdd-rs from a requirement, RFC excerpt, or captured device output.
---

# Generate network-bdd-rs tests

1. Read the available steps; they are the only vocabulary:
   `grep -rhE '#\[(given|when|then)\(' tests/steps tests/cucumber.rs`
   Use `examples/` and `tests/features/` as style references.
2. Write the feature to `lab-features/generated/<topic>.feature`. Tag it `@generated`.
   One behavior per scenario. Include at least one negative or boundary case.
3. Every scenario needs a Then step that can fail. Take expected values only from
   the requirement. If one is missing, ask; never invent it or copy it from the
   current device output.
   This includes thresholds (such as an accepted ping success rate) and addresses
   (such as a next hop). Do not derive a gateway from an interface address.
   Ask before writing the feature, not in a list of assumptions afterwards.
4. Prefer tables (`the TextFSM results should satisfy`, `the JSONPath results
   should satisfy`) over long regular expressions.
   Know the output format before matching it. Example: on Cisco IOS,
   `show ip bgp summary` prints a prefix count instead of `Established`; use
   `show ip bgp neighbors <ip>` for the session state.
5. Connect to hosts by inventory name only. Never write credentials or tokens into
   a feature. Addresses the user gives as expected values (next hop, BGP neighbor)
   belong in the feature; `lab-features/` is ignored by Git. Replace them with
   documentation addresses (192.0.2.0/24) before a feature moves to a tracked folder.
6. Use read-only device commands (`show ...`). A plain `ping` with default count
   and size is allowed when the requirement is about reachability. Never generate
   configuration, reload, clear or debug commands, and no local shell commands
   beyond `echo` or `cat` of test data, unless the user explicitly asks.
7. Check without executing:
   `BDD_LINT=1 BDD_FEATURE_PATH=lab-features/generated cargo test --locked --test cucumber`
   Fix UNDEFINED, AMBIGUOUS and PARSE errors, at most three rounds.
8. If no existing step expresses the intent, do not work around it. Propose a
   domain-specific step first. After approval, implement it in `tests/steps/`,
   keep logic in `src/` with unit tests, and add an offline feature in
   `tests/features/` with one passing case. Show that it fails on wrong data.
9. Never run live tests (`BDD_*_LIVE=1`). Leave that to the user, and never
   weaken an assertion to make a test pass.
