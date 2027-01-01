//! Small vendor-neutral OTG REST client (Open Traffic Generator models v1.73.0).
//! Uses the qualified REST transport; no vendor SDK, shell process or insecure TLS.
use super::rest::{RestAdaptor, RestError, RestRequest};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeSet, fmt, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OtgError {
    Rest(RestError),
    HttpStatus(u16),
    InvalidResponse,
    InvalidConfig,
    InvalidNames,
    TrafficPending,
    NoMatchingMetric,
    Timeout,
}
impl fmt::Display for OtgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rest(e) => write!(f, "OTG REST: {e}"),
            Self::HttpStatus(s) => write!(f, "OTG HTTP status {s}"),
            Self::InvalidResponse => f.write_str("invalid OTG response"),
            Self::InvalidConfig => f.write_str("invalid OTG configuration"),
            Self::InvalidNames => f.write_str("OTG requires nonempty unique resource names"),
            Self::TrafficPending => f.write_str("stop tracked OTG traffic before starting or reconfiguring"),
            Self::NoMatchingMetric => f.write_str("expected exactly one metric row for the named resource"),
            Self::Timeout => f.write_str("OTG flow completion deadline exceeded"),
        }
    }
}
impl std::error::Error for OtgError {}
impl From<RestError> for OtgError {
    fn from(value: RestError) -> Self { Self::Rest(value) }
}

/// Small typed configuration builder; emits the standard OTG JSON choices.
/// Locations are backend-specific strings supplied by the lab operator.
#[derive(Clone, Debug)]
pub struct BackToBack {
    pub tx_location: String,
    pub rx_location: String,
    pub packets: u32,
    pub pps: u64,
    pub frame_size: u32,
}
impl BackToBack {
    pub fn config(&self) -> Result<Value, OtgError> {
        if self.tx_location.trim().is_empty() || self.rx_location.trim().is_empty()
            || self.tx_location == self.rx_location
            || self.tx_location.chars().any(char::is_control)
            || self.rx_location.chars().any(char::is_control)
            || self.packets == 0 || self.pps == 0 || !(64..=1518).contains(&self.frame_size) {
            return Err(OtgError::InvalidConfig);
        }
        Ok(json!({
            "ports": [
                {"name":"tx", "location": self.tx_location},
                {"name":"rx", "location": self.rx_location}
            ],
            "flows": [{
                "name":"b2b",
                "tx_rx":{"choice":"port","port":{"tx_name":"tx","rx_names":["rx"]}},
                "packet":[
                    {"choice":"ethernet","ethernet":{
                        "src":{"choice":"value","value":"02:00:00:00:00:01"},
                        "dst":{"choice":"value","value":"02:00:00:00:00:02"}}},
                    {"choice":"ipv4","ipv4":{
                        "src":{"choice":"value","value":"192.0.2.1"},
                        "dst":{"choice":"value","value":"192.0.2.2"}}},
                    {"choice":"udp","udp":{
                        "src_port":{"choice":"value","value":5001},
                        "dst_port":{"choice":"value","value":5002}}}
                ],
                "duration":{"choice":"fixed_packets","fixed_packets":{"packets":self.packets}},
                "rate":{"choice":"pps","pps":self.pps},
                "size":{"choice":"fixed","fixed":self.frame_size},
                "metrics":{"enable":true}
            }]
        }))
    }
    /// Explicit opt-in; instrumentation may modify the packet payload.
    /// Cut-through is the OTG first-bit to first-bit measurement mode.
    pub fn config_with_latency(&self) -> Result<Value, OtgError> {
        let mut config = self.config()?;
        config["flows"][0]["metrics"]["latency"] = json!({"enable":true,"mode":"cut_through"});
        Ok(config)
    }

}

fn names_valid(names: &[String]) -> bool {
    !names.is_empty() && names.iter().all(|n| !n.trim().is_empty() && !n.chars().any(char::is_control))
        && names.iter().collect::<BTreeSet<_>>().len() == names.len()
}

// Some OTG HTTP implementations encode protobuf uint64 as decimal strings.
// Preserve full precision instead of going through floating point.
fn counter<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Wire { Number(u64), Decimal(String) }
    match Wire::deserialize(d)? {
        Wire::Number(n) => Ok(n),
        Wire::Decimal(s) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) =>
            s.parse().map_err(serde::de::Error::custom),
        Wire::Decimal(_) => Err(serde::de::Error::custom("invalid counter")),
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TransmitState { Started, Stopped, Paused }

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct FlowMetric {
    pub name: String,
    pub transmit: TransmitState,
    #[serde(deserialize_with = "counter")]
    pub frames_tx: u64,
    #[serde(deserialize_with = "counter")]
    pub frames_rx: u64,
}

