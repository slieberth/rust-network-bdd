use cucumber::{given, when, then, World};

use bdd_hello_world::adaptors::local_shell::{
    LocalShellAdaptor,
    ShellOutput,
};

use bdd_hello_world::analyzers::textfsm::TextFsmRecord;
use bdd_hello_world::adaptors::ssh::{SshAdaptor, PersistentSshSession};

use bdd_hello_world::inventory::{Inventory, ResolvedHost};

use bdd_hello_world::{adaptors::rest::{RestAdaptor, RestRequest, RestResponse}, inventory::RestInventory};

use bdd_hello_world::adaptors::otg::{OtgAdaptor, FlowMetric, FlowSample, RateWindow, LatencyMetrics, PortMetric};

mod steps;
mod reporting;

#[derive(Debug, Default, World)]
pub struct TestWorld {
    variables: bdd_hello_world::variables::VariableStore,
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

    let report_file = "allure-results/cucumber.json";

    fs::create_dir_all("allure-results").unwrap();

    let file = fs::File::create(report_file).unwrap();

    let rest_live = matches!(std::env::var("BDD_REST_LIVE").as_deref(), Ok("1"));
    let ssh_live = matches!(std::env::var("BDD_SSH_LIVE").as_deref(), Ok("1"));
    let otg_live = matches!(std::env::var("BDD_OTG_LIVE").as_deref(), Ok("1"));
    assert!((rest_live as usize) + (ssh_live as usize) + (otg_live as usize) <= 1,
        "Select only one live feature directory");
    let feature_path = if otg_live {
        "tests/otg_live_features"
    } else if rest_live {
        "tests/rest_live_features"
    } else if ssh_live {
        if matches!(std::env::var("BDD_SSH_CLEANUP_FAILURE").as_deref(), Ok("1")) {
            "tests/cleanup_failure_features"
        } else {
            "tests/live_features"
        }
    } else {
        "tests/features"
    };

    // Live scenarios share a dedicated controller whose config is replaced per scenario.
    let runner = TestWorld::cucumber();
    let runner = if otg_live { runner.max_concurrent_scenarios(1) } else { runner };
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
                if let Some(session) = world.persistent_ssh.as_mut() {
                    let closed = session.close().await.expect("SSH scenario cleanup failed");
                    if closed > 0 {
                        tracing::info!("SSH scenario cleanup: closed {closed} session(s)");
                    }
                }
                otg_cleanup.expect("OTG scenario cleanup failed; manually verify traffic stopped");
                if let Some(mock) = world.otg_mock.take() { mock.finish().await; }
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

    let failed =
        writer::Stats::<TestWorld>::execution_has_failed(&result);

    drop(result);

    let count =
        reporting::prepare_allure_attachments(report_file)
            .expect("Cannot prepare Allure attachments");

    println!(
        "Allure CLI attachments formatted: {}",
        count
    );

    if failed {
        std::process::exit(1);
    }
}