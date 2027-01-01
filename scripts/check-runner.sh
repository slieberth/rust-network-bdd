#!/usr/bin/env bash
# Intentional failures run outside the ordinary offline Cucumber directory.
set -euo pipefail
cd "$(dirname "$0")/.."
unset BDD_SSH_LIVE BDD_REST_LIVE BDD_OTG_LIVE BDD_SSH_CLEANUP_FAILURE
unset BDD_FEATURE_PATH BDD_ALLURE_RESULTS_DIR
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export BDD_CONTRACT_LOCK="$tmp/exclusive"

run_case() {
    local name=$1 path=$2 expected=$3 marker=$4
    shift 4
    local output="$tmp/$name.log" dir="$tmp/$name-results"
    local status=0
    BDD_FEATURE_PATH="$path" BDD_ALLURE_RESULTS_DIR="$dir" \
        cargo test --locked --test cucumber -- "$@" >"$output" 2>&1 || status=$?
    if [[ "$expected" == pass ]]; then
        [[ "$status" -eq 0 ]] || { cat "$output"; return 1; }
    else
        [[ "$status" -ne 0 ]] || { cat "$output"; echo "Unexpected success: $name"; return 1; }
    fi
    grep -Fq "$marker" "$output" || { cat "$output"; return 1; }
    # Require formatted JSON even on intentional test failures; compilation errors
    # or missing reports must not count as a successful negative contract test.
    [[ -s "$dir/cucumber.json" ]] || { cat "$output"; return 1; }
    echo "PASS: $name"
}

base=tests/runner_contract_features
run_case serial "$base/pass" pass "2 scenarios (2 passed)" --concurrency 8
run_case single_file "$base/pass/serial.feature" pass "2 scenarios (2 passed)" --tags @runner_contract
run_case empty_selection "$base/pass" fail "BDD execution failed: no steps matched" --tags @never_matches_contract
run_case assertion "$base/assertion.feature" fail "BDD execution failed"
run_case undefined "$base/undefined.feature" fail "BDD execution failed"
run_case stale "$base/stale.feature" fail "No command output"
run_case ssh_guard "$base/ssh_guard.feature" fail "SSH live opt-in required"
run_case rest_guard "$base/rest_guard.feature" fail "REST live opt-in required"
run_case otg_guard "$base/otg_guard.feature" fail "OTG live opt-in required"

echo "Runner contract: 9 checks passed"
