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

#[given("an advanced mock OTG adaptor")]
async fn advanced_mock_connection(world: &mut TestWorld) {
    no_existing_otg(world);
    let mut config = BackToBack { tx_location:"localhost:5555".into(), rx_location:"localhost:5556".into(),
        packets:1000, pps:1000, frame_size:128 }.config().unwrap();
    // Independently specify the non-default values used by the advanced scenario.
    config["flows"][0]["duration"]["fixed_packets"]["packets"] = json!(2000);
    config["flows"][0]["rate"]["pps"] = json!(500);
    config["flows"][0]["size"]["fixed"] = json!(256);
    let control = |state: &str| json!({"choice":"traffic","traffic":{"choice":"flow_transmit",
        "flow_transmit":{"flow_names":["b2b"],"state":state}}});
    let sample_request = json!({"choice":"flow","flow":{"flow_names":["b2b"],
        "metric_names":["transmit","frames_tx","frames_rx","bytes_tx","bytes_rx",
            "frames_tx_rate","frames_rx_rate","tx_rate_bps","rx_rate_bps"]}});
    let flow_request = json!({"choice":"flow","flow":{"flow_names":["b2b"],
        "metric_names":["transmit","frames_tx","frames_rx"]}});
    let final_row = json!({"choice":"flow_metrics","flow_metrics":[
        {"name":"b2b","transmit":"stopped","frames_tx":"2000","frames_rx":"1995"}]});
    let server = MockOtg::start(vec![
        Exchange::post("/config", config.clone(), 200, json!({"warnings":[]})),
        Exchange::get("/config", config),
        Exchange::post("/control/state", control("start"), 200, json!({})),
        Exchange::post("/monitor/metrics", sample_request.clone(), 200, json!({"choice":"flow_metrics",
            "flow_metrics":[{"name":"b2b","transmit":"stopped","frames_tx":0,"frames_rx":0}]})),
        Exchange::post("/monitor/metrics", sample_request, 200, json!({"choice":"flow_metrics",
            "flow_metrics":[{"name":"b2b","transmit":"started","frames_tx":1000,"frames_rx":995,
                "bytes_tx":"256000","bytes_rx":"254720","frames_tx_rate":500.0,"frames_rx_rate":499.0,
                "tx_rate_bps":1024000.0,"rx_rate_bps":1021952.0}]})),
        Exchange::post("/monitor/metrics", flow_request.clone(), 200, final_row.clone()),
        Exchange::post("/monitor/metrics", flow_request, 200, final_row),
        Exchange::post("/control/state", control("stop"), 200, json!({})),
    ]).await;
    let endpoint = RestEndpoint { base_url:server.origin(), timeout_seconds:3, allow_http:true,
        auth:RestAuthRef::None, ca_cert:None };
    world.otg = Some(connect(&endpoint).await);
    world.otg_mock = Some(server);
}

#[given("a latency mock OTG adaptor")]
async fn latency_mock_connection(world: &mut TestWorld) {
    no_existing_otg(world);
    let mut config = BackToBack { tx_location:"localhost:5555".into(),rx_location:"localhost:5556".into(),
        packets:2000,pps:1000,frame_size:256 }.config().unwrap();
    config["flows"][0]["metrics"]["latency"] = json!({"enable":true,"mode":"cut_through"});
    let control = |state: &str| json!({"choice":"traffic","traffic":{"choice":"flow_transmit",
        "flow_transmit":{"flow_names":["b2b"],"state":state}}});
    let flow_request = json!({"choice":"flow","flow":{"flow_names":["b2b"],
        "metric_names":["transmit","frames_tx","frames_rx"]}});
    let final_row = json!({"choice":"flow_metrics","flow_metrics":[
        {"name":"b2b","transmit":"stopped","frames_tx":2000,"frames_rx":2000}]});
    let server = MockOtg::start(vec![
        Exchange::post("/config",config.clone(),200,json!({"warnings":[]})),
        Exchange::get("/config",config),
        Exchange::post("/control/state",control("start"),200,json!({})),
        Exchange::post("/monitor/metrics",flow_request.clone(),200,final_row.clone()),
        Exchange::post("/monitor/metrics",flow_request,200,final_row),
        Exchange::post("/monitor/metrics",json!({"choice":"flow","flow":{"flow_names":["b2b"],"metric_names":[]}}),
            200,json!({"choice":"flow_metrics","flow_metrics":[{"name":"b2b","transmit":"stopped",
                "frames_tx":"2000","frames_rx":"2000","latency":{"minimum_ns":1000.0,"average_ns":2000.0,"maximum_ns":5000.0}}]})),
        Exchange::post("/control/state",control("stop"),200,json!({})),
    ]).await;
    let endpoint = RestEndpoint { base_url:server.origin(),timeout_seconds:3,allow_http:true,
        auth:RestAuthRef::None,ca_cert:None };
    world.otg = Some(connect(&endpoint).await);
    world.otg_mock = Some(server);
}

