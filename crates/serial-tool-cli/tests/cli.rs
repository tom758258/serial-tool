use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    process::{Command, Output},
    thread,
};

use clap::Parser;
use serde_json::Value;

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_serial-tool"))
        .args(args)
        .output()
        .unwrap()
}

fn object(output: &Output) -> Value {
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    assert_eq!(stdout.lines().count(), 1);
    serde_json::from_str(&stdout).unwrap()
}

#[test]
fn one_shot_machine_modes_emit_one_object() {
    for args in [
        vec!["manifest", "--json"],
        vec!["manifest", "--format", "jsonl"],
        vec![
            "send",
            "--port",
            "COM_DOES_NOT_EXIST",
            "--baud",
            "9600",
            "--hex",
            "00 FF",
            "--dry-run",
            "--json",
        ],
        vec![
            "receive",
            "--port",
            "COM_DOES_NOT_EXIST",
            "--baud",
            "9600",
            "--max-bytes",
            "8",
            "--dry-run",
            "--format",
            "jsonl",
        ],
    ] {
        let output = run(&args);
        assert_eq!(output.status.code(), Some(0));
        let value = object(&output);
        assert_eq!(value["schema_version"].as_i64(), Some(2));
        if args[0] == "manifest" {
            assert_eq!(value["event"], "tool_manifest");
            assert_eq!(value["tool_id"], "serial");
            assert!(!value["tool_version"].as_str().unwrap().is_empty());
            assert_eq!(value["worker_protocol"]["compatibility_policy"], "v3-only");
            assert_eq!(
                value["worker_protocol"]["schema_versions"],
                serde_json::json!([3])
            );
            assert_eq!(
                value["execution"],
                serde_json::json!({"model": "multi_job", "context_binding": "startup"})
            );
            assert_eq!(
                value["features"],
                serde_json::json!({
                    "common.async_jobs": {"contract_version": 1},
                    "common.streaming": {"contract_version": 1, "lifecycles": ["run_bound"]}
                })
            );
            assert_eq!(
                value["commands"],
                serde_json::json!({
                    "send": {"kind": "async_job"}, "send-file": {"kind": "async_job"},
                    "receive": {"kind": "async_job"}, "query": {"kind": "async_job"},
                    "run-sequence": {"kind": "async_job"}
                })
            );
        }
    }
}

#[test]
fn validation_and_connection_errors_have_distinct_exit_codes() {
    let validation = run(&[
        "send",
        "--port",
        "COM_DOES_NOT_EXIST",
        "--baud",
        "9600",
        "--hex",
        "0g",
        "--dry-run",
        "--json",
    ]);
    assert_eq!(validation.status.code(), Some(2));
    assert_eq!(object(&validation)["event"], "error");

    let runtime = run(&[
        "send",
        "--port",
        "COM_DOES_NOT_EXIST",
        "--baud",
        "9600",
        "--text",
        "X",
        "--json",
    ]);
    assert_eq!(runtime.status.code(), Some(3));
    assert_eq!(object(&runtime)["exit_code"], 3);
}

#[test]
fn dry_run_send_text_describes_planned_transmission() {
    let output = run(&[
        "send",
        "--port",
        "COM_DOES_NOT_EXIST",
        "--baud",
        "115200",
        "--hex",
        "00 FF",
        "--dry-run",
    ]);
    assert_eq!(output.status.code(), Some(0));
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("Dry run: would send 2 bytes to COM_DOES_NOT_EXIST")
    );
}

