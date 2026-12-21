use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

use serde_json::{Value, json};

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_serial-tool"))
}

fn spawn() -> (Child, Receiver<Value>, Value) {
    let mut child = binary()
        .args([
            "worker",
            "--mode",
            "simulate",
            "--baud",
            "115200",
            "--simulation-profile-id",
            "loopback-v1",
            "--control-port",
            "0",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let line = line.unwrap();
            if line.is_empty() {
                continue;
            }
            let value: Value =
                serde_json::from_str(&line).expect("stdout must contain JSON objects");
            assert!(value.is_object());
            assert_eq!(value["schema_version"].as_u64(), Some(3));
            assert_timestamp(&value);
            sender.send(value).unwrap();
        }
    });
    let ready = next(&receiver);
    assert_eq!(ready["event"], "ready");
    assert_eq!(ready["mode"], "simulate");
    assert_eq!(ready["simulation_profile_id"], "loopback-v1");
    assert!(!ready["run_id"].as_str().unwrap().is_empty());
    assert_eq!(
        ready["features"],
        json!({"common.async_jobs": {"contract_version": 1}})
    );
    assert!(ready.get("cancel_url").is_none());
    assert!(ready.get("stream").is_none());
    for key in ["status_url", "command_url", "stop_url"] {
        assert!(
            ready[key]
                .as_str()
                .unwrap()
                .starts_with("http://127.0.0.1:")
        );
    }
    (child, receiver, ready)
}

fn next(receiver: &Receiver<Value>) -> Value {
    receiver.recv_timeout(Duration::from_secs(5)).unwrap()
}

fn assert_timestamp(value: &Value) {
    let time = value["timestamp_utc"].as_str().unwrap();
    chrono::DateTime::parse_from_rfc3339(time).unwrap();
    assert!(time.ends_with('Z') || time.ends_with("+00:00"));
}

fn assert_common_error(error: &Value, category: &str) {
    assert_eq!(error["category"], category);
    assert!(!error["code"].as_str().unwrap().is_empty());
    assert!(!error["message"].as_str().unwrap().is_empty());
    assert!(error["details"].is_object());
}

fn assert_terminal(value: &Value) {
    assert_eq!(value["event"], "job_finished");
    assert!(!value["worker_job_id"].as_str().unwrap().is_empty());
    assert!(!value["command"].as_str().unwrap().is_empty());
    assert!(value.get("job_id").is_some());
    assert!(value["job_id"].is_null() || value["job_id"].is_string());
    assert!(value.get("result").is_some());
    assert!(value.get("error").is_some());
    assert_timestamp(value);
    match value["state"].as_str().unwrap() {
        "succeeded" => {
            assert_eq!(value["ok"], true);
            assert_eq!(value["error"], Value::Null);
        }
        "failed" => {
            assert_eq!(value["ok"], false);
            assert_common_error(&value["error"], "execution");
        }
        state => panic!("unexpected terminal state: {state}"),
    }
}

