//! `aimlink --ui`: a local web page for editing bindings and tuning values.
//!
//! The server only listens on loopback, and every API call must carry a
//! random token plus the exact `Host` the server was started with, so other
//! local processes and web pages (DNS rebinding included) cannot edit the
//! config. Routing lives in the pure [`handle`] so it is tested without
//! sockets.

use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::config;
use super::tune::{self, BASE_LAYER, FIELDS, Field, FieldValue, Kind, Tuner};

/// Largest request body accepted; the API only ever receives tiny JSON.
const MAX_BODY_BYTES: usize = 64 * 1024;

/// Set to any value to print the URL without launching a browser.
const NO_OPEN_ENV: &str = "AIMLINK_NO_OPEN";

const HTML: &str = "text/html; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const JSON_TYPE: &str = "application/json; charset=utf-8";

/// The fixed set of embedded files; nothing is ever read from disk by URL.
const ASSETS: &[(&str, &str, &[u8])] = &[
    ("/", HTML, include_bytes!("../../ui/index.html")),
    ("/index.html", HTML, include_bytes!("../../ui/index.html")),
    ("/app.js", JS, include_bytes!("../../ui/app.js")),
    ("/style.css", CSS, include_bytes!("../../ui/style.css")),
    ("/gamepad.js", JS, include_bytes!("../../ui/gamepad.js")),
    (
        "/vendor/three.module.min.js",
        JS,
        include_bytes!("../../ui/vendor/three.module.min.js"),
    ),
];

/// What a request produced.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl Response {
    fn json(status: u16, value: &Value) -> Self {
        Self {
            status,
            content_type: JSON_TYPE,
            body: value.to_string().into_bytes(),
        }
    }

    fn error(status: u16, message: &str) -> Self {
        Self::json(status, &json!({ "error": message }))
    }
}

/// The request headers the server looks at.
#[derive(Debug, Default)]
pub struct Headers {
    host: Option<String>,
    token: Option<String>,
}

impl Headers {
    pub fn new(host: Option<&str>, token: Option<&str>) -> Self {
        Self {
            host: host.map(str::to_owned),
            token: token.map(str::to_owned),
        }
    }
}

/// Everything a request can read or change.
pub struct UiState {
    path: PathBuf,
    tuner: Tuner,
    token: String,
    host: String,
    inputs: Vec<String>,
}

impl UiState {
    pub fn new(path: PathBuf, tuner: Tuner, token: String, port: u16) -> Self {
        Self {
            path,
            tuner,
            token,
            host: format!("127.0.0.1:{port}"),
            inputs: config::input_names(),
        }
    }
}

/// Answers one request. `url` is the request target, query string included.
pub fn handle(
    state: &mut UiState,
    method: &str,
    url: &str,
    headers: &Headers,
    body: &[u8],
) -> Response {
    if headers.host.as_deref() != Some(state.host.as_str()) {
        return Response::error(403, "bad host");
    }
    let path = url.split('?').next().unwrap_or(url);
    if path.starts_with("/api/") {
        let authorised = headers
            .token
            .as_deref()
            .is_some_and(|given| tokens_match(given, &state.token));
        if !authorised {
            return Response::error(401, "invalid token");
        }
        if body.len() > MAX_BODY_BYTES {
            return Response::error(413, "request body too large");
        }
        return route_api(state, method, path, body);
    }
    serve_asset(method, path)
}

fn serve_asset(method: &str, path: &str) -> Response {
    let Some((_, content_type, bytes)) = ASSETS.iter().find(|(known, ..)| *known == path) else {
        return Response::error(404, "not found");
    };
    if method != "GET" {
        return Response::error(405, "method not allowed");
    }
    Response {
        status: 200,
        content_type,
        body: bytes.to_vec(),
    }
}

#[derive(Deserialize)]
struct TuningBody {
    id: String,
    value: Value,
}

#[derive(Deserialize)]
struct ResetBody {
    id: String,
}

#[derive(Deserialize)]
struct BindingBody {
    layer: String,
    input: String,
    actions: Vec<String>,
}