#[given("a rate window mock OTG adaptor")]
async fn window_mock_connection(world: &mut TestWorld) {
    no_existing_otg(world);
    let config = BackToBack {tx_location:"localhost:5555".into(),rx_location:"localhost:5556".into(),
        packets:3000,pps:1000,frame_size:256}.config().unwrap();
    let control = |state: &str| json!({"choice":"traffic","traffic":{"choice":"flow_transmit",
        "flow_transmit":{"flow_names":["b2b"],"state":state}}});
    let sample_request = json!({"choice":"flow","flow":{"flow_names":["b2b"],"metric_names":
        ["transmit","frames_tx","frames_rx","bytes_tx","bytes_rx","frames_tx_rate","frames_rx_rate","tx_rate_bps","rx_rate_bps"]}});
    let sample = |frames: u64, pps: f64, bps: f64| json!({"choice":"flow_metrics","flow_metrics":[
        {"name":"b2b","transmit":"started","frames_tx":frames,"frames_rx":frames,
            "frames_tx_rate":1000.0,"frames_rx_rate":pps,"tx_rate_bps":2048000.0,"rx_rate_bps":bps}]});
    let flow_request = json!({"choice":"flow","flow":{"flow_names":["b2b"],"metric_names":["transmit","frames_tx","frames_rx"]}});
    let final_row = json!({"choice":"flow_metrics","flow_metrics":[
        {"name":"b2b","transmit":"stopped","frames_tx":3000,"frames_rx":3000}]});
    let server = MockOtg::start(vec![
        Exchange::post("/config",config.clone(),200,json!({"warnings":[]})),
        Exchange::get("/config",config),
        Exchange::post("/control/state",control("start"),200,json!({})),
        Exchange::post("/monitor/metrics",sample_request.clone(),200,sample(300,900.0,1843200.0)),
        Exchange::post("/monitor/metrics",sample_request.clone(),200,sample(600,1000.0,2048000.0)),
        Exchange::post("/monitor/metrics",sample_request,200,sample(900,950.0,1945600.0)),
        Exchange::post("/monitor/metrics",flow_request.clone(),200,final_row.clone()),
        Exchange::post("/monitor/metrics",flow_request,200,final_row),
        Exchange::post("/control/state",control("stop"),200,json!({})),
    ]).await;
    let endpoint = RestEndpoint {base_url:server.origin(),timeout_seconds:3,allow_http:true,
        auth:RestAuthRef::None,ca_cert:None};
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
    configure(world, tx, rx, 1000, 1000, 128, false).await;
}

#[when(expr = "I configure OTG back-to-back ports {string} and {string} with {int} frames at {int} pps and {int} bytes")]
async fn configure_advanced(world: &mut TestWorld, tx: String, rx: String, frames: u32, pps: u64, size: u32) {
    configure(world, tx, rx, frames, pps, size, false).await;
}

#[when(expr = "I configure OTG back-to-back ports {string} and {string} with {int} frames at {int} pps and {int} bytes with latency enabled")]
async fn configure_latency(world: &mut TestWorld, tx: String, rx: String, frames: u32, pps: u64, size: u32) {
    configure(world, tx, rx, frames, pps, size, true).await;
}