fn request(url: &str, method: &str, body: &str) -> (u16, Value) {
    let address = url.strip_prefix("http://").unwrap();
    let (host, path) = address.split_once('/').unwrap();
    let mut stream = TcpStream::connect(host).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    thread::sleep(Duration::from_millis(20));
    write!(stream, "{method} /{path} HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    stream.flush().unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (head, body) = response.split_once("\r\n\r\n").unwrap();
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    let value: Value = serde_json::from_str(body).unwrap();
    assert_eq!(value["schema_version"].as_u64(), Some(3));
    assert!(!value["run_id"].as_str().unwrap().is_empty());
    if method == "GET" && status == 200 {
        assert_timestamp(&value);
        assert!(matches!(
            value["worker_state"].as_str(),
            Some("running" | "stopping")
        ));
        assert_eq!(value["fatal_error"], Value::Null);
        assert!(value.get("fatal_error").is_some());
        assert_eq!(
            value["features"]["common.async_jobs"],
            json!({"contract_version": 1})
        );
        if value.get("stream").is_some() {
            assert_eq!(
                value["features"]["common.streaming"],
                json!({"contract_version": 1, "lifecycles": ["run_bound"]})
            );
        } else {
            assert!(value["features"].get("common.streaming").is_none());
        }
        assert!(value.get("active_job").is_some());
        assert!(value.get("last_job").is_some());
        if !value["active_job"].is_null() {
            let active = &value["active_job"];
            assert!(matches!(
                active["state"].as_str(),
                Some("queued" | "running")
            ));
            assert!(!active["worker_job_id"].as_str().unwrap().is_empty());
            assert!(!active["command"].as_str().unwrap().is_empty());
            assert!(active.get("job_id").is_some());
            assert_timestamp(active);
        }
        if !value["last_job"].is_null() {
            assert_terminal(&value["last_job"]);
        }
    } else {
        assert!(value.get("error").is_some());
        if status < 400 {
            assert_eq!(value["status"], "accepted");
            assert_eq!(value["error"], Value::Null);
        } else {
            assert_common_error(
                &value["error"],
                if status == 409 {
                    "admission"
                } else if status >= 500 {
                    "worker"
                } else {
                    "validation"
                },
            );
        }
        if path == "command" {
            assert!(value.get("command").is_some());
            assert!(value.get("job_id").is_some());
            assert!(value.get("kind").is_some());
            assert!(value.get("worker_job_id").is_some());
            if status == 202 {
                assert_eq!(value["kind"], "async_job");
                assert!(!value["worker_job_id"].as_str().unwrap().is_empty());
            } else {
                assert_eq!(value["worker_job_id"], Value::Null);
            }
        }
    }
    (status, value)
}

fn wait_terminal(receiver: &Receiver<Value>, run_id: &str) -> Value {
    loop {
        let event = next(receiver);
        assert_eq!(event["run_id"], run_id);
        assert_ne!(event["event"], "job_failed");
        if event["event"] == "job_finished" {
            assert_terminal(&event);
            return event;
        }
    }
}

fn stop(child: &mut Child, receiver: &Receiver<Value>, ready: &Value, body: &str) {
    let (code, response) = request(ready["stop_url"].as_str().unwrap(), "POST", body);
    assert_eq!(code, 200);
    assert_eq!(response["status"], "accepted");
    let (code, _) = request(
        ready["stop_url"].as_str().unwrap(),
        "POST",
        r#"{"schema_version":3,"reason":"test complete"}"#,
    );
    assert_eq!(code, 200);
    let (code, rejected) = request(
        ready["command_url"].as_str().unwrap(),
        "POST",
        &json!({"schema_version":3,"command":"send","arguments":{"tx_hex":"00"}}).to_string(),
    );
    assert_eq!(code, 409);
    assert_eq!(rejected["reason"], "stopping");
    let mut summary = None;
    let mut stop_events = 0;
    loop {
        let event = match receiver.recv_timeout(Duration::from_secs(5)) {
            Ok(event) => event,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(error) => panic!("stdout did not reach EOF: {error}"),
        };
        assert_eq!(event["run_id"], ready["run_id"]);
        assert_ne!(
            event["event"], "job_finished",
            "unexpected duplicate terminal"
        );
        assert_ne!(event["event"], "job_failed");
        if event["event"] == "stop_requested" {
            stop_events += 1;
        }
        if event["event"] == "summary" {
            assert!(summary.is_none(), "duplicate summary");
            summary = Some(event);
        }
    }
    assert_eq!(stop_events, 1);
    let summary = summary.expect("summary event");
    assert_eq!(summary["ok"], true);
    assert_eq!(summary["exit_code"], 0);
    assert_eq!(summary["fatal_error"], Value::Null);
    assert_eq!(child.wait().unwrap().code(), Some(0));
}

fn sequence(steps: Value) -> Value {
    json!({
        "sequence_version": 1,
        "transport": {
            "type": "serial",
            "settings": {
                "baud_rate": 115200, "data_bits": 8, "parity": "none",
                "stop_bits": 1, "flow_control": "none", "timeout_ms": 1000
            }
        },
        "steps": steps,
    })
}

fn sequence_request(sequence: Value) -> Value {
    json!({"schema_version": 3, "command": "run-sequence", "arguments": {"sequence": sequence}, "job_id": "sequence-client"})
}

#[test]
fn startup_validation_and_bind_failure() {
    for args in [
        vec!["worker", "--mode", "live", "--baud", "115200"],
        vec!["worker", "--mode", "simulate", "--baud", "115200"],
        vec![
            "worker",
            "--mode",
            "simulate",
            "--baud",
            "115200",
            "--simulation-profile-id",
            "unknown",
        ],
        vec![
            "worker",
            "--mode",
            "simulate",
            "--baud",
            "115200",
            "--simulation-profile-id",
            "periodic-rx-v1",
        ],
        vec![
            "worker",
            "--mode",
            "simulate",
            "--baud",
            "115200",
            "--simulation-profile-id",
            "periodic-rx-v1",
            "--streaming",
            "--port",
            "COM4",
        ],
        vec![
            "worker",
            "--mode",
            "live",
            "--baud",
            "115200",
            "--port",
            "COM4",
            "--simulation-profile-id",
            "loopback-v1",
        ],
        vec![
            "worker",
            "--mode",
            "simulate",
            "--baud",
            "115200",
            "--simulation-profile-id",
            "loopback-v1",
            "--port",
            "COM4",
        ],
    ] {
        let output = binary().args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        let error: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(error["schema_version"], 3);
        assert_eq!(error["event"], "error");
        assert_eq!(error["scope"], "request");
        assert_eq!(error["fatal"], false);
        assert_common_error(&error["error"], "validation");
    }
    let guard = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = guard.local_addr().unwrap().port().to_string();
    let output = binary()
        .args([
            "worker",
            "--mode",
            "simulate",
            "--baud",
            "115200",
            "--simulation-profile-id",
            "loopback-v1",
            "--control-port",
            &port,
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    let lines: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines[0]["event"], "error");
    assert_eq!(lines[0]["schema_version"], 3);
    assert_eq!(lines[0]["scope"], "worker");
    assert_eq!(lines[0]["fatal"], true);
    assert_common_error(&lines[0]["error"], "worker");
    assert_eq!(lines[1]["event"], "summary");
    assert_eq!(lines[1]["ok"], false);
    assert_eq!(lines[1]["fatal_error"], lines[0]["error"]);
    assert_eq!(lines[1]["exit_code"], 3);
    assert_eq!(lines[1]["run_id"], lines[0]["run_id"]);
    assert_eq!(lines.len(), 2);
}

#[test]
fn simulation_session_lifecycle() {
    let output = binary().args(["manifest", "--json"]).output().unwrap();
    assert!(output.status.success());
    let manifest: Value = serde_json::from_slice(&output.stdout).unwrap();
    let commands = manifest["commands"].as_object().unwrap();
    let mut exercised = Vec::new();
    let (mut child, receiver, ready) = spawn();
    assert_eq!(
        manifest["features"]["common.streaming"],
        json!({"contract_version": 1, "lifecycles": ["run_bound"]})
    );
    assert_eq!(
        ready["features"],
        json!({"common.async_jobs": {"contract_version": 1}})
    );
    let run_id = ready["run_id"].as_str().unwrap();
    let status_url = ready["status_url"].as_str().unwrap();
    let command_url = ready["command_url"].as_str().unwrap();
    let (code, status) = request(status_url, "GET", "");
    assert_eq!(code, 200);
    assert_eq!(status["status"], "ready");
    assert_eq!(status["run_id"], run_id);
    assert_eq!(status["worker_state"], "running");
    assert_eq!(status["active_job"], Value::Null);
    assert_eq!(status["last_job"], Value::Null);
    for key in ["status_url", "command_url", "stop_url"] {
        assert_eq!(status[key], ready[key]);
    }

    let (code, accepted) = request(command_url, "POST", &json!({"schema_version":3,"command":"send","arguments":{"tx_hex":"00 55 AA FF 0D 0A"},"job_id":"client-1"}).to_string());
    assert_eq!(code, 202);
    assert_eq!(accepted["worker_job_id"], "job-1");
    assert_eq!(accepted["job_id"], "client-1");
    assert_eq!(accepted["run_id"], run_id);
    exercised.push("send");
    let finished = wait_terminal(&receiver, run_id);
    assert_eq!(finished["event"], "job_finished");
    assert_eq!(finished["result"]["tx_hex"], "0055aaff0d0a");
    let (_, status) = request(status_url, "GET", "");
    assert_eq!(status["last_job"], finished);
    assert_eq!(status["last_job"]["worker_job_id"], "job-1");
    let (_, status_again) = request(status_url, "GET", "");
    assert_eq!(status_again["last_job"], status["last_job"]);

    let (code, _) = request(
        command_url,
        "POST",
        &json!({"schema_version":3,"command":"receive"}).to_string(),
    );
    assert_eq!(code, 202);
    let finished = wait_terminal(&receiver, run_id);
    assert_eq!(finished["result"]["rx_hex"], "0055aaff0d0a");
    exercised.push("receive");

    let (code, _) = request(command_url, "POST", &json!({"schema_version":3,"command":"query","arguments":{"tx_hex":"00 55 AA FF 0D 0A","delimiter_hex":"0D 0A"}}).to_string());
    assert_eq!(code, 202);
    let finished = wait_terminal(&receiver, run_id);
    assert_eq!(finished["result"]["rx_hex"], "0055aaff0d0a");
    assert_eq!(finished["result"]["delimiter_hex"], "0d0a");
    exercised.push("query");

    let (code, _) = request(
        command_url,
        "POST",
        &json!({"schema_version":3,"command":"receive"}).to_string(),
    );
    assert_eq!(code, 202);
    let failed = wait_terminal(&receiver, run_id);
    assert_eq!(failed["event"], "job_finished");
    assert_eq!(failed["exit_code"], 3);
    assert_eq!(failed["partial_hex"], "");

    let (code, _) = request(command_url, "POST", &json!({"schema_version":3,"command":"query","arguments":{"tx_hex":"aa","delimiter_hex":"0d0a"}}).to_string());
    assert_eq!(code, 202);
    let failed = wait_terminal(&receiver, run_id);
    assert_eq!(failed["partial_hex"], "aa");
    assert_eq!(failed["partial_bytes"], 1);
    assert_eq!(failed["error"]["code"], "serial_error");
    assert_eq!(failed["error"]["details"]["reason"], "read_timeout");
    assert!(child.try_wait().unwrap().is_none());
    let (_, status) = request(status_url, "GET", "");
    assert_eq!(status["status"], "ready");
    assert_eq!(status["last_job"]["event"], "job_finished");
    assert_eq!(status["last_job"], failed);
    let (_, status_again) = request(status_url, "GET", "");
    assert_eq!(status_again["last_job"], failed);

    // Query partial bytes were already reported: a later Receive must not
    // receive the same bytes again from the ordinary Worker session buffer.
    let (code, _) = request(
        command_url,
        "POST",
        &json!({"schema_version":3,"command":"receive"}).to_string(),
    );
    assert_eq!(code, 202);
    let next_read = wait_terminal(&receiver, run_id);
    assert_eq!(next_read["state"], "failed");
    assert_eq!(next_read["partial_hex"], "");
    assert_eq!(next_read["partial_bytes"], 0);
    assert_eq!(next_read["error"]["details"]["reason"], "read_timeout");

    let file = SendFileFixture::new(&[0x55]);
    let (code, accepted) = request(command_url, "POST", &send_file_request(&file.0).to_string());
    assert_eq!(code, 202);
    let terminal = wait_terminal(&receiver, run_id);
    assert_eq!(terminal["worker_job_id"], accepted["worker_job_id"]);
    assert_eq!(terminal["state"], "succeeded");
    exercised.push("send-file");
    let body = sequence_request(sequence(json!([
        {"id":"read-file-byte","type":"read","max_bytes":1}
    ])));
    let (code, accepted) = request(command_url, "POST", &body.to_string());
    assert_eq!(code, 202);
    let terminal = wait_terminal(&receiver, run_id);
    assert_eq!(terminal["worker_job_id"], accepted["worker_job_id"]);
    assert_eq!(terminal["state"], "succeeded");
    exercised.push("run-sequence");
    exercised.sort_unstable();
    let mut declared: Vec<_> = commands.keys().map(String::as_str).collect();
    declared.sort_unstable();
    assert_eq!(declared, exercised);
    for command in exercised {
        assert_eq!(commands[command]["kind"], "async_job");
    }
    stop(&mut child, &receiver, &ready, "");
}

#[test]
fn strict_command_envelope_and_argument_validation() {
    let (mut child, receiver, ready) = spawn();
    let url = ready["command_url"].as_str().unwrap();
    for body in [
        "{}",
        r#"{"schema_version":1,"command":"send"}"#,
        r#"{"schema_version":"3","command":"send"}"#,
        r#"{"schema_version":2,"command":"send"}"#,
        r#"{"schema_version":3.0,"command":"send"}"#,
        r#"{"schema_version":3e0,"command":"send"}"#,
        r#"{"schema_version":true,"command":"send"}"#,
        r#"{"schema_version":3,"command":"send","arguments":{"tx_hex":"00"},"extra":1}"#,
        r#"{"schema_version":3,"command":"send","arguments":{"tx_hex":"00"},"context":{}}"#,
        r#"{"schema_version":3,"command":"send","arguments":[]}"#,
        r#"{"schema_version":3,"command":"send","job_id":3}"#,
        r#"{"schema_version":3,"command":"unknown"}"#,
        r#"{"schema_version":3,"command":"send","arguments":{"tx_hex":"00","extra":1}}"#,
        r#"{"schema_version":3,"command":"send","arguments":{"tx_hex":"0g"}}"#,
        r#"{"schema_version":3,"command":"receive","arguments":{"max_bytes":true}}"#,
        r#"{"schema_version":3,"command":"receive","arguments":{"max_bytes":0}}"#,
        r#"{"schema_version":3,"command":"query","arguments":{"tx_hex":"00","delimiter_hex":"0001","max_bytes":1}}"#,
        "not json",
        "[]",
    ] {
        let (code, result) = request(url, "POST", body);
        assert_eq!(code, 400, "{body}");
        assert_eq!(result["status"], "error");
        assert_eq!(result["error"]["code"], "validation_error");
    }
    let (_, status) = request(ready["status_url"].as_str().unwrap(), "GET", "");
    assert_eq!(status["active_job"], Value::Null);
    assert_eq!(status["last_job"], Value::Null);
    assert!(receiver.try_recv().is_err());
    let stop_url = ready["stop_url"].as_str().unwrap();
    for body in [
        "[]",
        "null",
        "not json",
        r#"{"extra":true}"#,
        r#"{"schema_version":2}"#,
        r#"{"schema_version":"3"}"#,
        r#"{"schema_version":true}"#,
        r#"{"schema_version":3.0}"#,
        r#"{"schema_version":3e0}"#,
        r#"{"reason":null}"#,
        r#"{"reason":3}"#,
    ] {
        let (code, response) = request(stop_url, "POST", body);
        assert_eq!(code, 400, "{body}");
        assert_eq!(response["status"], "error");
    }
    let (_, status) = request(ready["status_url"].as_str().unwrap(), "GET", "");
    assert_eq!(status["worker_state"], "running");
    assert!(receiver.try_recv().is_err());
    stop(&mut child, &receiver, &ready, "{}");
}

#[test]
fn sequence_admission_rejects_invalid_definitions_and_settings() {
    let (mut child, receiver, ready) = spawn();
    let url = ready["command_url"].as_str().unwrap();
    let steps = json!([{"id":"send-byte","type":"send_bytes","hex":"55"}]);
    let valid = sequence(steps.clone());
    let mut mismatch = valid.clone();
    mismatch["transport"]["settings"]["baud_rate"] = json!(9600);
    let mut wrong_transport = valid.clone();
    wrong_transport["transport"] = json!({"type":"tcp","settings":{"io_timeout_ms":1000}});
    let mut version = valid.clone();
    version["sequence_version"] = json!(2);
    let mut unknown = valid.clone();
    unknown["extra"] = json!(true);
    let duplicate = sequence(json!([
        {"id":"same","type":"send_bytes","hex":"55"},
        {"id":"same","type":"read","max_bytes":1}
    ]));
    let cases = [
        json!({"schema_version":3,"command":"run-sequence"}),
        sequence_request(Value::Null),
        sequence_request(json!([])),
        json!({"schema_version":3,"command":"run-sequence","arguments":{"sequence":valid,"port":"COM4"}}),
        sequence_request(version),
        sequence_request(unknown),
        sequence_request(duplicate),
        sequence_request(mismatch),
        sequence_request(wrong_transport),
    ];
    for body in cases {
        let (code, response) = request(url, "POST", &body.to_string());
        assert_eq!(code, 400, "{body}");
        assert_eq!(response["status"], "error");
        assert_eq!(response["error"]["code"], "validation_error");
    }
    let (_, status) = request(ready["status_url"].as_str().unwrap(), "GET", "");
    assert_eq!(status["active_job"], Value::Null);
    assert_eq!(status["last_job"], Value::Null);
    assert!(receiver.try_recv().is_err());
    stop(&mut child, &receiver, &ready, "");
}

#[test]
fn sequence_uses_persistent_session_and_preserves_results_and_failures() {
    let (mut child, receiver, ready) = spawn();
    let run_id = ready["run_id"].as_str().unwrap();
    let url = ready["command_url"].as_str().unwrap();
    let (code, _) = request(
        url,
        "POST",
        &json!({"schema_version":3,"command":"send","arguments":{"tx_hex":"55"}}).to_string(),
    );
    assert_eq!(code, 202);
    assert_eq!(wait_terminal(&receiver, run_id)["event"], "job_finished");

    let request_body = sequence_request(sequence(json!([
        {"id":"read-pending","type":"read","max_bytes":1},
        {"id":"send-frame","type":"send_bytes","hex":"0055aaff0d0a"},
        {"id":"read-frame","type":"read_until","delimiter_hex":"0d0a","max_bytes":64}
    ])));
    let (code, accepted) = request(url, "POST", &request_body.to_string());
    assert_eq!(code, 202);
    assert_eq!(accepted["status"], "accepted");
    assert_eq!(accepted["command"], "run-sequence");
    assert!(accepted["worker_job_id"].as_str().is_some());
    let finished = wait_terminal(&receiver, run_id);
    assert_eq!(finished["event"], "job_finished");
    assert_eq!(finished["worker_job_id"], accepted["worker_job_id"]);
    assert_eq!(finished["result"]["sequence_version"], 1);
    assert_eq!(
        finished["result"]["step_results"],
        json!([
            {"step_id":"read-pending","type":"read","rx_hex":"55","rx_bytes":1},
            {"step_id":"send-frame","type":"send_bytes","bytes_written":6},
            {"step_id":"read-frame","type":"read_until","rx_hex":"0055aaff0d0a","rx_bytes":6}
        ])
    );
    assert_eq!(
        finished["result"]["transcript"],
        json!([
            {"step_id":"read-pending","direction":"rx","hex":"55","bytes":1},
            {"step_id":"send-frame","direction":"tx","hex":"0055aaff0d0a","bytes":6},
            {"step_id":"read-frame","direction":"rx","hex":"0055aaff0d0a","bytes":6}
        ])
    );

    let failure = sequence_request(sequence(json!([
        {"id":"send-byte","type":"send_bytes","hex":"aa"},
        {"id":"read-reply","type":"read_until","delimiter_hex":"0d0a","max_bytes":8}
    ])));
    let (code, _) = request(url, "POST", &failure.to_string());
    assert_eq!(code, 202);
    let failed = wait_terminal(&receiver, run_id);
    assert_eq!(failed["event"], "job_finished");
    assert_eq!(failed["error"]["code"], "sequence_execution_error");
    assert_eq!(failed["exit_code"], 3);
    assert_eq!(failed["step_id"], "read-reply");
    assert_eq!(failed["partial_hex"], "aa");
    assert_eq!(failed["partial_bytes"], 1);
    assert_eq!(
        failed["step_results"],
        json!([{"step_id":"send-byte","type":"send_bytes","bytes_written":1}])
    );
    assert_eq!(
        failed["transcript"],
        json!([{"step_id":"send-byte","direction":"tx","hex":"aa","bytes":1}])
    );
    assert!(child.try_wait().unwrap().is_none());
    let (_, status) = request(ready["status_url"].as_str().unwrap(), "GET", "");
    assert_eq!(status["status"], "ready");
    assert_eq!(status["last_job"], failed);
    stop(&mut child, &receiver, &ready, "");
}

#[test]
fn active_sequence_is_busy_and_stop_waits_for_completion() {
    let (mut child, receiver, ready) = spawn();
    let run_id = ready["run_id"].as_str().unwrap();
    let url = ready["command_url"].as_str().unwrap();
    let request_body = sequence_request(sequence(
        json!([{"id":"pause","type":"wait","duration_ms":500}]),
    ));
    let (code, _) = request(url, "POST", &request_body.to_string());
    assert_eq!(code, 202);
    loop {
        let event = next(&receiver);
        if event["event"] == "job_started" {
            break;
        }
    }
    let (_, status) = request(ready["status_url"].as_str().unwrap(), "GET", "");
    assert_eq!(status["worker_state"], "running");
    assert_eq!(status["active_job"]["state"], "running");
    let (code, rejected) = request(
        url,
        "POST",
        &json!({"schema_version":3,"command":"send","arguments":{"tx_hex":"55"}}).to_string(),
    );
    assert_eq!(code, 409);
    assert_eq!(rejected["reason"], "busy");
    let (code, response) = request(ready["stop_url"].as_str().unwrap(), "POST", "");
    assert_eq!(code, 200);
    assert_eq!(response["status"], "accepted");
    let (_, status) = request(ready["status_url"].as_str().unwrap(), "GET", "");
    assert_eq!(status["worker_state"], "stopping");
    let (code, rejected) = request(url, "POST", &request_body.to_string());
    assert_eq!(code, 409);
    assert_eq!(rejected["reason"], "stopping");
    let finished = wait_terminal(&receiver, run_id);
    assert_eq!(finished["event"], "job_finished");
    assert_eq!(
        finished["result"]["step_results"][0]["requested_duration_ms"],
        500
    );
    loop {
        let event = next(&receiver);
        if event["event"] == "summary" {
            assert_eq!(event["ok"], true);
            assert_eq!(event["exit_code"], 0);
            break;
        }
    }
    assert_eq!(child.wait().unwrap().code(), Some(0));
    assert!(matches!(
        receiver.recv_timeout(Duration::from_secs(5)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
}

struct SendFileFixture(PathBuf);

impl SendFileFixture {
    fn new(bytes: &[u8]) -> Self {
        let path =
            std::env::temp_dir().join(format!("serial-worker-{}.data", uuid::Uuid::new_v4()));
        File::create(&path).unwrap().write_all(bytes).unwrap();
        Self(path)
    }
}

impl Drop for SendFileFixture {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).unwrap();
    }
}

fn send_file_request(path: &std::path::Path) -> Value {
    json!({"schema_version": 3, "command": "send-file", "arguments": {"path": path}, "job_id": "file-client"})
}

#[test]
fn send_file_request_validation_does_not_admit_invalid_jobs() {
    let (mut child, receiver, ready) = spawn();
    let url = ready["command_url"].as_str().unwrap();
    let fixture = SendFileFixture::new(&[0x55]);
    for arguments in [
        json!({}),
        json!({"path": null}),
        json!({"path": 42}),
        json!({"path": true}),
        json!({"path": []}),
        json!({"path": {}}),
        json!({"path": ""}),
        json!({"path": " \t "}),
        json!({"path": "payload.bin"}),
        json!({"path": "C:payload.bin"}),
        json!({"path": fixture.0, "extra": 1}),
    ] {
        let body = json!({"schema_version": 3, "command": "send-file", "arguments": arguments});
        let (code, response) = request(url, "POST", &body.to_string());
        assert_eq!(code, 400, "{body}");
        assert_eq!(response["error"]["code"], "validation_error");
    }
    #[cfg(windows)]
    for path in [
        r"\\server\share\payload.bin",
        r"\\?\UNC\server\share\payload.bin",
        r"\\.\COM4",
    ] {
        assert_eq!(
            request(
                url,
                "POST",
                &send_file_request(std::path::Path::new(path)).to_string()
            )
            .0,
            400
        );
    }
    let (_, status) = request(ready["status_url"].as_str().unwrap(), "GET", "");
    assert_eq!(status["active_job"], Value::Null);
    assert_eq!(status["last_job"], Value::Null);
    assert!(receiver.try_recv().is_err());
    let (code, accepted) = request(url, "POST", &send_file_request(&fixture.0).to_string());
    assert_eq!(code, 202);
    assert_eq!(accepted["worker_job_id"], "job-1");
    assert_eq!(accepted["job_id"], "file-client");
    assert_eq!(
        wait_terminal(&receiver, ready["run_id"].as_str().unwrap())["event"],
        "job_finished"
    );
    stop(&mut child, &receiver, &ready, "");
}

#[test]
fn send_file_raw_binary_chunk_boundaries_and_success_result() {
    let (mut child, receiver, ready) = spawn();
    let url = ready["command_url"].as_str().unwrap();
    let run_id = ready["run_id"].as_str().unwrap();
    for size in [6, 4095, 4096, 4097, 12299] {
        let bytes: Vec<u8> = (0..size)
            .map(|index| [0x00, 0xff, 0x0d, 0x0a, 0x80, 0xc0][index % 6])
            .collect();
        let fixture = SendFileFixture::new(&bytes);
        let (code, accepted) = request(url, "POST", &send_file_request(&fixture.0).to_string());
        assert_eq!(code, 202);
        let terminal = wait_terminal(&receiver, run_id);
        assert_eq!(terminal["event"], "job_finished");
        assert_eq!(terminal["worker_job_id"], accepted["worker_job_id"]);
        assert_eq!(terminal["job_id"], "file-client");
        assert_eq!(
            terminal["result"],
            json!({"file_bytes": size, "bytes_written": size})
        );
        assert!(terminal.to_string().len() < 512);
        assert!(terminal.get("tx_hex").is_none());
        let (_, status) = request(ready["status_url"].as_str().unwrap(), "GET", "");
        assert_eq!(status["last_job"], terminal);
        assert_eq!(status["status"], "ready");
        let mut received = Vec::new();
        while received.len() < size {
            let (code, _) = request(url, "POST", &json!({"schema_version": 3, "command": "receive", "arguments": {"max_bytes": size - received.len()}}).to_string());
            assert_eq!(code, 202);
            let terminal = wait_terminal(&receiver, run_id);
            assert_eq!(terminal["event"], "job_finished");
            let hex = terminal["result"]["rx_hex"].as_str().unwrap();
            received.extend(
                hex.as_bytes().as_chunks::<2>().0.iter().map(|pair| {
                    u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()
                }),
            );
        }
        assert_eq!(received, bytes);
    }
    stop(&mut child, &receiver, &ready, "{}");
}

#[test]
fn send_file_file_errors_are_job_failures_and_cleanup_succeeds() {
    let (mut child, receiver, ready) = spawn();
    let url = ready["command_url"].as_str().unwrap();
    let run_id = ready["run_id"].as_str().unwrap();
    let empty = SendFileFixture::new(&[]);
    let missing = std::env::temp_dir().join(format!("missing-{}.bin", uuid::Uuid::new_v4()));
    let directory = std::env::temp_dir();
    let paths = vec![missing, empty.0.clone(), directory];
    #[cfg(windows)]
    let mut paths = paths;
    let locked_fixture = SendFileFixture::new(&[0xff]);
    #[cfg(windows)]
    let _locked_file = {
        use std::os::windows::fs::OpenOptionsExt;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&locked_fixture.0)
            .unwrap();
        paths.push(locked_fixture.0.clone());
        file
    };
    #[cfg(not(windows))]
    let _ = &locked_fixture;
    for path in &paths {
        let (code, accepted) = request(url, "POST", &send_file_request(path).to_string());
        assert_eq!(code, 202);
        let terminal = wait_terminal(&receiver, run_id);
        assert_eq!(terminal["event"], "job_finished");
        assert_eq!(terminal["worker_job_id"], accepted["worker_job_id"]);
        assert_eq!(terminal["error"]["code"], "file_error");
        assert_eq!(terminal["exit_code"], 3);
        assert_eq!(terminal["result"]["bytes_written"], 0);
        if path == &empty.0 {
            assert_eq!(terminal["result"]["file_bytes"], 0);
        } else {
            assert!(terminal["result"].get("file_bytes").is_none());
        }
        let (_, status) = request(ready["status_url"].as_str().unwrap(), "GET", "");
        assert_eq!(status["last_job"], terminal);
        assert_eq!(status["status"], "ready");
        assert!(child.try_wait().unwrap().is_none());
    }
    let fixture = SendFileFixture::new(&[0x55]);
    assert_eq!(
        request(url, "POST", &send_file_request(&fixture.0).to_string()).0,
        202
    );
    assert_eq!(wait_terminal(&receiver, run_id)["event"], "job_finished");
    let (code, response) = request(ready["stop_url"].as_str().unwrap(), "POST", "");
    assert_eq!(code, 200);
    assert_eq!(response["status"], "accepted");
    let mut summaries = 0;
    while let Ok(event) = receiver.recv_timeout(Duration::from_secs(5)) {
        assert_ne!(event["event"], "job_finished");
        assert_ne!(event["event"], "job_failed");
        if event["event"] == "summary" {
            summaries += 1;
            assert_eq!(event["ok"], true);
            assert_eq!(event["exit_code"], 0);
            assert_eq!(event["accepted"], paths.len() + 1);
            assert_eq!(event["failed"], paths.len());
            assert_eq!(event["succeeded"], 1);
        }
    }
    assert_eq!(summaries, 1);
    assert_eq!(child.wait().unwrap().code(), Some(0));
}

fn spawn_stream() -> (Child, Receiver<Value>, Value) {
    spawn_stream_profile("loopback-v1")
}

fn spawn_stream_profile(profile: &str) -> (Child, Receiver<Value>, Value) {
    let mut child = binary()
        .args([
            "worker",
            "--mode",
            "simulate",
            "--baud",
            "115200",
            "--simulation-profile-id",
            profile,
            "--streaming",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let value: Value = serde_json::from_str(&line.unwrap()).unwrap();
            sender.send(value).unwrap();
        }
    });
    let ready = next(&receiver);
    assert_eq!(ready["event"], "ready");
    assert_eq!(ready["simulation_profile_id"], profile);
    assert_eq!(
        ready["features"],
        json!({
            "common.async_jobs": {"contract_version": 1},
            "common.streaming": {"contract_version": 1, "lifecycles": ["run_bound"]}
        })
    );
    assert_eq!(ready["stream"], json!({"lifecycle": "run_bound"}));
    let active = next(&receiver);
    assert_eq!(active["event"], "status");
    assert_eq!(
        active["stream"],
        json!({"lifecycle": "run_bound", "state": "active"})
    );
    assert_eq!(active["worker_state"], "running");
    assert_eq!(active["fatal_error"], Value::Null);
    assert_eq!(active["active_job"], Value::Null);
    assert_eq!(active["last_job"], Value::Null);
    (child, receiver, ready)
}

fn stop_stream(child: &mut Child, receiver: &Receiver<Value>, ready: &Value) {
    let (code, accepted) = request(ready["stop_url"].as_str().unwrap(), "POST", "{}");
    assert_eq!(code, 200);
    assert_eq!(accepted["status"], "accepted");
    let mut ended = false;
    let mut summary = false;
    while !summary {
        let item = next(receiver);
        if item["event"] == "status" && item["stream"]["state"] == "ended" {
            assert!(!ended);
            assert_eq!(item["worker_state"], "stopping");
            assert_eq!(item["fatal_error"], Value::Null);
            assert_eq!(item["active_job"], Value::Null);
            assert_eq!(item["last_job"]["state"], "succeeded");
            ended = true;
        }
        if ended {
            assert_ne!(item["event"], "rx", "RX emitted after stream ended");
        }
        if item["event"] == "summary" {
            assert!(ended, "stream must end before summary");
            assert_eq!(item["ok"], true);
            summary = true;
        }
    }
    assert!(child.wait().unwrap().success());
}

#[test]
fn streaming_rx_is_independent_of_receive_jobs() {
    let (mut child, receiver, ready) = spawn_stream();
    let url = ready["command_url"].as_str().unwrap();
    let (code, status) = request(ready["status_url"].as_str().unwrap(), "GET", "");
    assert_eq!(code, 200);
    assert_eq!(
        status["stream"],
        json!({"lifecycle": "run_bound", "state": "active"})
    );
    for body in [
        json!({"schema_version": 3, "command": "receive"}),
        json!({
            "schema_version": 3,
            "command": "query",
            "arguments": {"tx_hex": "aa", "delimiter_hex": "0d0a"}
        }),
        sequence_request(sequence(json!([
            {"id": "send", "type": "send_bytes", "hex": "aa"}
        ]))),
    ] {
        let (code, rejected) = request(url, "POST", &body.to_string());
        assert_eq!(code, 400);
        assert_eq!(rejected["error"]["code"], "validation_error");
        assert_eq!(rejected["worker_job_id"], Value::Null);
    }
    let (code, status) = request(ready["status_url"].as_str().unwrap(), "GET", "");
    assert_eq!(code, 200);
    assert_eq!(status["active_job"], Value::Null);
    assert_eq!(status["last_job"], Value::Null);
    let payload = [0x00, 0xff, 0x0d, 0x0a, 0x55];
    let (code, admission) = request(
        url,
        "POST",
        &json!({
            "schema_version": 3,
            "command": "send",
            "arguments": {"tx_hex": "00ff0d0a55"}
        })
        .to_string(),
    );
    assert_eq!(code, 202);
    let mut received = Vec::new();
    let mut terminal_seen = false;
    while received.len() < payload.len() || !terminal_seen {
        let item = next(&receiver);
        match item["event"].as_str() {
            Some("rx") => {
                assert_eq!(item["run_id"], ready["run_id"]);
                let hex = item["rx_hex"].as_str().unwrap();
                assert_eq!(item["rx_bytes"], hex.len() / 2);
                for pair in hex.as_bytes().as_chunks::<2>().0 {
                    received
                        .push(u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap());
                }
            }
            Some("job_finished") => {
                assert_eq!(item["worker_job_id"], admission["worker_job_id"]);
                assert_eq!(item["state"], "succeeded");
                assert_eq!(
                    item["result"],
                    json!({"tx_hex": "00ff0d0a55", "tx_bytes": 5})
                );
                terminal_seen = true;
            }
            _ => {}
        }
    }
    assert_eq!(received, payload);
    stop_stream(&mut child, &receiver, &ready);
}

#[test]
fn periodic_rx_streaming_worker_emits_without_tx_and_survives_send_and_stop() {
    let (mut child, receiver, ready) = spawn_stream_profile("periodic-rx-v1");
    let (code, status) = request(ready["status_url"].as_str().unwrap(), "GET", "");
    assert_eq!(code, 200);
    assert_eq!(status["simulation_profile_id"], "periodic-rx-v1");
    assert_eq!(
        status["stream"],
        json!({"lifecycle": "run_bound", "state": "active"})
    );

    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let next_bounded = || {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        assert!(
            !remaining.is_zero(),
            "periodic RX test exceeded 10-second deadline"
        );
        receiver
            .recv_timeout(remaining)
            .expect("timed out waiting for periodic RX or TX completion")
    };
    let mut received = Vec::new();
    while received.len() < 12 {
        let item = next_bounded();
        assert_eq!(item["event"], "rx");
        let hex = item["rx_hex"].as_str().unwrap();
        assert_eq!(item["rx_bytes"], hex.len() / 2);
        for pair in hex.as_bytes().as_chunks::<2>().0 {
            received.push(u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap());
        }
    }
    let before_send = received.len();
    let (code, accepted) = request(
        ready["command_url"].as_str().unwrap(),
        "POST",
        &json!({
            "schema_version": 3,
            "command": "send",
            "arguments": {"tx_hex": "deadbeefff"}
        })
        .to_string(),
    );
    assert_eq!(code, 202);
    let mut completed = false;
    while !completed || received.len() < before_send + 8 {
        let item = next_bounded();
        match item["event"].as_str() {
            Some("rx") => {
                let hex = item["rx_hex"].as_str().unwrap();
                assert_eq!(item["rx_bytes"], hex.len() / 2);
                for pair in hex.as_bytes().as_chunks::<2>().0 {
                    received
                        .push(u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap());
                }
            }
            Some("job_finished") => {
                assert_eq!(item["worker_job_id"], accepted["worker_job_id"]);
                assert_eq!(item["state"], "succeeded");
                assert_eq!(
                    item["result"],
                    json!({"tx_hex": "deadbeefff", "tx_bytes": 5})
                );
                completed = true;
            }
            _ => {}
        }
    }
    assert_eq!(received.len() % 4, 0);
    for (index, record) in received.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(*record, ((index + 1) as u32).to_be_bytes());
    }

    stop_stream(&mut child, &receiver, &ready);
    assert!(matches!(
        receiver.recv_timeout(Duration::from_secs(2)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
}

#[test]
fn streaming_send_file_polls_rx_between_chunks() {
    let (mut child, receiver, ready) = spawn_stream();
    let bytes: Vec<u8> = (0..12299)
        .map(|index| [0x00, 0xff, 0x0d, 0x0a][index % 4])
        .collect();
    let file = SendFileFixture::new(&bytes);
    let (code, accepted) = request(
        ready["command_url"].as_str().unwrap(),
        "POST",
        &send_file_request(&file.0).to_string(),
    );
    assert_eq!(code, 202);
    let mut received = Vec::new();
    let mut terminal_seen = false;
    let mut rx_before_terminal = false;
    while received.len() < bytes.len() || !terminal_seen {
        let item = next(&receiver);
        match item["event"].as_str() {
            Some("rx") => {
                if !terminal_seen {
                    rx_before_terminal = true;
                }
                let hex = item["rx_hex"].as_str().unwrap();
                for pair in hex.as_bytes().as_chunks::<2>().0 {
                    received
                        .push(u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap());
                }
            }
            Some("job_finished") => {
                assert_eq!(item["worker_job_id"], accepted["worker_job_id"]);
                assert_eq!(
                    item["result"],
                    json!({"file_bytes": bytes.len(), "bytes_written": bytes.len()})
                );
                terminal_seen = true;
            }
            _ => {}
        }
    }
    assert_eq!(received, bytes);
    assert!(
        rx_before_terminal,
        "RX was deferred until after send-file completed"
    );
    stop_stream(&mut child, &receiver, &ready);
}

fn spawn_tcp(extra: &[&str]) -> (Child, Receiver<Value>, Value) {
    let mut child = binary()
        .args(["worker", "--transport", "tcp"])
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let value: Value = serde_json::from_str(&line.unwrap()).unwrap();
            if sender.send(value).is_err() {
                break;
            }
        }
    });
    let ready = next(&receiver);
    assert_eq!(ready["event"], "ready", "{ready}");
    assert_eq!(ready["transport"], "tcp");
    assert!(ready.get("serial_settings").is_none());
    (child, receiver, ready)
}