#[test]
fn send_file_dry_run_preserves_raw_bytes_and_machine_fields() {
    let path = std::env::temp_dir().join(format!("serial-cli-file-{}.bin", std::process::id()));
    for bytes in [b"\x00\xff\r\n".as_slice(), b"AA 55\r\n".as_slice()] {
        std::fs::write(&path, bytes).unwrap();
        for format in ["json", "jsonl"] {
            let output = run(&[
                "send",
                "--port",
                "COM_DOES_NOT_EXIST",
                "--baud",
                "115200",
                "--file",
                path.to_str().unwrap(),
                "--dry-run",
                "--format",
                format,
            ]);
            assert_eq!(output.status.code(), Some(0), "{output:?}");
            let value = object(&output);
            assert_eq!(value["schema_version"], 2);
            assert_eq!(value["event"], "dry_run");
            assert_eq!(value["command"], "send");
            assert_eq!(value["performs_serial_io"], false);
            assert_eq!(value["tx_bytes"], bytes.len());
            let expected: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
            assert_eq!(value["tx_hex"], expected);
            let mut keys: Vec<_> = value
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            keys.sort_unstable();
            assert_eq!(
                keys,
                [
                    "command",
                    "event",
                    "ok",
                    "performs_serial_io",
                    "port",
                    "schema_version",
                    "serial_settings",
                    "timestamp_utc",
                    "tx_bytes",
                    "tx_hex"
                ]
            );
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn file_input_errors_are_validation_errors_before_port_open() {
    let path = std::env::temp_dir().join(format!("serial-cli-empty-{}.bin", std::process::id()));
    std::fs::write(&path, []).unwrap();
    let missing = path.with_extension("missing");
    for (file, expected) in [
        (path.as_path(), "file input must not be empty"),
        (missing.as_path(), "Cannot read file"),
        (std::env::temp_dir().as_path(), "Cannot read file"),
    ] {
        for dry_run in [false, true] {
            let mut args = vec![
                "send",
                "--port",
                "COM_DOES_NOT_EXIST",
                "--baud",
                "9600",
                "--file",
                file.to_str().unwrap(),
                "--json",
            ];
            if dry_run {
                args.push("--dry-run");
            }
            let output = run(&args);
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            let value = object(&output);
            assert_eq!(value["event"], "error");
            assert_eq!(value["schema_version"], 2);
            assert_eq!(value["exit_code"], 2);
            assert!(
                value["message"].as_str().unwrap().contains(expected),
                "{value}"
            );
        }
        let output = run(&[
            "auto-tx",
            "--mode",
            "simulate",
            "--baud",
            "9600",
            "--simulation-profile-id",
            "loopback-v1",
            "--interval-ms",
            "40",
            "--file",
            file.to_str().unwrap(),
        ]);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8(output.stderr).unwrap().contains(expected));
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn send_sources_are_exclusive_and_query_keeps_text_hex_only() {
    let base = [
        "send",
        "--port",
        "COM_DOES_NOT_EXIST",
        "--baud",
        "9600",
        "--dry-run",
    ];
    for sources in [
        vec![],
        vec!["--text", "X", "--hex", "58"],
        vec!["--text", "X", "--file", "unused"],
        vec!["--hex", "58", "--file", "unused"],
    ] {
        let output = run(&base.iter().copied().chain(sources).collect::<Vec<_>>());
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
    }
    for source in ["--text", "--hex"] {
        let output = run(&[
            "query",
            "--port",
            "COM_DOES_NOT_EXIST",
            "--baud",
            "9600",
            source,
            if source == "--text" { "X" } else { "58" },
            "--until-hex",
            "0D 0A",
            "--dry-run",
            "--json",
        ]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(object(&output)["tx_hex"], "58");
    }
    let output = run(&[
        "query",
        "--port",
        "COM_DOES_NOT_EXIST",
        "--baud",
        "9600",
        "--text",
        "X",
        "--file",
        "unused",
        "--until-text",
        "OK",
        "--dry-run",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("unexpected argument '--file'")
    );
}

#[test]
fn tcp_transport_arguments_dry_run_and_live_socket_operations() {
    let dry = run(&[
        "send",
        "--transport",
        "tcp",
        "--host",
        "invalid.example",
        "--tcp-port",
        "5025",
        "--hex",
        "00 FF",
        "--dry-run",
        "--json",
    ]);
    assert_eq!(dry.status.code(), Some(0), "{dry:?}");
    let value = object(&dry);
    assert_eq!(value["transport"], "tcp");
    assert_eq!(value["tcp_settings"]["host"], "invalid.example");
    assert_eq!(value["performs_tcp_io"], false);
    assert_eq!(value["tx_hex"], "00ff");
    assert_eq!(value["schema_version"], 2);
    for options in [
        vec![
            "--transport",
            "tcp",
            "--host",
            "localhost",
            "--tcp-port",
            "5025",
            "--baud",
            "9600",
        ],
        vec![
            "--transport",
            "serial",
            "--port",
            "COM1",
            "--baud",
            "9600",
            "--host",
            "localhost",
        ],
        vec![
            "--transport",
            "tcp",
            "--host",
            "localhost",
            "--tcp-port",
            "0",
        ],
        vec![
            "--transport",
            "tcp",
            "--host",
            "localhost",
            "--tcp-port",
            "5025",
            "--io-timeout-ms",
            "0",
        ],
        vec!["--transport", "tcp", "--host", "localhost"],
    ] {
        let args = std::iter::once("send")
            .chain(options.iter().copied())
            .chain(["--text", "X", "--dry-run", "--json"])
            .collect::<Vec<_>>();
        let invalid = run(&args);
        assert_eq!(invalid.status.code(), Some(2), "{invalid:?}");
    }

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(3)))
            .unwrap();
        let mut bytes = [0u8; 3];
        socket.read_exact(&mut bytes).unwrap();
        bytes
    });
    let sent = run(&[
        "send",
        "--transport",
        "tcp",
        "--host",
        "127.0.0.1",
        "--tcp-port",
        &port,
        "--hex",
        "00 55 FF",
        "--json",
    ]);
    assert_eq!(sent.status.code(), Some(0), "{sent:?}");
    assert_eq!(server.join().unwrap(), [0, 0x55, 0xff]);
    assert_eq!(object(&sent)["tx_hex"], "0055ff");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.write_all(b"X").unwrap();
    });
    let received = run(&[
        "receive",
        "--transport",
        "tcp",
        "--host",
        "127.0.0.1",
        "--tcp-port",
        &port,
        "--json",
    ]);
    assert_eq!(received.status.code(), Some(0), "{received:?}");
    server.join().unwrap();
    assert_eq!(object(&received)["rx_hex"], "58");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut bytes = [0u8; 2];
        socket.read_exact(&mut bytes).unwrap();
        socket.write_all(b"OK\r\n").unwrap();
        bytes
    });
    let queried = run(&[
        "query",
        "--transport",
        "tcp",
        "--host",
        "127.0.0.1",
        "--tcp-port",
        &port,
        "--hex",
        "AA 55",
        "--until-hex",
        "0D 0A",
        "--json",
    ]);
    assert_eq!(queried.status.code(), Some(0), "{queried:?}");
    assert_eq!(server.join().unwrap(), [0xaa, 0x55]);
    assert_eq!(object(&queried)["rx_hex"], "4f4b0d0a");
}