impl FlowMetric {
    /// Loss for a completed unicast flow with one expected RX frame per TX.
    /// Empty flows and RX > TX have no meaningful loss percentage.
    pub fn lost_frames(&self) -> Result<u64, OtgError> {
        if self.transmit != TransmitState::Stopped || self.frames_tx == 0 {
            return Err(OtgError::InvalidResponse);
        }
        self.frames_tx.checked_sub(self.frames_rx).ok_or(OtgError::InvalidResponse)
    }

    /// Integer basis points (1 = 0.01%); no floating-point comparison or overflow.
    pub fn loss_within_basis_points(&self, maximum: u32) -> Result<bool, OtgError> {
        if maximum > 10_000 { return Err(OtgError::InvalidConfig); }
        let lost = u128::from(self.lost_frames()?);
        Ok(lost * 10_000 <= u128::from(self.frames_tx) * u128::from(maximum))
    }
}

fn optional_counter<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    let v = Option::<Value>::deserialize(d)?;
    v.map(|value| counter(value).map_err(serde::de::Error::custom)).transpose()
}

/// A distinct live sample: current rates are not averages over the whole run.
/// Absent optional metrics remain None and must not be interpreted as zero.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct FlowSample {
    #[serde(flatten)]
    pub flow: FlowMetric,
    #[serde(default, deserialize_with = "optional_counter")]
    pub bytes_tx: Option<u64>,
    #[serde(default, deserialize_with = "optional_counter")]
    pub bytes_rx: Option<u64>,
    pub frames_tx_rate: Option<f64>,
    pub frames_rx_rate: Option<f64>,
    pub tx_rate_bps: Option<f64>,
    pub rx_rate_bps: Option<f64>,
}
impl FlowSample {
    fn valid_rates(&self) -> bool {
        [self.frames_tx_rate, self.frames_rx_rate, self.tx_rate_bps, self.rx_rate_bps]
            .into_iter().flatten().all(|v| v.is_finite() && v >= 0.0)
    }
}

/// Summary across equally requested active samples, not a time-weighted
/// average, a packet-level jitter estimate, or an RFC 2544 benchmark.
#[derive(Clone, Debug, PartialEq)]
pub struct RateStats {
    pub minimum: f64,
    pub average: f64,
    pub maximum: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct RateWindow {
    samples: Vec<FlowSample>,
}
impl RateWindow {
    pub fn samples(&self) -> &[FlowSample] { &self.samples }