fn tcp_command(ready: &Value, command: &str, arguments: Value) -> (u16, Value) {
    request(
        ready["command_url"].as_str().unwrap(),
        "POST",
        &json!({"schema_version": 3, "command": command, "arguments": arguments}).to_string(),
    )
}

#[test]
fn tcp_simulation_worker_five_jobs_settings_and_admission() {
    let (mut child, receiver, ready) = spawn_tcp(&[
        "--mode",
        "simulate",
        "--simulation-profile-id",
        "loopback-v1",
        "--control-port",
        "0",
    ]);
    assert_eq!(ready["tcp_settings"]["io_timeout_ms"], 1000);
    assert!(ready["tcp_settings"].get("host").is_none());
    assert!(ready["tcp_settings"].get("port").is_none());
    assert_eq!(ready["simulation_profile_id"], "loopback-v1");
    let (_, status) = request(ready["status_url"].as_str().unwrap(), "GET", "");
    assert_eq!(status["transport"], "tcp");
    assert_eq!(status["tcp_settings"], ready["tcp_settings"]);

    let (code, _) = tcp_command(&ready, "send", json!({"tx_hex": "AA55"}));
    assert_eq!(code, 202);
    assert_eq!(
        wait_terminal(&receiver, ready["run_id"].as_str().unwrap())["result"]["tx_hex"],
        "aa55"
    );

    let (code, _) = tcp_command(&ready, "receive", json!({"max_bytes": 16}));
    assert_eq!(code, 202);
    assert_eq!(
        wait_terminal(&receiver, ready["run_id"].as_str().unwrap())["result"]["rx_hex"],
        "aa55"
    );

    let (code, _) = tcp_command(
        &ready,
        "query",
        json!({"tx_hex": "0D0A", "delimiter_hex": "0D0A", "max_bytes": 32}),
    );
    assert_eq!(code, 202);
    assert_eq!(
        wait_terminal(&receiver, ready["run_id"].as_str().unwrap())["result"]["rx_hex"],
        "0d0a"
    );

    let path = std::env::temp_dir().join(format!("serial-tcp-worker-{}.bin", std::process::id()));
    std::fs::write(&path, [0, 0xff, 0x55]).unwrap();
    let (code, _) = tcp_command(&ready, "send-file", json!({"path": path}));
    assert_eq!(code, 202);
    let terminal = wait_terminal(&receiver, ready["run_id"].as_str().unwrap());
    assert_eq!(terminal["result"]["bytes_written"], 3);
    std::fs::remove_file(path).unwrap();

    let mut seq = sequence(json!([{"id":"tx","type":"send_bytes","hex":"01"}]));
    seq["transport"] = json!({"type":"tcp","settings":{"io_timeout_ms":1000}});
    let (code, _) = tcp_command(&ready, "run-sequence", json!({"sequence":seq}));
    assert_eq!(code, 202);
    assert_eq!(
        wait_terminal(&receiver, ready["run_id"].as_str().unwrap())["result"]["sequence_version"],
        1
    );

    let mut wrong = sequence(json!([{"id":"tx","type":"send_bytes","hex":"02"}]));
    wrong["transport"] = json!({"type":"tcp","settings":{"io_timeout_ms":2000}});
    let (code, response) = tcp_command(&ready, "run-sequence", json!({"sequence":wrong}));
    assert_eq!(code, 400);
    assert_eq!(response["error"]["code"], "validation_error");
    let (code, _) = tcp_command(
        &ready,
        "run-sequence",
        json!({"sequence":sequence(json!([{"id":"tx","type":"send_bytes","hex":"02"}]))}),
    );
    assert_eq!(code, 400);
    stop(&mut child, &receiver, &ready, "{}");
}