#[test]
fn user_guide_arguments_are_isolated_from_machine_commands() {
    for args in [
        vec!["serial-tool", "user-guide"],
        vec!["serial-tool", "user-guide", "--lang", "en"],
        vec!["serial-tool", "user-guide", "--lang", "zh-TW"],
    ] {
        assert!(serial_tool_cli::Cli::try_parse_from(args).is_ok());
    }
    for args in [
        vec!["user-guide", "--help"],
        vec!["user-guide", "--lang", "invalid"],
        vec!["user-guide", "--lang", "zh-tw"],
    ] {
        let output = run(&args);
        assert_eq!(
            output.status.code(),
            Some(if args.contains(&"--help") { 0 } else { 2 }),
            "{output:?}"
        );
    }
    let help = run(&["--help"]);
    assert_eq!(help.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&help.stdout).contains("user-guide"));
    let manifest = run(&["manifest", "--json"]);
    assert_eq!(manifest.status.code(), Some(0));
    assert_eq!(object(&manifest)["schema_version"], 2);
    let guide_help = run(&["user-guide", "--help"]);
    assert!(String::from_utf8_lossy(&guide_help.stdout).contains("--lang"));
}

#[test]
fn sequence_run_file_steps_keep_result_small_and_report_missing_files() {
    let folder = std::env::temp_dir();
    let data = folder.join(format!("serial-cli-file-step-{}.bin", std::process::id()));
    let sequence_path = folder.join(format!("serial-cli-file-step-{}.json", std::process::id()));
    fs::write(&data, [0x00, 0xff, 0x0d, 0x0a]).unwrap();
    let mut sequence = serde_json::json!({
        "sequence_version": 1,
        "transport": {"type": "serial", "settings": {
            "baud_rate": 115200, "data_bits": 8, "parity": "none",
            "stop_bits": 1, "flow_control": "none", "timeout_ms": 1000
        }},
        "steps": [
            {"id": "file", "type": "send_file", "path": data},
            {"id": "send", "type": "send_bytes", "hex": "55"}
        ]
    });
    fs::write(&sequence_path, sequence.to_string()).unwrap();
    let file = sequence_path.to_str().unwrap();
    let valid = run(&["sequence", "validate", "--file", file, "--json"]);
    assert!(valid.status.success());
    let output = run(&[
        "sequence",
        "run",
        "--file",
        file,
        "--mode",
        "simulate",
        "--simulation-profile-id",
        "loopback-v1",
        "--json",
    ]);
    assert!(output.status.success());
    let result = object(&output);
    assert_eq!(result["step_results"][0]["type"], "send_file");
    assert_eq!(result["step_results"][0]["file_bytes"], 4);
    assert_eq!(result["step_results"][0]["bytes_written"], 4);
    assert_eq!(
        result["transcript"],
        serde_json::json!([{"step_id":"send","direction":"tx","hex":"55","bytes":1}])
    );
    assert!(!output.stdout.windows(8).any(|w| w == b"00ff0d0a"));

    let text_output = run(&[
        "sequence",
        "run",
        "--file",
        file,
        "--mode",
        "simulate",
        "--simulation-profile-id",
        "loopback-v1",
    ]);
    assert!(text_output.status.success());
    let text = String::from_utf8(text_output.stdout).unwrap();
    assert!(text.contains(data.file_name().unwrap().to_str().unwrap()));
    assert!(text.contains("size 4 bytes"));
    assert!(text.contains("written 4 bytes"));

    let missing = folder.join(format!(
        "serial-cli-file-step-missing-{}.bin",
        std::process::id()
    ));
    sequence["steps"][0]["path"] = missing.to_str().unwrap().into();
    fs::write(&sequence_path, sequence.to_string()).unwrap();
    let valid = run(&["sequence", "validate", "--file", file, "--json"]);
    assert!(valid.status.success());
    let failed = run(&[
        "sequence",
        "run",
        "--file",
        file,
        "--mode",
        "simulate",
        "--simulation-profile-id",
        "loopback-v1",
        "--json",
    ]);
    assert_eq!(failed.status.code(), Some(3));
    let error = object(&failed);
    assert_eq!(error["step_id"], "file");
    assert_eq!(
        error["file_name"],
        missing.file_name().unwrap().to_str().unwrap()
    );
    assert_eq!(error["bytes_written"], 0);
    assert!(error.get("file_bytes").is_none());
    assert_eq!(error["step_results"], serde_json::json!([]));

    let failed_text = run(&[
        "sequence",
        "run",
        "--file",
        file,
        "--mode",
        "simulate",
        "--simulation-profile-id",
        "loopback-v1",
    ]);
    assert_eq!(failed_text.status.code(), Some(3));
    assert!(failed_text.stdout.is_empty());
    let error_text = String::from_utf8(failed_text.stderr).unwrap();
    assert!(error_text.contains("step file failed"));
    assert!(error_text.contains(missing.file_name().unwrap().to_str().unwrap()));
    assert!(error_text.contains("size unknown"));
    assert!(error_text.contains("confirmed written 0 bytes"));

    fs::remove_file(&data).unwrap();
    fs::remove_file(&sequence_path).unwrap();
}

