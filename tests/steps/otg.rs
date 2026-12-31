use crate::TestWorld;
use bdd_hello_world::{
    adaptors::{otg::{BackToBack, OtgAdaptor, TransmitState}, rest::RestAdaptor},
    credentials::{CredentialProvider, VaultrsBackend, VaultCredentialProvider},
    inventory::{RestAuthRef, RestEndpoint, RestInventory},
};
use cucumber::{given, when, then};
use serde_json::json;
use std::time::Duration;

#[path = "../support/otg_mock.rs"]
pub(crate) mod mock;
use mock::{Exchange, MockOtg};

async fn connect(endpoint: &RestEndpoint) -> OtgAdaptor {
    let vault = if matches!(&endpoint.auth, RestAuthRef::BasicVault { .. }) {
        Some(VaultCredentialProvider::new(VaultrsBackend::from_env().expect("Invalid Vault configuration")))
    } else { None };
    let rest = RestAdaptor::from_endpoint(endpoint, vault.as_ref().map(|p| p as &dyn CredentialProvider))
        .await.expect("Cannot initialize OTG REST transport");
    OtgAdaptor::new(rest)
}
fn no_existing_otg(world: &TestWorld) {
    assert!(world.otg.is_none(), "Only one OTG adaptor per scenario");
}

#[given(expr = "an OTG adaptor for {string}")]
async fn live_connection(world: &mut TestWorld, name: String) {
    no_existing_otg(world);
    assert_eq!(std::env::var("BDD_OTG_LIVE").as_deref(), Ok("1"), "OTG live opt-in required");
    let file = std::env::var_os("BDD_OTG_INVENTORY").expect("BDD_OTG_INVENTORY is required");
    let inventory = RestInventory::from_file(file).expect("Invalid OTG endpoint inventory");
    world.otg = Some(connect(inventory.resolve(&name).expect("Unknown OTG endpoint")).await);
}

#[given("a mock OTG adaptor")]
async fn mock_connection(world: &mut TestWorld) {
    no_existing_otg(world);
    let config = BackToBack { tx_location:"localhost:5555".into(), rx_location:"localhost:5556".into(),
        packets:1000, pps:1000, frame_size:128 }.config().unwrap();
    let control = |state: &str| json!({"choice":"traffic","traffic":{"choice":"flow_transmit",
        "flow_transmit":{"flow_names":["b2b"],"state":state}}});
    let flow_request = json!({"choice":"flow","flow":{"flow_names":["b2b"],
        "metric_names":["transmit","frames_tx","frames_rx"]}});
    let row = |state: &str, tx: u64, rx: u64| json!({"choice":"flow_metrics","flow_metrics":[
        {"name":"b2b","transmit":state,"frames_tx":tx.to_string(),"frames_rx":rx.to_string()}]});
    let server = MockOtg::start(vec![
        Exchange::get("/capabilities/version", json!({"api_spec_version":"1.73.0","app_version":"mock"})),
        Exchange::post("/config", config.clone(), 200, json!({"warnings":[]})),
        Exchange::get("/config", config),
        Exchange::post("/control/state", control("start"), 200, json!({})),
        Exchange::post("/monitor/metrics", flow_request.clone(), 200, row("stopped",0,0)),
        Exchange::post("/monitor/metrics", flow_request.clone(), 200, row("started",600,599)),
        Exchange::post("/monitor/metrics", flow_request.clone(), 200, row("stopped",1000,1000)),
        Exchange::post("/monitor/metrics", flow_request, 200, row("stopped",1000,1000)),
        Exchange::post("/monitor/metrics", json!({"choice":"port","port":{"port_names":["tx","rx"],
            "column_names":["frames_tx","frames_rx"]}}), 200, json!({"choice":"port_metrics","port_metrics":[
                {"name":"tx","frames_tx":"1000","frames_rx":0},{"name":"rx","frames_tx":0,"frames_rx":"1000"}]})),
        Exchange::post("/control/state", control("stop"), 200, json!({})),
    ]).await;
    let endpoint = RestEndpoint { base_url:server.origin(), timeout_seconds:3, allow_http:true,
        auth:RestAuthRef::None, ca_cert:None };
    world.otg = Some(connect(&endpoint).await);
    world.otg_mock = Some(server);
}