fn route_api(state: &mut UiState, method: &str, path: &str, body: &[u8]) -> Response {
    match (method, path) {
        ("GET", "/api/state") => Response::json(200, &state_json(state)),
        ("PUT", "/api/tuning") => with_body(state, body, set_tuning),
        ("POST", "/api/tuning/reset") => with_body(state, body, reset_tuning),
        ("PUT", "/api/binding") => with_body(state, body, set_binding),
        (_, "/api/state" | "/api/tuning" | "/api/tuning/reset" | "/api/binding") => {
            Response::error(405, "method not allowed")
        }
        _ => Response::error(404, "not found"),
    }
}

/// Parses the JSON body, applies the edit, then saves; a failure at any step
/// leaves both the file and the in-memory config as they were.
fn with_body<T: for<'de> Deserialize<'de>>(
    state: &mut UiState,
    body: &[u8],
    edit: impl FnOnce(&mut Tuner, T) -> Result<(), String>,
) -> Response {
    let request = match serde_json::from_slice::<T>(body) {
        Ok(request) => request,
        Err(error) => return Response::error(400, &format!("invalid request: {error}")),
    };
    let previous = state.tuner.clone();
    if let Err(error) = edit(&mut state.tuner, request) {
        return Response::error(400, &error);
    }
    if let Err(error) = tune::save(&state.path, &state.tuner.text()) {
        state.tuner = previous;
        return Response::error(500, &error);
    }
    Response::json(200, &state_json(state))
}

fn set_tuning(tuner: &mut Tuner, body: TuningBody) -> Result<(), String> {
    let field = find_field(&body.id)?;
    let value = field_value(field, &body.value)?;
    tuner.set_value(field, value)
}

fn reset_tuning(tuner: &mut Tuner, body: ResetBody) -> Result<(), String> {
    tuner.reset(find_field(&body.id)?)
}

fn set_binding(tuner: &mut Tuner, body: BindingBody) -> Result<(), String> {
    tuner.set_binding(&body.layer, &body.input, &body.actions)
}

fn field_id(field: &Field) -> String {
    field.path.join(".")
}

fn find_field(id: &str) -> Result<&'static Field, String> {
    FIELDS
        .iter()
        .find(|field| field_id(field) == id)
        .ok_or_else(|| format!("unknown setting `{id}`"))
}

/// Reads a JSON value as the type `field` expects.
fn field_value(field: &Field, value: &Value) -> Result<FieldValue, String> {
    let wrong = || format!("{} needs a {}", field.label, kind_name(field.kind));
    match field.kind {
        Kind::Float { .. } => value.as_f64().map(FieldValue::Float).ok_or_else(wrong),
        Kind::Int { .. } => value
            .as_f64()
            .map(|number| FieldValue::Int(number.round() as i64))
            .ok_or_else(wrong),
        Kind::Bool => value.as_bool().map(FieldValue::Bool).ok_or_else(wrong),
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Float { .. } => "float",
        Kind::Int { .. } => "int",
        Kind::Bool => "bool",
    }
}

fn state_json(state: &UiState) -> Value {
    let bindings = state.tuner.bindings();
    let layers: Vec<&str> = bindings.iter().map(|layer| layer.layer.as_str()).collect();
    let bindings_json: Map<String, Value> = bindings
        .iter()
        .map(|layer| {
            let inputs: Map<String, Value> = layer
                .inputs
                .iter()
                .map(|(input, actions)| (input.clone(), json!(actions)))
                .collect();
            (layer.layer.clone(), Value::Object(inputs))
        })
        .collect();
    debug_assert_eq!(layers.first(), Some(&BASE_LAYER));
    json!({
        "path": state.path.display().to_string(),
        "tuning": FIELDS.iter().map(|field| tuning_json(&state.tuner, field)).collect::<Vec<_>>(),
        "layers": layers,
        "bindings": bindings_json,
        "inputs": state.inputs,
    })
}