#[test]
fn tcp_live_worker_socket_jobs_and_fatal_eof() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let (close_sender, close_receiver) = mpsc::channel();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut buffer = [0u8; 1024];
        loop {
            if close_receiver.try_recv().is_ok() {
                break;
            }
            match socket.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => socket.write_all(&buffer[..n]).unwrap(),
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) => {}
                Err(error) => panic!("{error}"),
            }
        }
    });
    let (mut child, receiver, ready) = spawn_tcp(&[
        "--mode",
        "live",
        "--host",
        "127.0.0.1",
        "--tcp-port",
        &port,
        "--io-timeout-ms",
        "1000",
        "--control-port",
        "0",
    ]);
    assert_eq!(ready["tcp_settings"]["port"], port.parse::<u16>().unwrap());
    let (code, _) = tcp_command(&ready, "send", json!({"tx_hex":"AA"}));
    assert_eq!(code, 202);
    assert_eq!(
        wait_terminal(&receiver, ready["run_id"].as_str().unwrap())["ok"],
        true
    );
    let (code, _) = tcp_command(&ready, "receive", json!({"max_bytes":2}));
    assert_eq!(code, 202);
    assert_eq!(
        wait_terminal(&receiver, ready["run_id"].as_str().unwrap())["result"]["rx_hex"],
        "aa"
    );
    let (code, _) = tcp_command(
        &ready,
        "query",
        json!({"tx_hex":"0D0A","delimiter_hex":"0D0A","max_bytes":16}),
    );
    assert_eq!(code, 202);
    assert_eq!(
        wait_terminal(&receiver, ready["run_id"].as_str().unwrap())["result"]["rx_hex"],
        "0d0a"
    );
    let (code, _) = tcp_command(&ready, "receive", json!({"max_bytes":2}));
    assert_eq!(code, 202);
    let timeout = wait_terminal(&receiver, ready["run_id"].as_str().unwrap());
    assert_eq!(timeout["ok"], false);
    assert_eq!(timeout["error"]["code"], "tcp_error");
    let (_, status) = request(ready["status_url"].as_str().unwrap(), "GET", "");
    assert_eq!(status["worker_state"], "running");
    let (code, _) = tcp_command(
        &ready,
        "query",
        json!({"tx_hex":"0D0A","delimiter_hex":"0D0A","max_bytes":16}),
    );
    assert_eq!(code, 202);
    assert_eq!(
        wait_terminal(&receiver, ready["run_id"].as_str().unwrap())["ok"],
        true
    );

    close_sender.send(()).unwrap();
    server.join().unwrap();
    let (code, _) = tcp_command(&ready, "receive", json!({"max_bytes":2}));
    assert_eq!(code, 202);
    let terminal = wait_terminal(&receiver, ready["run_id"].as_str().unwrap());
    assert_eq!(terminal["ok"], false);
    assert_eq!(terminal["error"]["code"], "tcp_error");
    let mut summary = None;
    while let Ok(event) = receiver.recv_timeout(Duration::from_secs(5)) {
        if event["event"] == "summary" {
            summary = Some(event);
        }
    }
    assert_eq!(summary.unwrap()["ok"], false);
    assert_eq!(child.wait().unwrap().code(), Some(3));
}