#[when("I read the OTG version")]
async fn version(world: &mut TestWorld) {
    let version = world.otg.as_ref().expect("No OTG adaptor").version().await.expect("OTG version failed");
    assert!(version.as_object().is_some_and(|o| !o.is_empty()), "OTG version object empty");
    tracing::info!("OTG version endpoint returned a nonempty object");
}

#[when(expr = "I configure OTG back-to-back ports {string} and {string}")]
async fn config(world: &mut TestWorld, tx: String, rx: String) {
    // Initial qualification is explicitly finite: 1000 frames, 1000 pps, 128 bytes.
    let config = BackToBack { tx_location:tx, rx_location:rx, packets:1000, pps:1000, frame_size:128 }
        .config().expect("Invalid back-to-back config");
    let otg = world.otg.as_ref().expect("No OTG adaptor");
    let warnings = otg.set_config(&config).await.expect("OTG config failed");
    let returned = otg.get_config().await.expect("OTG get config failed");
    let flows = returned["flows"].as_array().expect("OTG config lacks flows");
    assert!(flows.iter().any(|f| f.get("name").and_then(|n| n.as_str()) == Some("b2b")),
        "OTG config read-back lacks expected flow");
    tracing::info!("OTG configured fixed 1000-frame flow at 1000 pps, 128 bytes; warnings: {warnings}");
}

#[when(expr = "I start OTG flow {string}")]
async fn start(world: &mut TestWorld, flow: String) {
    world.otg_metric = None;
    world.otg_ports.clear();
    let warnings = world.otg.as_mut().expect("No OTG adaptor").start(&[flow]).await.expect("OTG start failed");
    tracing::info!("OTG flow start accepted; warnings: {warnings}");
}

#[when(expr = "I wait for OTG flow {string} to finish {int} frames within {int} seconds")]
async fn wait(world: &mut TestWorld, flow: String, frames: u64, seconds: u64) {
    world.otg_metric = None;
    let metric = world.otg.as_ref().expect("No OTG adaptor")
        .wait_for_flow(&flow, frames, Duration::from_secs(seconds)).await.expect("OTG flow completion failed");
    tracing::info!("OTG FLOW METRICS: state={:?}, frames_tx={}, frames_rx={}",
        metric.transmit, metric.frames_tx, metric.frames_rx);
    world.otg_metric = Some(metric);
}

#[then(expr = "OTG flow should have transmitted {int} frames and received {int} frames")]
async fn validate_flow(world: &mut TestWorld, tx: u64, rx: u64) {
    let metric = world.otg_metric.as_ref().expect("No completed OTG flow metric");
    assert_eq!(metric.transmit, TransmitState::Stopped);
    assert_eq!(metric.frames_tx, tx);
    assert_eq!(metric.frames_rx, rx);
    assert!(metric.frames_tx > 0);
}

#[when(expr = "I read OTG port metrics for {string} and {string}")]
async fn ports(world: &mut TestWorld, tx: String, rx: String) {
    world.otg_ports.clear();
    world.otg_ports = world.otg.as_ref().expect("No OTG adaptor").port_metrics(&[tx,rx])
        .await.expect("OTG port metrics failed");
    for row in &world.otg_ports {
        tracing::info!("OTG PORT METRIC: frames_tx={}, frames_rx={}", row.frames_tx, row.frames_rx);
    }
}
#[then(expr = "OTG port {string} should have transmitted at least {int} frames")]
async fn check_tx(world: &mut TestWorld, name: String, count: u64) {
    let matches: Vec<_> = world.otg_ports.iter().filter(|row| row.name == name).collect();
    assert_eq!(matches.len(), 1);
    assert!(matches[0].frames_tx >= count, "OTG port TX below expectation");
}
#[then(expr = "OTG port {string} should have received at least {int} frames")]
async fn check_rx(world: &mut TestWorld, name: String, count: u64) {
    let matches: Vec<_> = world.otg_ports.iter().filter(|row| row.name == name).collect();
    assert_eq!(matches.len(), 1);
    assert!(matches[0].frames_rx >= count, "OTG port RX below expectation");
}
#[when("I stop OTG traffic")]
async fn stop(world: &mut TestWorld) {
    let warnings = world.otg.as_mut().expect("No OTG adaptor").stop().await.expect("OTG stop failed");
    tracing::info!("OTG stop accepted; warnings: {warnings}");
}
