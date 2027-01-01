use crate::TestWorld;
use bdd_hello_world::{
    adaptors::rest::{RestAdaptor, RestRequest},
    analyzers::jsonpath::JsonPathAnalyzer,
    credentials::{CredentialProvider, VaultrsBackend, VaultCredentialProvider},
    inventory::{RestAuthRef, RestEndpoint, RestInventory},
};
use cucumber::{given, when, then};

pub(super) fn clear_rest(world: &mut TestWorld) {
    world.rest = None;
    world.rest_request = None;
    world.rest_response = None;
}

async fn select_endpoint(world: &mut TestWorld, endpoint: &RestEndpoint) {
    super::ssh::ensure_no_open_session(world);
    let vault = if matches!(&endpoint.auth, RestAuthRef::BasicVault { .. }) {
        Some(VaultCredentialProvider::new(VaultrsBackend::from_env().expect("Invalid Vault configuration")))
    } else { None };
    let adaptor = RestAdaptor::from_endpoint(endpoint, vault.as_ref().map(|p| p as &dyn CredentialProvider))
        .await.expect("Cannot initialize REST adaptor");
    world.local_shell = None;
    world.ssh = None;
    world.persistent_ssh = None;
    world.shell_output = None;
    world.textfsm_records = None;
    world.json_document = None;
    clear_rest(world);
    world.rest = Some(adaptor);
}

#[given(expr = "a REST inventory file {string}")]
async fn load_rest_inventory(world: &mut TestWorld, path: String) {
    world.rest_inventory = Some(RestInventory::from_file(path).expect("Invalid REST inventory"));
}

#[given(expr = "a REST adaptor for {string}")]
async fn create_adaptor(world: &mut TestWorld, name: String) {
    assert_eq!(std::env::var("BDD_REST_LIVE").as_deref(), Ok("1"), "REST live opt-in required");
    let selected = if world.rest_inventory.is_none() {
        Some(RestInventory::from_file(std::env::var_os("BDD_REST_INVENTORY")
            .expect("Select a REST inventory file or BDD_REST_INVENTORY")).expect("Invalid REST inventory"))
    } else { None };
    let endpoint = world.rest_inventory.as_ref().or(selected.as_ref()).unwrap()
        .resolve(&name).expect("Unknown REST endpoint").clone();
    select_endpoint(world, &endpoint).await;
}

// One disposable, loopback-only server per scenario; no remote network access.
#[given(expr = "a mock REST adaptor returning {int}")]
async fn mock_adaptor(world: &mut TestWorld, status: u16) {
    use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener, time::{timeout, Duration}};
    assert!((200..=599).contains(&status));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = timeout(Duration::from_secs(10), async move {
            let (mut socket, _) = listener.accept().await?;
            let mut request = Vec::new();
            let header_end = loop {
                let mut buf = [0; 1024];
                let n = socket.read(&mut buf).await?;
                if n == 0 { return Ok::<(), std::io::Error>(()); }
                request.extend_from_slice(&buf[..n]);
                if let Some(i) = request.windows(4).position(|w| w == b"\r\n\r\n") { break i + 4; }
                if request.len() > 16384 { return Ok(()); }
            };
            let header = String::from_utf8_lossy(&request[..header_end]);
            let length = header.lines().filter_map(|line| line.split_once(':'))
                .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                .and_then(|(_, v)| v.trim().parse::<usize>().ok()).unwrap_or(0);
            let path = header.lines().next().and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("").to_owned();
            if length > 1024 * 1024 { return Ok(()); }
            while request.len() < header_end + length {
                let mut buf = [0; 1024];
                let n = socket.read(&mut buf).await?;
                if n == 0 { return Ok(()); }
                request.extend_from_slice(&buf[..n]);
            }
            let body = if length == 0 { serde_json::json!({"status":"running", "path":path}).to_string() }
                else { String::from_utf8_lossy(&request[header_end..header_end + length]).into_owned() };
            let response = format!("HTTP/1.1 {status} Mock\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            socket.write_all(response.as_bytes()).await?;
            Ok(())
        }).await;
    });
    let config = RestEndpoint {
        base_url: format!("http://{address}"), timeout_seconds: 5, allow_http: true,
        auth: RestAuthRef::None, ca_cert: None,
    };
    select_endpoint(world, &config).await;
}