    fn stats(&self, get: impl Fn(&FlowSample) -> Option<f64>) -> Option<RateStats> {
        let first = get(self.samples.first()?)?;
        let mut stats = RateStats { minimum:first,average:first,maximum:first };
        for (index, sample) in self.samples.iter().enumerate().skip(1) {
            let value = get(sample)?;
            stats.minimum = stats.minimum.min(value);
            stats.maximum = stats.maximum.max(value);
            // Incremental mean avoids summing large finite f64 values.
            stats.average += (value - stats.average) / (index + 1) as f64;
        }
        Some(stats)
    }
    pub fn tx_pps(&self) -> Option<RateStats> { self.stats(|s| s.frames_tx_rate) }
    pub fn rx_pps(&self) -> Option<RateStats> { self.stats(|s| s.frames_rx_rate) }
    pub fn tx_bps(&self) -> Option<RateStats> { self.stats(|s| s.tx_rate_bps) }
    pub fn rx_bps(&self) -> Option<RateStats> { self.stats(|s| s.rx_rate_bps) }
}

/// Require a genuinely advancing active stream; unchanged TX means the
/// next sample is stale, and a stopped or reset flow cannot pass.
fn valid_next_sample(previous: &FlowSample, next: &FlowSample) -> bool {
    next.flow.name == previous.flow.name
        && next.flow.transmit == TransmitState::Started
        && next.flow.frames_tx > previous.flow.frames_tx
        && next.flow.frames_rx >= previous.flow.frames_rx
        && next.frames_tx_rate.is_some_and(|v| v > 0.0)
        && next.frames_rx_rate.is_some()
}

#[derive(Deserialize)]
struct SampleResponse { choice: Option<String>, flow_metrics: Vec<FlowSample> }

/// Backend-measured latency in nanoseconds (not a derived jitter estimate).
#[derive(Clone, Debug, PartialEq)]
pub struct LatencyMetrics {
    pub minimum_ns: f64,
    pub average_ns: f64,
    pub maximum_ns: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct LatencySample {
    pub flow: FlowMetric,
    pub latency: LatencyMetrics,
}

#[derive(Deserialize)]
struct LatencyWire {
    minimum_ns: Option<f64>,
    average_ns: Option<f64>,
    maximum_ns: Option<f64>,
}
impl LatencyWire {
    fn validated(self) -> Result<Option<LatencyMetrics>, OtgError> {
        match (self.minimum_ns, self.average_ns, self.maximum_ns) {
            (None,None,None) => Ok(None),
            (Some(minimum),Some(average),Some(maximum))
                if minimum.is_finite() && average.is_finite() && maximum.is_finite()
                    && minimum >= 0.0 && minimum <= average && average <= maximum => {
                // All-zero triples cannot establish instrumentation in this lab.
                if maximum == 0.0 { return Ok(None); }
                Ok(Some(LatencyMetrics {minimum_ns:minimum,average_ns:average,maximum_ns:maximum}))
            }
            _ => Err(OtgError::InvalidResponse),
        }
    }
}

#[derive(Deserialize)]
struct LatencyRow {
    #[serde(flatten)]
    flow: FlowMetric,
    latency: Option<LatencyWire>,
}
#[derive(Deserialize)]
struct LatencyResponse { choice: Option<String>, flow_metrics: Vec<LatencyRow> }

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct PortMetric {
    pub name: String,
    #[serde(deserialize_with = "counter")]
    pub frames_tx: u64,
    #[serde(deserialize_with = "counter")]
    pub frames_rx: u64,
}

#[derive(Deserialize)]
struct FlowResponse { choice: Option<String>, flow_metrics: Vec<FlowMetric> }
#[derive(Deserialize)]
struct PortResponse { choice: Option<String>, port_metrics: Vec<PortMetric> }

pub struct OtgAdaptor {
    rest: RestAdaptor,
    // Set BEFORE sending start. Transport errors are ambiguous: cleanup must
    // still attempt a stop for exactly these flows. Never implicitly stop all.
    pending_stop: Vec<String>,
}
impl fmt::Debug for OtgAdaptor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OtgAdaptor").field("pending_stop_count", &self.pending_stop.len()).finish()
    }
}
impl OtgAdaptor {
    pub fn new(rest: RestAdaptor) -> Self { Self { rest, pending_stop: Vec::new() } }
    pub fn has_pending_stop(&self) -> bool { !self.pending_stop.is_empty() }