#[test]
fn tcp_periodic_streaming_worker_reuses_rx_owner_without_host() {
    let (mut child, receiver, ready) = spawn_tcp(&[
        "--mode",
        "simulate",
        "--simulation-profile-id",
        "periodic-rx-v1",
        "--streaming",
    ]);
    assert_eq!(ready["simulation_profile_id"], "periodic-rx-v1");
    let active = next(&receiver);
    assert_eq!(active["event"], "status");
    assert_eq!(active["stream"]["state"], "active");
    assert_eq!(active["transport"], "tcp");
    let mut observed = false;
    for _ in 0..20 {
        let event = next(&receiver);
        if event["event"] == "rx" {
            assert_eq!(event["rx_bytes"], 4);
            observed = true;
            break;
        }
    }
    assert!(observed);
    let (code, _) = tcp_command(&ready, "receive", json!({"max_bytes":8}));
    assert_eq!(code, 400);
    let (code, _) = tcp_command(&ready, "send", json!({"tx_hex":"AA55"}));
    assert_eq!(code, 202);
    let terminal = wait_terminal(&receiver, ready["run_id"].as_str().unwrap());
    assert_eq!(terminal["ok"], true);
    stop_stream(&mut child, &receiver, &ready);
}

#[test]
fn tcp_live_streaming_uses_single_owner_for_unsolicited_rx_and_send() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        socket.write_all(&[0xab]).unwrap();
        let mut sent = [0u8; 2];
        socket.read_exact(&mut sent).unwrap();
        socket.write_all(&[0xcd]).unwrap();
        let mut last = [0u8; 1];
        loop {
            match socket.read(&mut last) {
                Ok(0) => break,
                Ok(_) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) => {}
                Err(error) => panic!("{error}"),
            }
        }
        sent
    });
    let (mut child, receiver, ready) = spawn_tcp(&[
        "--mode",
        "live",
        "--host",
        "127.0.0.1",
        "--tcp-port",
        &port,
        "--streaming",
    ]);
    let active = next(&receiver);
    assert_eq!(active["event"], "status");
    assert_eq!(active["stream"]["state"], "active");
    assert_eq!(active["transport"], "tcp");
    assert_eq!(active["tcp_settings"]["port"], port.parse::<u16>().unwrap());
    loop {
        let event = next(&receiver);
        if event["event"] == "rx" {
            assert_eq!(event["rx_hex"], "ab");
            break;
        }
    }
    let (code, _) = tcp_command(&ready, "send", json!({"tx_hex":"AA55"}));
    assert_eq!(code, 202);
    let mut saw_terminal = false;
    let mut saw_rx = false;
    for _ in 0..30 {
        let event = next(&receiver);
        if event["event"] == "job_finished" {
            assert_terminal(&event);
            assert_eq!(event["ok"], true);
            saw_terminal = true;
        }
        if event["event"] == "rx" {
            assert_eq!(event["rx_hex"], "cd");
            saw_rx = true;
        }
        if saw_terminal && saw_rx {
            break;
        }
    }
    assert!(saw_terminal && saw_rx);
    stop_stream(&mut child, &receiver, &ready);
    assert_eq!(server.join().unwrap(), [0xaa, 0x55]);
}

