use cucumber::{given, when, then, World};

use network_bdd_rs::adaptors::local_shell::{
    LocalShellAdaptor,
    ShellOutput,
};

use network_bdd_rs::analyzers::textfsm::TextFsmRecord;
use network_bdd_rs::adaptors::ssh::{SshAdaptor, PersistentSshSession};

use network_bdd_rs::inventory::{Inventory, ResolvedHost};

use network_bdd_rs::{adaptors::rest::{RestAdaptor, RestRequest, RestResponse}, inventory::RestInventory};

use network_bdd_rs::adaptors::otg::{OtgAdaptor, FlowMetric, FlowSample, RateWindow, LatencyMetrics, PortMetric};

mod steps;
mod reporting;
mod lint;

#[derive(Debug, Default, World)]
pub struct TestWorld {
    variables: network_bdd_rs::variables::VariableStore,
    resolve_runtime_variables: bool,
    name: String,
    greeting: String,
    local_shell: Option<LocalShellAdaptor>,
    ssh: Option<SshAdaptor>,
    persistent_ssh: Option<PersistentSshSession>,
    shell_output: Option<ShellOutput>,
    textfsm_records: Option<Vec<TextFsmRecord>>,
    json_document: Option<serde_json::Value>,
    inventory: Option<Inventory>,
    inventory_host: Option<ResolvedHost>,
    rest_inventory: Option<RestInventory>,
    rest: Option<RestAdaptor>,
    rest_request: Option<RestRequest>,
    rest_response: Option<RestResponse>,
    otg: Option<OtgAdaptor>,
    otg_metric: Option<FlowMetric>,
    otg_sample: Option<FlowSample>,
    otg_rate_window: Option<RateWindow>,
    otg_latency: Option<LatencyMetrics>,
    otg_ports: Vec<PortMetric>,
    otg_mock: Option<steps::otg::mock::MockOtg>,
}


impl TestWorld {
    fn resolve_runtime(&self, input: &str) -> Result<String, String> {
        if self.resolve_runtime_variables {
            self.variables.resolve(input).map_err(|error| error.to_string())
        } else {
            Ok(input.to_owned())
        }
    }
}

#[given(expr = "my name is {string}")]
async fn set_name(
    world: &mut TestWorld,
    name: String,
) {
    world.name = name;
}

#[when("I generate a greeting")]
async fn generate_greeting(world: &mut TestWorld) {
    world.greeting = format!("Hello {}!", world.name);
}

#[then(expr = "the greeting should be {string}")]
async fn check_greeting(
    world: &mut TestWorld,
    expected: String,
) {
    assert_eq!(world.greeting, expected);
}

