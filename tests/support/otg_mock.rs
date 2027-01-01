//! Scripted loopback HTTP server. Every request is checked against an independently
//! specified method, path and JSON body; no real traffic generator is contacted.
use serde_json::Value;
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener, task::JoinHandle, time::{timeout, Duration}};

pub struct Exchange {
    method: &'static str,
    path: &'static str,
    request: Option<Value>,
    status: u16,
    response: Value,
}
impl Exchange {
    // Used by Cucumber tests; this shared helper is also compiled in library tests.
    #[allow(dead_code)]
    pub fn get(path: &'static str, response: Value) -> Self {
        Self { method:"GET", path, request:None, status:200, response }
    }
    pub fn post(path: &'static str, request: Value, status: u16, response: Value) -> Self {
        Self { method:"POST", path, request:Some(request), status, response }
    }
}
pub struct MockOtg {
    origin: String,
    task: Option<JoinHandle<()>>,
}
impl std::fmt::Debug for MockOtg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MockOtg").finish_non_exhaustive()
    }
}
impl MockOtg {
    pub async fn start(exchanges: Vec<Exchange>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            for exchange in exchanges {
                timeout(Duration::from_secs(8), async {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    let mut request = Vec::new();
                    let head_end = loop {
                        let mut buf = [0; 1024];
                        let count = socket.read(&mut buf).await.unwrap();
                        assert!(count > 0, "HTTP request ended before headers");
                        request.extend_from_slice(&buf[..count]);
                        if let Some(i) = request.windows(4).position(|w| w == b"\r\n\r\n") { break i + 4; }
                        assert!(request.len() < 16384);
                    };
                    let head = std::str::from_utf8(&request[..head_end]).unwrap();
                    assert_eq!(head.lines().next(), Some(format!("{} {} HTTP/1.1", exchange.method, exchange.path).as_str()));
                    let length = head.lines().filter_map(|line| line.split_once(':'))
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                        .and_then(|(_, v)| v.trim().parse::<usize>().ok()).unwrap_or(0);
                    assert!(length <= 1024 * 1024);
                    if exchange.request.is_some() {
                        assert!(head.to_ascii_lowercase().contains("content-type: application/json"));
                    }
                    while request.len() < head_end + length {
                        let mut buf = [0; 1024];
                        let count = socket.read(&mut buf).await.unwrap();
                        assert!(count > 0);
                        request.extend_from_slice(&buf[..count]);
                    }
                    if let Some(expected) = exchange.request {
                        let actual: Value = serde_json::from_slice(&request[head_end..head_end+length]).unwrap();
                        assert_eq!(actual, expected);
                    } else { assert_eq!(length, 0); }
                    let body = exchange.response.to_string();
                    let reply = format!("HTTP/1.1 {} Mock\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", exchange.status, body.len(), body);
                    socket.write_all(reply.as_bytes()).await.unwrap();
                }).await.expect("mock OTG request not received in time");
            }
        });
        Self { origin, task: Some(task) }
    }
    pub fn origin(&self) -> String { self.origin.clone() }
    pub async fn finish(mut self) {
        self.task.take().unwrap().await.expect("mock OTG request validation failed");
    }
}
impl Drop for MockOtg {
    fn drop(&mut self) {
        if let Some(task) = &self.task { task.abort(); }
    }
}