#[test]
fn stdout_broken_pipe_is_controlled_exit_not_panic() {
    use std::process::Stdio;
    let path =
        std::env::temp_dir().join(format!("serial-cli-broken-pipe-{}.bin", std::process::id()));
    std::fs::write(&path, vec![b'A'; 1024 * 1024]).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_serial-tool"))
        .args([
            "send",
            "--port",
            "COM_DOES_NOT_EXIST",
            "--baud",
            "115200",
            "--file",
            path.to_str().unwrap(),
            "--dry-run",
            "--json",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Close the read end while the large result is being written.
    drop(child.stdout.take().unwrap());
    let output = child.wait_with_output().unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Cannot write result to stdout"),
        "{output:?}"
    );
}

#[test]
fn tcp_query_premature_eof_preserves_partial_rx() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut bytes = [0u8; 1];
        socket.read_exact(&mut bytes).unwrap();
        socket.write_all(b"PAR").unwrap();
        socket.write_all(&[0x00, 0xff]).unwrap();
        socket.write_all(b"TIAL").unwrap();
        bytes
    });
    let output = run(&[
        "query",
        "--transport",
        "tcp",
        "--host",
        "127.0.0.1",
        "--tcp-port",
        &port,
        "--text",
        "Q",
        "--until-hex",
        "0D0A",
        "--json",
    ]);
    assert_eq!(server.join().unwrap(), [b'Q']);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let value = object(&output);
    assert_eq!(value["ok"], false);
    assert_eq!(value["partial_hex"], "50415200ff5449414c");
    assert_eq!(value["partial_bytes"], 9);
}