async fn configure(world: &mut TestWorld, tx: String, rx: String, frames: u32, pps: u64, size: u32, latency: bool) {
    world.otg_metric = None;
    world.otg_sample = None;
    world.otg_rate_window = None;
    world.otg_latency = None;
    world.otg_ports.clear();
    let builder = BackToBack { tx_location:tx, rx_location:rx, packets:frames, pps, frame_size:size };
    let config = if latency { builder.config_with_latency() } else { builder.config() }
        .expect("Invalid back-to-back config");
    let otg = world.otg.as_ref().expect("No OTG adaptor");
    let warnings = otg.set_config(&config).await.expect("OTG config failed");
    let returned = otg.get_config().await.expect("OTG get config failed");
    let flows = returned["flows"].as_array().expect("OTG config lacks flows");
    assert!(flows.iter().any(|f| f.get("name").and_then(|n| n.as_str()) == Some("b2b")),
        "OTG config read-back lacks expected flow");
    if latency {
        let flow = flows.iter().find(|f| f.get("name").and_then(|n| n.as_str()) == Some("b2b"))
            .expect("OTG config read-back lacks expected flow");
        assert_eq!(flow["metrics"]["latency"]["enable"], json!(true), "Latency instrumentation not enabled");
        assert_eq!(flow["metrics"]["latency"]["mode"], json!("cut_through"), "Latency mode not confirmed");
    }
    tracing::info!("OTG configured fixed {frames}-frame flow at {pps} pps, {size} bytes; latency={latency}; warnings: {warnings}");
}

#[when(expr = "I start OTG flow {string}")]
async fn start(world: &mut TestWorld, flow: String) {
    world.otg_metric = None;
    world.otg_sample = None;
    world.otg_rate_window = None;
    world.otg_latency = None;
    world.otg_ports.clear();
    let warnings = world.otg.as_mut().expect("No OTG adaptor").start(&[flow]).await.expect("OTG start failed");
    tracing::info!("OTG flow start accepted; warnings: {warnings}");
}