    async fn request(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, OtgError> {
        let mut req = RestRequest::new(method, path);
        req.header("accept", "application/json")?;
        if let Some(value) = body { req.json_body(value); }
        let response = self.rest.execute(req).await?;
        if response.status != 200 { return Err(OtgError::HttpStatus(response.status)); }
        if response.body.trim().is_empty() { return Ok(Value::Null); }
        serde_json::from_str(&response.body).map_err(|_| OtgError::InvalidResponse)
    }

    async fn action(&self, path: &str, body: &Value) -> Result<usize, OtgError> {
        let response = self.request("POST", path, Some(body)).await?;
        // OTG success has a warning object; accept empty HTTP 200 for older
        // implementations, but never silently accept an error-shaped object.
        if response.is_null() { return Ok(0); }
        let obj = response.as_object().ok_or(OtgError::InvalidResponse)?;
        if obj.contains_key("errors") || obj.contains_key("code") { return Err(OtgError::InvalidResponse); }
        match obj.get("warnings") {
            None => Ok(0),
            Some(Value::Array(warnings)) if warnings.iter().all(Value::is_string) => Ok(warnings.len()),
            _ => Err(OtgError::InvalidResponse),
        }
    }

    pub async fn version(&self) -> Result<Value, OtgError> {
        let v = self.request("GET", "/capabilities/version", None).await?;
        if !v.is_object() { return Err(OtgError::InvalidResponse); }
        Ok(v)
    }

    pub async fn get_config(&self) -> Result<Value, OtgError> {
        let v = self.request("GET", "/config", None).await?;
        if !v.is_object() { return Err(OtgError::InvalidResponse); }
        Ok(v)
    }

    /// The caller must own an isolated OTG instance: this replaces its config.
    /// Full OTG JSON is accepted; the server validates the complete schema.
    pub async fn set_config(&self, config: &Value) -> Result<usize, OtgError> {
        if self.has_pending_stop() { return Err(OtgError::TrafficPending); }
        if !config.is_object() { return Err(OtgError::InvalidConfig); }
        self.action("/config", config).await
    }

    fn control(names: &[String], state: &str) -> Value {
        json!({"choice":"traffic","traffic":{"choice":"flow_transmit",
            "flow_transmit":{"flow_names":names,"state":state}}})
    }

    pub async fn start(&mut self, names: &[String]) -> Result<usize, OtgError> {
        if self.has_pending_stop() { return Err(OtgError::TrafficPending); }
        if !names_valid(names) { return Err(OtgError::InvalidNames); }
        self.pending_stop = names.to_vec();
        self.action("/control/state", &Self::control(names, "start")).await
    }

    /// Idempotent locally, never emits a broad stop request. A failed stop
    /// leaves the names tracked so the scenario after-hook can retry.
    pub async fn stop(&mut self) -> Result<usize, OtgError> {
        if !self.has_pending_stop() { return Ok(0); }
        let warnings = self.action("/control/state", &Self::control(&self.pending_stop, "stop")).await?;
        self.pending_stop.clear();
        Ok(warnings)
    }

    pub async fn flow_metrics(&self, names: &[String]) -> Result<Vec<FlowMetric>, OtgError> {
        if !names_valid(names) { return Err(OtgError::InvalidNames); }
        let request = json!({"choice":"flow","flow":{"flow_names":names,
            "metric_names":["transmit","frames_tx","frames_rx"]}});
        let response = self.request("POST", "/monitor/metrics", Some(&request)).await?;
        let parsed: FlowResponse = serde_json::from_value(response).map_err(|_| OtgError::InvalidResponse)?;
        if parsed.choice.as_deref().is_some_and(|c| c != "flow_metrics")
            || parsed.flow_metrics.iter().any(|m| !names.contains(&m.name)) {
            return Err(OtgError::InvalidResponse);
        }
        Ok(parsed.flow_metrics)
    }

    /// Requests the rate and byte columns defined by OTG v1.73.0.
    /// This does not change the minimal polling contract used by v0.8.0.
    pub async fn flow_sample(&self, name: &str) -> Result<Option<FlowSample>, OtgError> {
        let names = [name.to_owned()];
        if !names_valid(&names) { return Err(OtgError::InvalidNames); }
        let request = json!({"choice":"flow","flow":{"flow_names":names,
            "metric_names":["transmit","frames_tx","frames_rx","bytes_tx","bytes_rx",
                "frames_tx_rate","frames_rx_rate","tx_rate_bps","rx_rate_bps"]}});
        let response = self.request("POST", "/monitor/metrics", Some(&request)).await?;
        let parsed: SampleResponse = serde_json::from_value(response).map_err(|_| OtgError::InvalidResponse)?;
        if parsed.choice.as_deref().is_some_and(|c| c != "flow_metrics")
            || parsed.flow_metrics.iter().any(|m| m.flow.name != name || !m.valid_rates()) {
            return Err(OtgError::InvalidResponse);
        }
        if parsed.flow_metrics.len() > 1 { return Err(OtgError::NoMatchingMetric); }
        Ok(parsed.flow_metrics.into_iter().next())
    }

    /// Wait for a started flow and a positive TX rate. RX may be zero (loss),
    /// but missing RX rate is a qualification failure, not an implicit zero.
    /// This returns a single active sample, not a sustained throughput benchmark.
    pub async fn wait_for_active_sample(&self, name: &str, deadline: Duration) -> Result<FlowSample, OtgError> {
        if deadline.is_zero() || deadline > Duration::from_secs(300)
            || !self.pending_stop.iter().any(|n| n == name) {
            return Err(OtgError::InvalidConfig);
        }
        tokio::time::timeout(deadline, async {
            loop {
                if let Some(sample) = self.flow_sample(name).await? {
                    if sample.flow.transmit == TransmitState::Started
                        && sample.flow.frames_tx > 0
                        && sample.frames_tx_rate.is_some_and(|v| v > 0.0)
                        && sample.frames_rx_rate.is_some() {
                        return Ok(sample);
                    }
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }).await.map_err(|_| OtgError::Timeout)?
    }

    /// Observe N active samples with at least the requested interval between
    /// observations. Bounded count, interval and total deadline; do not retry
    /// invalid/stale samples or silently skip a bad rate. The first active
    /// sample may require a bounded warm-up via wait_for_active_sample.
    pub async fn rate_window(&self, name: &str, count: u32, interval: Duration,
        deadline: Duration) -> Result<RateWindow, OtgError> {
        if !(2..=60).contains(&count)
            || interval < Duration::from_millis(100) || interval > Duration::from_secs(5)
            || deadline.is_zero() || deadline > Duration::from_secs(300)
            || interval * (count - 1) >= deadline
            || !self.pending_stop.iter().any(|n| n == name) {
            return Err(OtgError::InvalidConfig);
        }
        tokio::time::timeout(deadline, async {
            let first = self.wait_for_active_sample(name, deadline).await?;
            let mut samples = Vec::with_capacity(count as usize);
            samples.push(first);
            for _ in 1..count {
                tokio::time::sleep(interval).await;
                let next = self.flow_sample(name).await?.ok_or(OtgError::NoMatchingMetric)?;
                if !valid_next_sample(samples.last().ok_or(OtgError::InvalidResponse)?, &next) {
                    return Err(OtgError::InvalidResponse);
                }
                samples.push(next);
            }
            Ok(RateWindow {samples})
        }).await.map_err(|_| OtgError::Timeout)?
    }

    /// OTG v1.73.0 does not list latency in the metric_names enum.
    /// An empty metric_names array asks for all standard flow metrics.
    /// Missing, empty or all-zero latency is unavailable, never a successful
    /// zero-latency measurement. Only completed single-RX flows are supported.
    pub async fn completed_latency(&self, name: &str) -> Result<Option<LatencySample>, OtgError> {
        let names = [name.to_owned()];
        if !names_valid(&names) { return Err(OtgError::InvalidNames); }
        let request = json!({"choice":"flow","flow":{"flow_names":names,"metric_names":[]}});
        let response = self.request("POST", "/monitor/metrics", Some(&request)).await?;
        let parsed: LatencyResponse = serde_json::from_value(response).map_err(|_| OtgError::InvalidResponse)?;
        if parsed.choice.as_deref().is_some_and(|c| c != "flow_metrics")
            || parsed.flow_metrics.iter().any(|m| m.flow.name != name) {
            return Err(OtgError::InvalidResponse);
        }
        if parsed.flow_metrics.len() != 1 { return Err(OtgError::NoMatchingMetric); }
        let row = parsed.flow_metrics.into_iter().next().ok_or(OtgError::NoMatchingMetric)?;
        row.flow.lost_frames()?;
        if row.flow.frames_rx == 0 { return Err(OtgError::InvalidResponse); }
        let Some(wire) = row.latency else { return Ok(None); };
        Ok(wire.validated()?.map(|latency| LatencySample {flow:row.flow,latency}))
    }

    pub async fn port_metrics(&self, names: &[String]) -> Result<Vec<PortMetric>, OtgError> {
        if !names_valid(names) { return Err(OtgError::InvalidNames); }
        let request = json!({"choice":"port","port":{"port_names":names,
            "column_names":["frames_tx","frames_rx"]}});
        let response = self.request("POST", "/monitor/metrics", Some(&request)).await?;
        let parsed: PortResponse = serde_json::from_value(response).map_err(|_| OtgError::InvalidResponse)?;
        if parsed.choice.as_deref().is_some_and(|c| c != "port_metrics")
            || parsed.port_metrics.iter().any(|m| !names.contains(&m.name)) {
            return Err(OtgError::InvalidResponse);
        }
        Ok(parsed.port_metrics)
    }

    /// Bounded polling. Never treats initial stopped/zero counters as success.
    /// Require two consecutive stable stopped samples to allow RX counters to settle.
    pub async fn wait_for_flow(&self, name: &str, expected_tx: u64, deadline: Duration) -> Result<FlowMetric, OtgError> {
        if expected_tx == 0 || deadline.is_zero() || deadline > Duration::from_secs(300)
            || !self.pending_stop.iter().any(|n| n == name) {
            return Err(OtgError::InvalidConfig);
        }
        let names = [name.to_owned()];
        tokio::time::timeout(deadline, async {
            let mut last = None;
            loop {
                let metrics = self.flow_metrics(&names).await?;
                match metrics.as_slice() {
                    [] => { last = None; }
                    [row] if row.transmit == TransmitState::Stopped && row.frames_tx >= expected_tx => {
                        if last.as_ref() == Some(row) { return Ok(row.clone()); }
                        last = Some(row.clone());
                    }
                    [_] => { last = None; }
                    _ => return Err(OtgError::NoMatchingMetric),
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }).await.map_err(|_| OtgError::Timeout)?
    }
}

#[cfg(test)]
#[path = "../../tests/support/otg_mock.rs"]
mod mock;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::{RestEndpoint, RestAuthRef};
    use mock::{MockOtg, Exchange};

    async fn adaptor(server: &MockOtg) -> OtgAdaptor {
        let endpoint = RestEndpoint { base_url: server.origin(), timeout_seconds: 2,
            allow_http: true, auth: RestAuthRef::None, ca_cert: None };
        OtgAdaptor::new(RestAdaptor::from_endpoint(&endpoint, None).await.unwrap())
    }

    #[test]
    fn config_uses_standard_choices() {
        let b2b = BackToBack { tx_location:"localhost:5555".into(), rx_location:"localhost:5556".into(),
            packets:1000, pps:1000, frame_size:128 };
        let config = b2b.config().unwrap();
        assert_eq!(config["ports"][0]["location"], "localhost:5555");
        assert_eq!(config["flows"][0]["tx_rx"]["port"]["rx_names"], json!(["rx"]));
        assert_eq!(config["flows"][0]["duration"]["fixed_packets"]["packets"], 1000);
        assert_eq!(config["flows"][0]["rate"]["pps"], 1000);
        assert_eq!(config["flows"][0]["packet"][2]["choice"], "udp");
        assert!(BackToBack { packets: 0, ..b2b.clone() }.config().is_err());
        assert!(BackToBack { rx_location:b2b.tx_location.clone(), ..b2b }.config().is_err());
    }

    #[test]
    fn counters_preserve_precision_and_reject_invalid_values() {
        let row: FlowMetric = serde_json::from_value(json!({"name":"b2b","transmit":"stopped",
            "frames_tx":"18446744073709551615","frames_rx":10})).unwrap();
        assert_eq!(row.frames_tx, u64::MAX);
        for bad in [json!(-1), json!(1.25), json!("x"), json!("18446744073709551616")] {
            assert!(serde_json::from_value::<FlowMetric>(json!({"name":"b2b","transmit":"stopped",
                "frames_tx":bad,"frames_rx":0})).is_err());
        }
    }

    #[test]
    fn exact_loss_thresholds_and_invalid_counters() {
        let row = |tx, rx| FlowMetric { name:"b2b".into(), transmit:TransmitState::Stopped,
            frames_tx:tx, frames_rx:rx };
        assert_eq!(row(2000,1995).lost_frames(), Ok(5));
        assert_eq!(row(2000,1995).loss_within_basis_points(25), Ok(true));
        assert_eq!(row(2000,1995).loss_within_basis_points(24), Ok(false));
        assert_eq!(row(10001,10000).loss_within_basis_points(0), Ok(false));
        assert_eq!(row(u64::MAX,u64::MAX-1).loss_within_basis_points(1), Ok(true));
        assert_eq!(row(u64::MAX,0).loss_within_basis_points(10000), Ok(true));
        assert_eq!(row(0,0).lost_frames(), Err(OtgError::InvalidResponse));
        assert_eq!(row(100,101).lost_frames(), Err(OtgError::InvalidResponse));
        assert_eq!(row(100,100).loss_within_basis_points(10001), Err(OtgError::InvalidConfig));
        assert_eq!(FlowMetric { transmit:TransmitState::Started, ..row(100,100) }.lost_frames(),
            Err(OtgError::InvalidResponse));
    }

    #[tokio::test]
    async fn samples_validate_optional_fields_and_ambiguous_rows() {
        let query = json!({"choice":"flow","flow":{"flow_names":["b2b"],
            "metric_names":["transmit","frames_tx","frames_rx","bytes_tx","bytes_rx",
                "frames_tx_rate","frames_rx_rate","tx_rate_bps","rx_rate_bps"]}});
        let row = json!({"name":"b2b","transmit":"started","frames_tx":"10","frames_rx":9,
            "bytes_tx":"18446744073709551615","frames_tx_rate":100.5,"frames_rx_rate":99.0});
        let mut bad = row.clone();
        bad["frames_rx_rate"] = json!(-1);
        let wrap = |rows: Vec<Value>| json!({"choice":"flow_metrics","flow_metrics":rows});
        let server = MockOtg::start(vec![
            Exchange::post("/monitor/metrics",query.clone(),200,wrap(vec![row.clone()])),
            Exchange::post("/monitor/metrics",query.clone(),200,wrap(vec![bad])),
            Exchange::post("/monitor/metrics",query,200,wrap(vec![row.clone(),row])),
        ]).await;
        let otg = adaptor(&server).await;
        let sample = otg.flow_sample("b2b").await.unwrap().unwrap();
        assert_eq!(sample.bytes_tx, Some(u64::MAX));
        assert_eq!(sample.bytes_rx, None);
        assert_eq!(sample.rx_rate_bps, None);
        assert_eq!(sample.frames_tx_rate, Some(100.5));
        assert_eq!(otg.flow_sample("b2b").await, Err(OtgError::InvalidResponse));
        assert_eq!(otg.flow_sample("b2b").await, Err(OtgError::NoMatchingMetric));
        server.finish().await;
    }

    #[test]
    fn latency_config_is_explicit_and_opt_in() {
        let b2b = BackToBack { tx_location:"localhost:5555".into(),rx_location:"localhost:5556".into(),
            packets:2000,pps:1000,frame_size:256 };
        assert!(b2b.config().unwrap()["flows"][0]["metrics"].get("latency").is_none());
        assert_eq!(b2b.config_with_latency().unwrap()["flows"][0]["metrics"]["latency"],
            json!({"enable":true,"mode":"cut_through"}));
    }

    #[tokio::test]
    async fn completed_latency_validates_presence_order_and_identity() {
        let query = json!({"choice":"flow","flow":{"flow_names":["b2b"],"metric_names":[]}});
        let row = |latency: Value| json!({"name":"b2b","transmit":"stopped","frames_tx":"2000",
            "frames_rx":2000,"latency":latency});
        let wrap = |rows: Vec<Value>| json!({"choice":"flow_metrics","flow_metrics":rows});
        let good = row(json!({"minimum_ns":1234.5,"average_ns":2000.0,"maximum_ns":5000.0}));
        let empty = row(json!({}));
        let zero = row(json!({"minimum_ns":0,"average_ns":0,"maximum_ns":0}));
        let partial = row(json!({"average_ns":1}));
        let inverted = row(json!({"minimum_ns":4,"average_ns":3,"maximum_ns":5}));
        let negative = row(json!({"minimum_ns":-1,"average_ns":1,"maximum_ns":2}));
        let mut active = good.clone();
        active["transmit"] = json!("started");
        let mut wrong = good.clone();
        wrong["name"] = json!("other");
        let mut absent = good.clone();
        absent.as_object_mut().unwrap().remove("latency");
        let server = MockOtg::start(vec![
            Exchange::post("/monitor/metrics",query.clone(),200,wrap(vec![good.clone()])),
            Exchange::post("/monitor/metrics",query.clone(),200,wrap(vec![empty])),
            Exchange::post("/monitor/metrics",query.clone(),200,wrap(vec![zero])),
            Exchange::post("/monitor/metrics",query.clone(),200,wrap(vec![absent])),
            Exchange::post("/monitor/metrics",query.clone(),200,wrap(vec![partial])),
            Exchange::post("/monitor/metrics",query.clone(),200,wrap(vec![inverted])),
            Exchange::post("/monitor/metrics",query.clone(),200,wrap(vec![negative])),
            Exchange::post("/monitor/metrics",query.clone(),200,wrap(vec![active])),
            Exchange::post("/monitor/metrics",query.clone(),200,wrap(vec![wrong])),
            Exchange::post("/monitor/metrics",query,200,wrap(vec![good.clone(),good])),
        ]).await;
        let otg = adaptor(&server).await;
        let sample = otg.completed_latency("b2b").await.unwrap().unwrap();
        assert_eq!(sample.latency, LatencyMetrics {minimum_ns:1234.5,average_ns:2000.0,maximum_ns:5000.0});
        for _ in 0..3 { assert_eq!(otg.completed_latency("b2b").await, Ok(None)); }
        for _ in 0..5 { assert_eq!(otg.completed_latency("b2b").await, Err(OtgError::InvalidResponse)); }
        assert_eq!(otg.completed_latency("b2b").await, Err(OtgError::NoMatchingMetric));
        server.finish().await;
    }

    #[test]
    fn rate_window_stats_and_stale_or_reset_samples() {
        let row = |tx,rx,pps,bps| FlowSample {flow:FlowMetric {name:"b2b".into(),transmit:TransmitState::Started,
            frames_tx:tx,frames_rx:rx},bytes_tx:None,bytes_rx:None,
            frames_tx_rate:Some(1000.0),frames_rx_rate:Some(pps),tx_rate_bps:Some(2000000.0),rx_rate_bps:bps};
        let first = row(100,100,900.0,Some(1800000.0));
        let next = row(200,199,1000.0,Some(2000000.0));
        assert!(valid_next_sample(&first,&next));
        assert!(!valid_next_sample(&first,&first));
        assert!(!valid_next_sample(&first,&row(200,99,1000.0,None)));
        assert!(!valid_next_sample(&first,&FlowSample {flow:FlowMetric {transmit:TransmitState::Stopped,
            ..next.flow.clone()},..next.clone()}));
        let window = RateWindow {samples:vec![first.clone(),next.clone(),row(300,299,950.0,None)]};
        assert_eq!(window.rx_pps(),Some(RateStats {minimum:900.0,average:950.0,maximum:1000.0}));
        assert_eq!(window.rx_bps(),None);
        assert_eq!(window.samples().len(),3);
    }

    #[tokio::test]
    async fn rate_window_rejects_stale_sample_and_bad_parameters() {
        let start = |state: &str| json!({"choice":"traffic","traffic":{"choice":"flow_transmit",
            "flow_transmit":{"flow_names":["b2b"],"state":state}}});
        let query = json!({"choice":"flow","flow":{"flow_names":["b2b"],"metric_names":
            ["transmit","frames_tx","frames_rx","bytes_tx","bytes_rx","frames_tx_rate","frames_rx_rate","tx_rate_bps","rx_rate_bps"]}});
        let row = json!({"choice":"flow_metrics","flow_metrics":[{"name":"b2b","transmit":"started",
            "frames_tx":100,"frames_rx":100,"frames_tx_rate":1000.0,"frames_rx_rate":1000.0}]});
        let server = MockOtg::start(vec![
            Exchange::post("/control/state",start("start"),200,json!({})),
            Exchange::post("/monitor/metrics",query.clone(),200,row.clone()),
            Exchange::post("/monitor/metrics",query,200,row),
            Exchange::post("/control/state",start("stop"),200,json!({})),
        ]).await;
        let mut otg = adaptor(&server).await;
        otg.start(&["b2b".into()]).await.unwrap();
        assert_eq!(otg.rate_window("b2b",1,Duration::from_millis(100),Duration::from_secs(1)).await,
            Err(OtgError::InvalidConfig));
        assert_eq!(otg.rate_window("b2b",3,Duration::from_secs(1),Duration::from_secs(2)).await,
            Err(OtgError::InvalidConfig));
        assert_eq!(otg.rate_window("b2b",2,Duration::from_millis(100),Duration::from_secs(2)).await,
            Err(OtgError::InvalidResponse));
        otg.stop().await.unwrap();
        server.finish().await;
    }

    #[tokio::test]
    async fn failed_start_cleans_up_exact_names() {
        let names = ["b2b".to_owned()];
        let server = MockOtg::start(vec![
            Exchange::post("/control/state", json!({"choice":"traffic","traffic":{"choice":"flow_transmit",
                "flow_transmit":{"flow_names":["b2b"],"state":"start"}}}), 500, json!({"errors":["mock"]})),
            Exchange::post("/control/state", json!({"choice":"traffic","traffic":{"choice":"flow_transmit",
                "flow_transmit":{"flow_names":["b2b"],"state":"stop"}}}), 200, json!({})),
        ]).await;
        let mut otg = adaptor(&server).await;
        assert_eq!(otg.start(&[]).await, Err(OtgError::InvalidNames));
        assert_eq!(otg.start(&names).await, Err(OtgError::HttpStatus(500)));
        assert!(otg.has_pending_stop());
        assert_eq!(otg.start(&names).await, Err(OtgError::TrafficPending));
        otg.stop().await.unwrap();
        assert!(!otg.has_pending_stop());
        otg.stop().await.unwrap();
        server.finish().await;
    }

    #[tokio::test]
    async fn rejects_invalid_metrics_and_http_errors() {
        let query = json!({"choice":"flow","flow":{"flow_names":["b2b"],"metric_names":["transmit","frames_tx","frames_rx"]}});
        let server = MockOtg::start(vec![
            Exchange::post("/monitor/metrics", query.clone(), 200, json!({"port_metrics":[]})),
            Exchange::post("/monitor/metrics", query, 403, json!({"errors":["mock"]})),
        ]).await;
        let otg = adaptor(&server).await;
        assert_eq!(otg.flow_metrics(&["b2b".into()]).await, Err(OtgError::InvalidResponse));
        assert_eq!(otg.flow_metrics(&["b2b".into()]).await, Err(OtgError::HttpStatus(403)));
        server.finish().await;
    }
}
