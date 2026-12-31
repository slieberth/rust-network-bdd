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