#[test]
fn sequence_file_steps_report_summaries_and_missing_file_progress() {
    let first = SendFileFixture::new(&[0x00, 0xff, 0x0d, 0x0a]);
    let second = SendFileFixture::new(&[0x55]);
    let (mut child, receiver, ready) = spawn();
    let run_id = ready["run_id"].as_str().unwrap();
    let url = ready["command_url"].as_str().unwrap();
    let request_body = sequence_request(sequence(json!([
        {"id":"first","type":"send_file","path":first.0},
        {"id":"wait","type":"wait","duration_ms":0},
        {"id":"second","type":"send_file","path":second.0}
    ])));
    let (code, accepted) = request(url, "POST", &request_body.to_string());
    assert_eq!(code, 202);
    assert_eq!(accepted["command"], "run-sequence");
    let success = wait_terminal(&receiver, run_id);
    assert_eq!(success["state"], "succeeded");
    assert_eq!(success["result"]["step_results"][0]["type"], "send_file");
    assert_eq!(success["result"]["step_results"][0]["file_bytes"], 4);
    assert_eq!(success["result"]["step_results"][0]["bytes_written"], 4);
    assert_eq!(success["result"]["step_results"][2]["file_bytes"], 1);
    assert_eq!(success["result"]["transcript"], json!([]));

    let missing = std::env::temp_dir().join(format!(
        "serial-worker-missing-{}.bin",
        uuid::Uuid::new_v4()
    ));
    let failed_request = sequence_request(sequence(json!([
        {"id":"first","type":"send_file","path":first.0},
        {"id":"missing","type":"send_file","path":missing},
        {"id":"later","type":"send_bytes","hex":"aa"}
    ])));
    let (code, _) = request(url, "POST", &failed_request.to_string());
    assert_eq!(code, 202);
    let failed = wait_terminal(&receiver, run_id);
    assert_eq!(failed["state"], "failed");
    assert_eq!(failed["error"]["code"], "sequence_execution_error");
    assert_eq!(failed["step_id"], "missing");
    assert_eq!(
        failed["file_name"],
        missing.file_name().unwrap().to_str().unwrap()
    );
    assert_eq!(failed["bytes_written"], 0);
    assert!(failed.get("file_bytes").is_none());
    assert_eq!(failed["step_results"].as_array().unwrap().len(), 1);
    assert_eq!(failed["step_results"][0]["step_id"], "first");
    assert_eq!(failed["transcript"], json!([]));
    assert!(child.try_wait().unwrap().is_none());
    stop(&mut child, &receiver, &ready, "");
}