#[given(expr = "REST request header {string} is {string}")]
async fn request_header(world: &mut TestWorld, name: String, value: String) {
    assert!(world.rest.is_some(), "Select a REST adaptor first");
    world.rest_request.get_or_insert_with(|| RestRequest::new("", ""))
        .header(&name, &value).expect("Invalid REST header");
}
#[given(expr = "the REST JSON body is {string}")]
async fn json_body(world: &mut TestWorld, body: String) {
    assert!(world.rest.is_some(), "Select a REST adaptor first");
    let value = serde_json::from_str(&body).expect("Invalid request JSON");
    world.rest_request.get_or_insert_with(|| RestRequest::new("", "")).json_body(&value);
}
#[given(expr = "the REST text body is {string}")]
async fn text_body(world: &mut TestWorld, body: String) {
    assert!(world.rest.is_some(), "Select a REST adaptor first");
    let request = world.rest_request.get_or_insert_with(|| RestRequest::new("", ""));
    request.body = Some(body);
    request.header("content-type", "text/plain").expect("Invalid content type");
}

#[when(expr = "I send a {word} request to {string}")]
async fn send_request(world: &mut TestWorld, method: String, path: String) {
    let path = world.resolve_runtime(&path).expect("REST path variable resolution failed");
    world.rest_response = None;
    world.json_document = None;
    let mut request = world.rest_request.take().unwrap_or_else(|| RestRequest::new("", ""));
    request.method = method.clone();
    request.path = path;
    let request_bytes = request.body.as_ref().map_or(0, String::len);
    let response = world.rest.as_ref().expect("Select a REST adaptor first")
        .execute(request).await.expect("REST request failed");
    // Attachment intentionally excludes URL/query, credentials, headers and bodies.
    tracing::info!("HTTP REQUEST: {} ({} body bytes)\nHTTP RESPONSE: status {} ({} body bytes)",
        method, request_bytes, response.status, response.body.len());
    world.rest_response = Some(response);
}

#[then(expr = "the HTTP status code should be {int}")]
async fn check_status(world: &mut TestWorld, expected: u16) {
    assert_eq!(world.rest_response.as_ref().expect("No REST response").status, expected);
}
#[then(expr = "the HTTP response header {string} should be {string}")]
async fn check_header(world: &mut TestWorld, name: String, expected: String) {
    let headers = &world.rest_response.as_ref().expect("No REST response").headers;
    assert!(headers.get(name.as_str()).and_then(|value| value.to_str().ok()) == Some(expected.as_str()),
        "HTTP response header mismatch");
}
#[then(expr = "the HTTP response body should match {string}")]
async fn check_body(world: &mut TestWorld, expression: String) {
    let pattern = regex::Regex::new(&expression).expect("Invalid regular expression");
    assert!(pattern.is_match(&world.rest_response.as_ref().expect("No REST response").body),
        "HTTP response body did not match");
}
#[when("I parse the HTTP response as JSON")]
async fn parse_json(world: &mut TestWorld) {
    let body = &world.rest_response.as_ref().expect("No REST response").body;
    world.json_document = Some(JsonPathAnalyzer::parse(body).expect("REST response is not valid JSON"));
}
#[then(expr = "JSONPath {string} should be {string}")]
async fn check_value(world: &mut TestWorld, path: String, expected: String) {
    let response = world.rest_response.as_ref().expect("No REST response");
    let document = JsonPathAnalyzer::parse(&response.body).expect("REST response is not valid JSON");
    let actual = JsonPathAnalyzer::query_one(&document, &path).expect("JSONPath did not return one value");
    let actual = match actual { serde_json::Value::String(value) => value, other => other.to_string() };
    let expected = world.resolve_runtime(&expected).expect("Expected value resolution failed");
    assert!(actual == expected, "REST JSONPath value mismatch");
}