#[when(expr = "I wait for OTG flow {string} to finish {int} frames within {int} seconds")]
async fn wait(world: &mut TestWorld, flow: String, frames: u64, seconds: u64) {
    world.otg_metric = None;
    world.otg_latency = None;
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

#[when(expr = "I sample active OTG flow {string} within {int} seconds")]
async fn sample(world: &mut TestWorld, flow: String, seconds: u64) {
    world.otg_sample = None;
    let data = world.otg.as_ref().expect("No OTG adaptor")
        .wait_for_active_sample(&flow, Duration::from_secs(seconds)).await.expect("OTG active sample failed");
    tracing::info!("OTG ACTIVE SAMPLE: frames_tx={}, frames_rx={}, bytes_tx={:?}, bytes_rx={:?}, tx_pps={:?}, rx_pps={:?}, tx_bps={:?}, rx_bps={:?}",
        data.flow.frames_tx, data.flow.frames_rx, data.bytes_tx, data.bytes_rx,
        data.frames_tx_rate, data.frames_rx_rate, data.tx_rate_bps, data.rx_rate_bps);
    world.otg_sample = Some(data);
}

#[then(expr = "OTG sampled RX rate should be at least {int} pps")]
async fn rx_pps(world: &mut TestWorld, minimum: u64) {
    let v = world.otg_sample.as_ref().expect("No active OTG sample")
        .frames_rx_rate.expect("RX pps metric unavailable");
    assert!(minimum <= (1u64 << 53), "RX pps limit exceeds exact f64 integer range");
    assert!(v >= minimum as f64, "RX pps {v} below {minimum}");
}

#[then(expr = "OTG sampled RX rate should be at least {int} bps")]
async fn rx_bps(world: &mut TestWorld, minimum: u64) {
    let v = world.otg_sample.as_ref().expect("No active OTG sample")
        .rx_rate_bps.expect("RX bps metric unavailable");
    assert!(minimum <= (1u64 << 53), "RX bps limit exceeds exact f64 integer range");
    assert!(v >= minimum as f64, "RX bps {v} below {minimum}");
}

#[when(expr = "I collect {int} OTG rate samples for flow {string} every {int} ms within {int} seconds")]
async fn collect_rate_window(world: &mut TestWorld, count: u32, name: String, interval: u64, deadline: u64) {
    world.otg_rate_window = None;
    let window = world.otg.as_ref().expect("No OTG adaptor")
        .rate_window(&name,count,Duration::from_millis(interval),Duration::from_secs(deadline))
        .await.expect("OTG rate window failed");
    for (index,sample) in window.samples().iter().enumerate() {
        tracing::info!("OTG RATE SAMPLE {}: frames_tx={}, frames_rx={}, tx_pps={:?}, rx_pps={:?}, tx_bps={:?}, rx_bps={:?}",
            index+1,sample.flow.frames_tx,sample.flow.frames_rx,sample.frames_tx_rate,sample.frames_rx_rate,
            sample.tx_rate_bps,sample.rx_rate_bps);
    }
    tracing::info!("OTG RATE WINDOW: samples={}, tx_pps={:?}, rx_pps={:?}, tx_bps={:?}, rx_bps={:?}",
        window.samples().len(),window.tx_pps(),window.rx_pps(),window.tx_bps(),window.rx_bps());
    world.otg_rate_window = Some(window);
}

#[then(expr = "every OTG rate sample should have RX rate at least {int} pps")]
async fn window_rx_pps(world: &mut TestWorld, minimum: u64) {
    let rates = world.otg_rate_window.as_ref().expect("No OTG rate window")
        .rx_pps().expect("RX pps metric missing in rate window");
    assert!(minimum <= (1u64 << 53), "RX pps limit exceeds exact f64 integer range");
    assert!(rates.minimum >= minimum as f64, "Minimum sampled RX pps {} below {minimum}",rates.minimum);
}

#[then(expr = "every OTG rate sample should have RX rate at least {int} bps")]
async fn window_rx_bps(world: &mut TestWorld, minimum: u64) {
    let rates = world.otg_rate_window.as_ref().expect("No OTG rate window")
        .rx_bps().expect("RX bps metric missing in rate window");
    assert!(minimum <= (1u64 << 53), "RX bps limit exceeds exact f64 integer range");
    assert!(rates.minimum >= minimum as f64, "Minimum sampled RX bps {} below {minimum}",rates.minimum);
}

#[then(expr = "OTG flow loss should be at most {int} basis points")]
async fn loss_limit(world: &mut TestWorld, maximum: u32) {
    let row = world.otg_metric.as_ref().expect("No completed OTG flow metric");
    let lost = row.lost_frames().expect("Invalid counters for unicast loss");
    tracing::info!("OTG LOSS: frames_tx={}, frames_rx={}, lost_frames={}, loss_percent={:.6}, limit_basis_points={maximum}",
        row.frames_tx, row.frames_rx, lost, lost as f64 / row.frames_tx as f64 * 100.0);
    assert!(row.loss_within_basis_points(maximum).expect("Invalid loss limit"), "OTG flow loss exceeds {maximum} basis points");
}

#[when(expr = "I read OTG latency for completed flow {string}")]
async fn read_latency(world: &mut TestWorld, name: String) {
    world.otg_latency = None;
    let completed = world.otg_metric.as_ref().expect("No completed OTG flow metric");
    assert_eq!(completed.name, name, "Latency flow does not match completed flow");
    let sample = world.otg.as_ref().expect("No OTG adaptor").completed_latency(&name)
        .await.expect("OTG latency query failed").expect("OTG latency unavailable (missing, empty or all-zero)");
    assert_eq!(&sample.flow, completed, "Latency counters differ from completed sample");
    tracing::info!("OTG LATENCY: minimum_ns={}, average_ns={}, maximum_ns={}",
        sample.latency.minimum_ns, sample.latency.average_ns, sample.latency.maximum_ns);
    world.otg_latency = Some(sample.latency);
}

#[then(expr = "OTG {word} latency should be at most {int} ns")]
async fn latency_limit(world: &mut TestWorld, kind: String, maximum: u64) {
    let metric = world.otg_latency.as_ref().expect("No OTG latency sample");
    assert!(maximum <= (1u64 << 53), "Latency limit exceeds exact f64 integer range");
    let value = match kind.as_str() {
        "minimum" => metric.minimum_ns,
        "average" => metric.average_ns,
        "maximum" => metric.maximum_ns,
        _ => panic!("Unknown latency field; use minimum, average or maximum"),
    };
    assert!(value <= maximum as f64, "OTG {kind} latency {value} ns exceeds {maximum} ns");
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