fn spawn_raw_worker(extra: &[&str]) -> (Child, BufReader<std::process::ChildStdout>, Value) {
    let mut child = binary()
        .args([
            "worker",
            "--mode",
            "simulate",
            "--baud",
            "115200",
            "--simulation-profile-id",
            "loopback-v1",
            "--control-port",
            "0",
        ])
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    let ready: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(ready["event"], "ready");
    if extra.contains(&"--streaming") {
        line.clear();
        stdout.read_line(&mut line).unwrap();
        let active: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(active["stream"]["state"], "active");
    }
    (child, stdout, ready)
}

fn assert_worker_output_failure_exit(child: &mut Child, ready: &Value) {
    assert_eq!(child.wait().unwrap().code(), Some(3));
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert!(!stderr.contains("panicked"), "{stderr}");
    assert!(stderr.contains("output"), "{stderr}");
    // The control port is released for reuse.
    let url = ready["command_url"].as_str().unwrap();
    let address = url
        .strip_prefix("http://")
        .unwrap()
        .split('/')
        .next()
        .unwrap();
    TcpListener::bind(address).unwrap();
}

#[test]
fn worker_stdout_broken_pipe_exits_without_panic_or_new_job() {
    // Ordinary idle: the next command discovers the broken pipe at
    // job_accepted; the queued job must not start the device operation.
    let (mut child, stdout, ready) = spawn_raw_worker(&[]);
    drop(stdout);
    let (code, response) = request(
        ready["command_url"].as_str().unwrap(),
        "POST",
        &json!({"schema_version": 3, "command": "send", "arguments": {"tx_hex": "AA"}}).to_string(),
    );
    assert_eq!(code, 500, "{response}");
    assert_worker_output_failure_exit(&mut child, &ready);

    // Streaming idle: same controlled cleanup, releasing the runtime.
    let (mut child, stdout, ready) = spawn_raw_worker(&["--streaming"]);
    drop(stdout);
    let (code, _) = request(
        ready["command_url"].as_str().unwrap(),
        "POST",
        &json!({"schema_version": 3, "command": "send", "arguments": {"tx_hex": "AA"}}).to_string(),
    );
    assert_eq!(code, 500);
    assert_worker_output_failure_exit(&mut child, &ready);

    // Stop after the pipe breaks: stop is still acknowledged over HTTP and
    // the worker exits instead of panicking on stop_requested/summary.
    let (mut child, stdout, ready) = spawn_raw_worker(&[]);
    drop(stdout);
    let (code, _) = request(ready["stop_url"].as_str().unwrap(), "POST", "{}");
    assert_eq!(code, 200);
    assert_worker_output_failure_exit(&mut child, &ready);

    // Stdout and stderr share one closed pipe: the diagnostic write also
    // fails, but cleanup still completes with exit 3 instead of a panic.
    #[cfg(unix)]
    {
        use std::os::{fd::OwnedFd, unix::net::UnixStream};
        let (reader, writer) = UnixStream::pair().unwrap();
        let mut child = binary()
            .args([
                "worker",
                "--mode",
                "simulate",
                "--baud",
                "115200",
                "--simulation-profile-id",
                "loopback-v1",
                "--control-port",
                "0",
            ])
            .stdout(Stdio::from(File::from(OwnedFd::from(
                writer.try_clone().unwrap(),
            ))))
            .stderr(Stdio::from(File::from(OwnedFd::from(writer))))
            .spawn()
            .unwrap();
        let mut stdout = BufReader::new(reader);
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        let ready: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(ready["event"], "ready");
        drop(stdout);
        let (code, _) = request(
            ready["command_url"].as_str().unwrap(),
            "POST",
            &json!({"schema_version": 3, "command": "send", "arguments": {"tx_hex": "AA"}})
                .to_string(),
        );
        assert_eq!(code, 500);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert_eq!(status.code(), Some(3));
                break;
            }
            assert!(std::time::Instant::now() < deadline, "worker did not exit");
            thread::sleep(Duration::from_millis(10));
        }
    }
}