fn tuning_json(tuner: &Tuner, field: &Field) -> Value {
    let mut item = json!({
        "id": field_id(field),
        "section": field.section,
        "label": field.label,
        "help": field.help,
        "kind": kind_name(field.kind),
    });
    let object = item.as_object_mut().expect("json! built an object");
    match field.kind {
        Kind::Float {
            step,
            min,
            max,
            decimals,
        } => {
            object.extend([
                ("min".to_owned(), json!(min)),
                ("max".to_owned(), json!(max)),
                ("step".to_owned(), json!(step)),
                ("decimals".to_owned(), json!(decimals)),
            ]);
        }
        Kind::Int { step, min, max } => {
            object.extend([
                ("min".to_owned(), json!(min)),
                ("max".to_owned(), json!(max)),
                ("step".to_owned(), json!(step)),
            ]);
        }
        Kind::Bool => {
            object.extend([
                ("min".to_owned(), json!(0)),
                ("max".to_owned(), json!(1)),
                ("step".to_owned(), json!(1)),
            ]);
        }
    }
    object.insert(
        "value".to_owned(),
        match tuner.value(field) {
            FieldValue::Float(value) => json!(value),
            FieldValue::Int(value) => json!(value),
            FieldValue::Bool(value) => json!(value),
        },
    );
    object.insert("changed".to_owned(), json!(!tuner.is_default(field)));
    item
}

/// Compares without stopping at the first difference, so response time does
/// not reveal how much of a guessed token was right.
fn tokens_match(given: &str, expected: &str) -> bool {
    given.len() == expected.len()
        && given
            .bytes()
            .zip(expected.bytes())
            .fold(0u8, |diff, (a, b)| diff | (a ^ b))
            == 0
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// 128 random bits from the kernel, as hex.
fn new_token() -> anyhow::Result<String> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut bytes))
        .context("cannot read random bytes for the access token")?;
    Ok(hex(&bytes))
}

/// Serves the UI until the process is killed.
pub fn run(path: PathBuf) -> anyhow::Result<()> {
    let tuner = tune::open_tuner(&path)?;
    let server = tiny_http::Server::http("127.0.0.1:0")
        .map_err(|error| anyhow::anyhow!("cannot start the UI server: {error}"))?;
    let port = server
        .server_addr()
        .to_ip()
        .context("the UI server has no IP address")?
        .port();
    let token = new_token()?;
    let url = format!("http://127.0.0.1:{port}/#token={token}");
    println!("aimlink UI: {url}");
    println!("Editing {} (Ctrl+C to stop)", path.display());
    open_browser(&url);

    let state = Arc::new(Mutex::new(UiState::new(path, tuner, token, port)));
    for request in server.incoming_requests() {
        let state = Arc::clone(&state);
        // One thread per request so a client that stalls mid-body cannot
        // block everyone else.
        std::thread::spawn(move || serve(&state, request));
    }
    Ok(())
}

fn open_browser(url: &str) {
    if std::env::var_os(NO_OPEN_ENV).is_some() {
        return;
    }
    let launched = std::process::Command::new("xdg-open")
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    if let Err(error) = launched {
        log::warn!("could not open a browser ({error}); open the URL above yourself");
    }
}

fn serve(state: &Mutex<UiState>, mut request: tiny_http::Request) {
    let method = request.method().as_str().to_owned();
    let url = request.url().to_owned();
    let headers = Headers {
        host: header(&request, "Host"),
        token: header(&request, "X-Aimlink-Token"),
    };
    let response = match read_body(&mut request) {
        Some(body) => {
            // A poisoned lock only means an earlier request panicked; the
            // state itself is still consistent.
            let mut state = state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            handle(&mut state, &method, &url, &headers, &body)
        }
        None => Response::error(413, "request body too large"),
    };
    if let Err(error) = request.respond(into_http(response)) {
        log::debug!("could not answer {url}: {error}");
    }
}

fn header(request: &tiny_http::Request, name: &str) -> Option<String> {
    request
        .headers()
        .iter()
        .find(|header| header.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|header| header.value.as_str().to_owned())
}