#[tokio::main]
async fn main() {
    use cucumber::{writer, WriterExt as _};
    use std::fs;

    use std::{env, path::PathBuf};
    fn flag(name: &str) -> bool {
        match env::var(name) {
            Ok(value) if value == "1" => true,
            Ok(value) if value == "0" => false,
            Err(env::VarError::NotPresent) => false,
            _ => panic!("Invalid {name}: use 0 or 1"),
        }
    }

    let rest_live = flag("BDD_REST_LIVE");
    let ssh_live = flag("BDD_SSH_LIVE");
    let otg_live = flag("BDD_OTG_LIVE");
    let cleanup_failure = flag("BDD_SSH_CLEANUP_FAILURE");
    let custom = env::var_os("BDD_FEATURE_PATH").map(PathBuf::from);
    assert!(!cleanup_failure || (ssh_live && custom.is_none()),
        "BDD_SSH_CLEANUP_FAILURE requires bundled SSH live features");
    let live_count = (rest_live as usize) + (ssh_live as usize) + (otg_live as usize);
    assert!(custom.is_some() || live_count <= 1,
        "Select only one bundled live feature directory; use BDD_FEATURE_PATH for combined tests");
    let serial = custom.is_some() || live_count > 0;
    let feature_path = custom.unwrap_or_else(|| PathBuf::from(if otg_live {
        "tests/otg_live_features"
    } else if rest_live {
        "tests/rest_live_features"
    } else if ssh_live {
        if cleanup_failure { "tests/cleanup_failure_features" } else { "tests/live_features" }
    } else {
        "tests/features"
    }));
    assert!(!feature_path.as_os_str().is_empty() &&
        (feature_path.is_dir() || (feature_path.is_file() &&
            feature_path.extension().is_some_and(|ext| ext == "feature"))),
        "BDD feature path must be an existing directory or .feature file");

    // Static check only: no step is executed, no adaptor is opened.
    if flag("BDD_LINT") {
        std::process::exit(if lint::check(&feature_path) { 0 } else { 1 });
    }

    let report_dir = env::var_os("BDD_ALLURE_RESULTS_DIR").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("allure-results"));
    assert!(!report_dir.as_os_str().is_empty(), "BDD_ALLURE_RESULTS_DIR must not be empty");
    fs::create_dir_all(&report_dir).expect("Cannot create Allure results directory");
    let report_file = report_dir.join("cucumber.json");
    let file = fs::File::create(&report_file).expect("Cannot create Cucumber JSON report");

    // A real or custom scenario must never overlap another scenario in this process,
    // even when a CLI concurrency override is passed. Preserve the standard @serial tag.
    let runner = TestWorld::cucumber().which_scenario(move |feature, rule, scenario| {
        if serial || scenario.tags.iter().chain(rule.iter().flat_map(|r| &r.tags))
            .chain(&feature.tags).any(|tag| tag == "serial")
        {
            cucumber::ScenarioType::Serial
        } else {
            cucumber::ScenarioType::Concurrent
        }
    });
    let result = runner
        .after(|_, _, _, _, world| Box::pin(async move {
            if let Some(world) = world {
                // Attempt both cleanups even if either reports an error.
                let otg_cleanup = if let Some(otg) = world.otg.as_mut() {
                    if otg.has_pending_stop() {
                        let result = otg.stop().await;
                        if result.is_ok() { tracing::info!("OTG scenario cleanup: stopped tracked flows"); }
                        result.map(|_| ())
                    } else { Ok(()) }
                } else { Ok(()) };
                let ssh_cleanup = if let Some(session) = world.persistent_ssh.as_mut() {
                    session.close().await.map(|closed| {
                        if closed > 0 {
                            tracing::info!("SSH scenario cleanup: closed {closed} session(s)");
                        }
                    })
                } else { Ok(()) };
                // Report both errors separately before failing the hook.
                if otg_cleanup.is_err() { tracing::error!("OTG scenario cleanup failed; manually verify traffic stopped"); }
                if ssh_cleanup.is_err() { tracing::error!("SSH scenario cleanup failed"); }
                if let Some(mock) = world.otg_mock.take() { mock.finish().await; }
                assert!(otg_cleanup.is_ok() && ssh_cleanup.is_ok(), "Scenario adaptor cleanup failed");
            }
        }))
        .init_tracing()
        .with_writer(
            writer::Basic::stdout()
                .summarized()
                .tee::<TestWorld, _>(
                    writer::Json::for_tee(file)
                )
                .normalized()
        )
        .run(feature_path)
        .await;

    let failed = writer::Stats::<TestWorld>::execution_has_failed(&result);
    let passed = writer::Stats::<TestWorld>::passed_steps(&result);
    let skipped = writer::Stats::<TestWorld>::skipped_steps(&result);
    let failed_steps = writer::Stats::<TestWorld>::failed_steps(&result);
    let empty = passed == 0 && skipped == 0 && failed_steps == 0;

    drop(result);

    let count =
        reporting::prepare_allure_attachments(&report_file)
            .expect("Cannot prepare Allure attachments");

    println!(
        "Allure CLI attachments formatted: {}",
        count
    );

    if failed {
        eprintln!("BDD execution failed");
    } else if skipped > 0 {
        eprintln!("BDD execution failed: skipped or undefined steps");
    } else if empty {
        eprintln!("BDD execution failed: no steps matched");
    }
    if failed || skipped > 0 || empty {
        std::process::exit(1);
    }
}