#[test]
fn tcp_worker_query_premature_eof_preserves_partial_rx() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut bytes = [0u8; 1];
        socket.read_exact(&mut bytes).unwrap();
        socket.write_all(b"PARTIAL").unwrap();
        bytes
    });
    let (mut child, receiver, ready) = spawn_tcp(&[
        "--mode",
        "live",
        "--host",
        "127.0.0.1",
        "--tcp-port",
        &port,
        "--io-timeout-ms",
        "1000",
        "--control-port",
        "0",
    ]);
    let (code, _) = tcp_command(
        &ready,
        "query",
        json!({"tx_hex": "51", "delimiter_hex": "0D0A", "max_bytes": 16}),
    );
    assert_eq!(code, 202);
    let terminal = wait_terminal(&receiver, ready["run_id"].as_str().unwrap());
    assert_eq!(server.join().unwrap(), [b'Q']);
    assert_eq!(terminal["ok"], false);
    assert_eq!(terminal["error"]["code"], "tcp_error");
    assert!(terminal["error"]["details"].get("reason").is_none());
    assert_eq!(terminal["partial_hex"], "5041525449414c");
    assert_eq!(terminal["partial_bytes"], 7);
    let mut summary = None;
    while let Ok(event) = receiver.recv_timeout(Duration::from_secs(5)) {
        if event["event"] == "summary" {
            summary = Some(event);
        }
    }
    assert_eq!(summary.unwrap()["ok"], false);
    assert_eq!(child.wait().unwrap().code(), Some(3));
}