/// The body, or `None` when it exceeds [`MAX_BODY_BYTES`].
fn read_body(request: &mut tiny_http::Request) -> Option<Vec<u8>> {
    if request
        .body_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        return None;
    }
    let mut body = Vec::new();
    let limit = u64::try_from(MAX_BODY_BYTES + 1).unwrap_or(u64::MAX);
    let read = request.as_reader().take(limit).read_to_end(&mut body);
    (read.is_ok() && body.len() <= MAX_BODY_BYTES).then_some(body)
}

/// Same-origin scripts, styles and API calls only; `data:`/`blob:` images are
/// for canvas textures.
const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; img-src 'self' data: blob:; \
     object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn into_http(response: Response) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
    let mut http = tiny_http::Response::from_data(response.body).with_status_code(response.status);
    for (name, value) in [
        ("Content-Type", response.content_type),
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
        // The page loads only its own files and must never be framed by another site.
        ("Content-Security-Policy", CONTENT_SECURITY_POLICY),
        ("X-Frame-Options", "DENY"),
    ] {
        if let Ok(header) = tiny_http::Header::from_bytes(name, value) {
            http = http.with_header(header);
        }
    }
    http
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const TOKEN: &str = "00112233445566778899aabbccddeeff";
    const HOST: &str = "127.0.0.1:4242";
    const CONFIG: &str = "\
# my config
[bindings]
# forward
KEY_W = \"left_stick_up\" # walk

[layers.vehicle]
KEY_W = \"r2\"

[aim]
# Stick deflection.
sensitivity = 0.3 # tuned
";

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("aimlink-ui-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct Fixture {
        _dir: TempDir,
        path: std::path::PathBuf,
        state: UiState,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let dir = TempDir::new(name);
            let path = dir.0.join("config.toml");
            std::fs::write(&path, CONFIG).unwrap();
            let tuner = Tuner::new(CONFIG).unwrap();
            let state = UiState::new(path.clone(), tuner, TOKEN.to_owned(), 4242);
            Self {
                _dir: dir,
                path,
                state,
            }
        }

        fn file(&self) -> String {
            std::fs::read_to_string(&self.path).unwrap()
        }

        /// An authorised API call; returns the status and parsed JSON.
        fn api(&mut self, method: &str, url: &str, body: Value) -> (u16, Value) {
            let headers = Headers::new(Some(HOST), Some(TOKEN));
            let response = handle(
                &mut self.state,
                method,
                url,
                &headers,
                body.to_string().as_bytes(),
            );
            let json = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
            (response.status, json)
        }
    }

    fn raw(
        fixture: &mut Fixture,
        method: &str,
        url: &str,
        host: Option<&str>,
        token: Option<&str>,
    ) -> Response {
        handle(
            &mut fixture.state,
            method,
            url,
            &Headers::new(host, token),
            b"",
        )
    }

    #[test]
    fn api_requires_the_token() {
        let mut fixture = Fixture::new("token");

        let missing = raw(&mut fixture, "GET", "/api/state", Some(HOST), None);
        let wrong = raw(&mut fixture, "GET", "/api/state", Some(HOST), Some("nope"));
        let wrong_length = raw(
            &mut fixture,
            "GET",
            "/api/state",
            Some(HOST),
            Some(&TOKEN[1..]),
        );

        for response in [missing, wrong, wrong_length] {
            assert_eq!(response.status, 401);
            assert_eq!(
                serde_json::from_slice::<Value>(&response.body).unwrap(),
                json!({"error": "invalid token"})
            );
        }
    }

    #[test]
    fn a_wrong_host_is_forbidden_everywhere() {
        let mut fixture = Fixture::new("host");

        for host in [
            None,
            Some("evil.example:4242"),
            Some("127.0.0.1:1"),
            Some("localhost:4242"),
        ] {
            for url in ["/api/state", "/", "/app.js"] {
                let response = raw(&mut fixture, "GET", url, host, Some(TOKEN));
                assert_eq!(response.status, 403, "{host:?} {url}");
            }
        }
        let response = raw(&mut fixture, "GET", "/api/state", Some("x"), Some(TOKEN));
        assert_eq!(
            serde_json::from_slice::<Value>(&response.body).unwrap(),
            json!({"error": "bad host"})
        );
    }

    #[test]
    fn static_assets_are_served_without_a_token() {
        let mut fixture = Fixture::new("static");
        let expected = [
            ("/", "text/html; charset=utf-8"),
            ("/index.html", "text/html; charset=utf-8"),
            ("/app.js", "text/javascript; charset=utf-8"),
            ("/gamepad.js", "text/javascript; charset=utf-8"),
            ("/style.css", "text/css; charset=utf-8"),
            (
                "/vendor/three.module.min.js",
                "text/javascript; charset=utf-8",
            ),
        ];

        for (url, content_type) in expected {
            let response = raw(&mut fixture, "GET", url, Some(HOST), None);
            assert_eq!(response.status, 200, "{url}");
            assert_eq!(response.content_type, content_type, "{url}");
        }
        let query = raw(&mut fixture, "GET", "/app.js?v=2", Some(HOST), None);
        assert_eq!(query.status, 200);
    }

    #[test]
    fn unknown_paths_and_methods_are_refused() {
        let mut fixture = Fixture::new("routes");

        assert_eq!(
            raw(&mut fixture, "GET", "/secret", Some(HOST), None).status,
            404
        );
        assert_eq!(
            raw(&mut fixture, "GET", "/../Cargo.toml", Some(HOST), None).status,
            404
        );
        assert_eq!(raw(&mut fixture, "POST", "/", Some(HOST), None).status, 405);
        assert_eq!(
            raw(
                &mut fixture,
                "DELETE",
                "/api/state",
                Some(HOST),
                Some(TOKEN)
            )
            .status,
            405
        );
        assert_eq!(
            raw(&mut fixture, "GET", "/api/binding", Some(HOST), Some(TOKEN)).status,
            405
        );
        assert_eq!(
            raw(&mut fixture, "GET", "/api/nope", Some(HOST), Some(TOKEN)).status,
            404
        );
    }

    #[test]
    fn oversized_bodies_are_rejected() {
        let mut fixture = Fixture::new("big");
        let body = vec![b' '; MAX_BODY_BYTES + 1];

        let response = handle(
            &mut fixture.state,
            "PUT",
            "/api/tuning",
            &Headers::new(Some(HOST), Some(TOKEN)),
            &body,
        );

        assert_eq!(response.status, 413);
    }

    #[test]
    fn state_describes_tuning_layers_bindings_and_inputs() {
        let mut fixture = Fixture::new("state");

        let (status, state) = fixture.api("GET", "/api/state", Value::Null);

        assert_eq!(status, 200);
        assert_eq!(state["path"], fixture.path.display().to_string());
        assert_eq!(state["layers"], json!(["base", "vehicle"]));
        assert_eq!(
            state["bindings"],
            json!({"base": {"KEY_W": ["left_stick_up"]}, "vehicle": {"KEY_W": ["r2"]}})
        );
        let sensitivity = state["tuning"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == "aim.sensitivity")
            .unwrap();
        assert_eq!(
            *sensitivity,
            json!({
                "id": "aim.sensitivity",
                "section": "Aim",
                "label": "Sensitivity",
                "help": "Stick deflection per mouse speed. Higher turns faster with less mouse movement.",
                "kind": "float",
                "min": 0.01,
                "max": 5.0,
                "step": 0.01,
                "decimals": 2,
                "value": 0.3,
                "changed": true,
            })
        );
        let invert = state["tuning"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == "aim.invert_y")
            .unwrap();
        assert_eq!(invert["kind"], "bool");
        assert_eq!(invert["value"], false);
        assert_eq!(invert["changed"], false);
        assert!(invert.get("decimals").is_none());
        let inputs = state["inputs"].as_array().unwrap();
        for name in ["KEY_W", "BTN_LEFT", "WHEEL_UP", "WHEEL_DOWN"] {
            assert!(inputs.contains(&json!(name)), "{name}");
        }
    }

    #[test]
    fn putting_a_tuning_value_saves_it_and_returns_the_state() {
        let mut fixture = Fixture::new("tuning");

        let (status, state) = fixture.api(
            "PUT",
            "/api/tuning",
            json!({"id": "aim.sensitivity", "value": 0.456}),
        );

        assert_eq!(status, 200);
        let value = state["tuning"][0]["value"].as_f64().unwrap();
        assert!((value - 0.46).abs() < 1e-9, "{value}");
        assert!(fixture.file().contains("sensitivity = 0.46 # tuned"));
        let (_, over) = fixture.api(
            "PUT",
            "/api/tuning",
            json!({"id": "aim.sensitivity", "value": 50}),
        );
        assert_eq!(over["tuning"][0]["value"], 5.0);
        let (_, toggled) = fixture.api(
            "PUT",
            "/api/tuning",
            json!({"id": "aim.invert_y", "value": true}),
        );
        assert!(fixture.file().contains("invert_y = true"));
        assert_eq!(toggled["tuning"][6]["value"], true);
    }

    #[test]
    fn invalid_tuning_requests_leave_the_file_unchanged() {
        let mut fixture = Fixture::new("tuning-bad");

        let cases = [
            json!({"id": "aim.nope", "value": 1}),
            json!({"id": "aim.sensitivity", "value": "fast"}),
            json!({"id": "aim.invert_y", "value": 1}),
            json!({"value": 1}),
        ];
        for body in cases {
            let (status, error) = fixture.api("PUT", "/api/tuning", body.clone());
            assert_eq!(status, 400, "{body}");
            assert!(error["error"].is_string(), "{body}");
        }
        let (status, error) =
            fixture.api("PUT", "/api/tuning", Value::String("not an object".into()));
        assert_eq!(status, 400);
        assert!(error["error"].is_string());
        let malformed = handle(
            &mut fixture.state,
            "PUT",
            "/api/tuning",
            &Headers::new(Some(HOST), Some(TOKEN)),
            b"{nope",
        );
        assert_eq!(malformed.status, 400);
        assert!(fixture.file().contains("sensitivity = 0.3 # tuned"));
    }

    #[test]
    fn a_refused_tuning_value_never_touches_the_file() {
        let dir = TempDir::new("refused");
        let path = dir.0.join("config.toml");
        std::fs::write(&path, "# empty\n").unwrap();
        let mut state = UiState::new(
            path.clone(),
            Tuner::new("# empty\n").unwrap(),
            TOKEN.to_owned(),
            4242,
        );
        let headers = Headers::new(Some(HOST), Some(TOKEN));

        let response = handle(
            &mut state,
            "PUT",
            "/api/tuning",
            &headers,
            br#"{"id":"ramps.vehicle.steer_rise_ms","value":50}"#,
        );

        assert_eq!(response.status, 400);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# empty\n");
    }

    #[test]
    fn resetting_restores_the_default() {
        let mut fixture = Fixture::new("reset");

        let (status, state) = fixture.api(
            "POST",
            "/api/tuning/reset",
            json!({"id": "aim.sensitivity"}),
        );

        assert_eq!(status, 200);
        assert_eq!(state["tuning"][0]["value"], 0.15);
        assert_eq!(state["tuning"][0]["changed"], false);
        assert!(fixture.file().contains("sensitivity = 0.15 # tuned"));
        let (status, _) = fixture.api("POST", "/api/tuning/reset", json!({"id": "aim.nope"}));
        assert_eq!(status, 400);
    }

    #[test]
    fn bindings_can_be_added_replaced_and_removed_in_base() {
        let mut fixture = Fixture::new("base");

        let (status, state) = fixture.api(
            "PUT",
            "/api/binding",
            json!({"layer": "base", "input": "KEY_E", "actions": ["circle"]}),
        );
        assert_eq!(status, 200);
        assert_eq!(state["bindings"]["base"]["KEY_E"], json!(["circle"]));
        assert!(fixture.file().contains("KEY_E = \"circle\""));

        let (_, state) = fixture.api(
            "PUT",
            "/api/binding",
            json!({"layer": "base", "input": "KEY_W", "actions": ["cross", "r1"]}),
        );
        assert_eq!(state["bindings"]["base"]["KEY_W"], json!(["cross", "r1"]));
        assert!(
            fixture
                .file()
                .contains("KEY_W = [\"cross\", \"r1\"] # walk"),
            "{}",
            fixture.file()
        );

        let (_, state) = fixture.api(
            "PUT",
            "/api/binding",
            json!({"layer": "base", "input": "KEY_E", "actions": []}),
        );
        assert!(state["bindings"]["base"].get("KEY_E").is_none());
        assert!(!fixture.file().contains("KEY_E"));
    }

    #[test]
    fn bindings_in_a_layer_do_not_touch_base() {
        let mut fixture = Fixture::new("layer");

        let (status, state) = fixture.api(
            "PUT",
            "/api/binding",
            json!({"layer": "vehicle", "input": "WHEEL_UP", "actions": ["dpad_up"]}),
        );

        assert_eq!(status, 200);
        assert_eq!(state["bindings"]["vehicle"]["WHEEL_UP"], json!(["dpad_up"]));
        assert_eq!(
            state["bindings"]["base"],
            json!({"KEY_W": ["left_stick_up"]})
        );
        fixture.api(
            "PUT",
            "/api/binding",
            json!({"layer": "vehicle", "input": "KEY_W", "actions": []}),
        );
        assert!(fixture.file().contains("[layers.vehicle]"));
        assert!(fixture.file().contains("KEY_W = \"left_stick_up\" # walk"));
    }

    #[test]
    fn binding_edits_keep_comments() {
        let mut fixture = Fixture::new("comments");

        fixture.api(
            "PUT",
            "/api/binding",
            json!({"layer": "base", "input": "KEY_Q", "actions": ["l1"]}),
        );

        let file = fixture.file();
        for comment in [
            "# my config",
            "# forward",
            "# walk",
            "# Stick deflection.",
            "# tuned",
        ] {
            assert!(file.contains(comment), "{comment} lost:\n{file}");
        }
    }

    #[test]
    fn bad_binding_requests_are_refused_and_change_nothing() {
        let mut fixture = Fixture::new("bad-binding");
        let cases = [
            json!({"layer": "boat", "input": "KEY_A", "actions": ["cross"]}),
            json!({"layer": "base", "input": "KEY_NOPE", "actions": ["cross"]}),
            json!({"layer": "base", "input": "KEY_A", "actions": ["jump"]}),
            json!({"layer": "base", "input": "KEY_A", "actions": ["toggle_layer:boat"]}),
            json!({"layer": "base", "input": "KEY_A"}),
        ];

        for body in cases {
            let (status, error) = fixture.api("PUT", "/api/binding", body.clone());
            assert_eq!(status, 400, "{body}");
            assert!(error["error"].is_string(), "{body}");
        }

        assert_eq!(fixture.file(), CONFIG);
    }

    #[test]
    fn a_failed_save_reports_an_error_and_keeps_the_previous_state() {
        let mut fixture = Fixture::new("save-fails");
        // A directory where the file should be makes the rename fail.
        std::fs::remove_file(&fixture.path).unwrap();
        std::fs::create_dir(&fixture.path).unwrap();

        let (status, error) = fixture.api(
            "PUT",
            "/api/binding",
            json!({"layer": "base", "input": "KEY_E", "actions": ["circle"]}),
        );

        assert_eq!(status, 500);
        assert!(error["error"].is_string());
        let (_, state) = fixture.api("GET", "/api/state", Value::Null);
        assert!(state["bindings"]["base"].get("KEY_E").is_none());
    }

    #[test]
    fn tokens_are_hex_and_compared_exactly() {
        assert!(tokens_match("abc", "abc"));
        assert!(!tokens_match("abc", "abd"));
        assert!(!tokens_match("abc", "abcd"));
        assert_eq!(hex(&[0x00, 0xab, 0xff]), "00abff");
    }
}
