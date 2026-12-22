use serde::Serialize;
pub use serial_tool_core::runtime::Mode;
use serial_tool_core::runtime::{Event as CoreEvent, PersistentRuntime, RuntimeError};
use serial_tool_core::{
    Direction, Error, FileTransfer, RunError, RunReport, Sequence, SerialSettings, StepOutcome,
    TcpSettings,
};

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    Connected,
    Data {
        direction: &'static str,
        bytes: Vec<u8>,
    },
    Disconnected,
    ConnectionError {
        message: String,
    },
}

#[derive(Debug, Serialize)]
pub struct StepResultDto {
    pub step_id: String,
    pub kind: &'static str,
    pub bytes_written: Option<u64>,
    pub file_name: Option<String>,
    pub file_bytes: Option<u64>,
    pub requested_duration_ms: Option<u128>,
    pub bytes: Option<Vec<u8>>,
    pub completed_iterations: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct TranscriptDto {
    pub step_id: String,
    pub direction: &'static str,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Serialize)]
pub struct FailedFileDto {
    pub file_name: String,
    pub file_bytes: Option<u64>,
    pub bytes_written: u64,
}

impl From<FileTransfer> for FailedFileDto {
    fn from(progress: FileTransfer) -> Self {
        Self {
            file_name: progress.file_name,
            file_bytes: progress.file_bytes,
            bytes_written: progress.bytes_written,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct RunResult {
    pub status: &'static str,
    pub failing_step_id: Option<String>,
    pub error: Option<String>,
    pub partial_bytes: Option<Vec<u8>>,
    pub failed_file: Option<FailedFileDto>,
    pub step_results: Vec<StepResultDto>,
    pub transcript: Vec<TranscriptDto>,
}

impl RunResult {
    fn from_report(
        report: RunReport,
        failure: Option<(String, Error, Option<FileTransfer>)>,
    ) -> Self {
        let (status, failing_step_id, error, partial_bytes, failed_file) = match failure {
            Some((id, error, progress)) => (
                "failed",
                Some(id),
                Some(error.to_string()),
                error.partial().map(ToOwned::to_owned),
                progress.map(FailedFileDto::from),
            ),
            None => ("success", None, None, None, None),
        };
        Self {
            status,
            failing_step_id,
            error,
            partial_bytes,
            failed_file,
            step_results: report
                .step_results
                .into_iter()
                .map(|result| {
                    let mut dto = StepResultDto {
                        step_id: result.step_id.as_str().to_owned(),
                        kind: "",
                        bytes_written: None,
                        file_name: None,
                        file_bytes: None,
                        requested_duration_ms: None,
                        bytes: None,
                        completed_iterations: None,
                    };
                    match result.outcome {
                        StepOutcome::SendText { bytes_written } => {
                            dto.kind = "send_text";
                            dto.bytes_written = Some(bytes_written as u64);
                        }
                        StepOutcome::SendBytes { bytes_written } => {
                            dto.kind = "send_bytes";
                            dto.bytes_written = Some(bytes_written as u64);
                        }
                        StepOutcome::SendFile {
                            file_name,
                            file_bytes,
                            bytes_written,
                        } => {
                            dto.kind = "send_file";
                            dto.bytes_written = Some(bytes_written);
                            dto.file_name = Some(file_name);
                            dto.file_bytes = Some(file_bytes);
                        }
                        StepOutcome::Wait { requested_duration } => {
                            dto.kind = "wait";
                            dto.requested_duration_ms = Some(requested_duration.as_millis());
                        }
                        StepOutcome::Read { bytes } => {
                            dto.kind = "read";
                            dto.bytes = Some(bytes);
                        }
                        StepOutcome::ReadUntil { bytes } => {
                            dto.kind = "read_until";
                            dto.bytes = Some(bytes);
                        }
                        StepOutcome::Repeat {
                            completed_iterations,
                        } => {
                            dto.kind = "repeat";
                            dto.completed_iterations = Some(completed_iterations);
                        }
                    }
                    dto
                })
                .collect(),
            transcript: report
                .transcript
                .entries
                .into_iter()
                .map(|entry| TranscriptDto {
                    step_id: entry.step_id.as_str().to_owned(),
                    direction: match entry.direction {
                        Direction::Tx => "tx",
                        Direction::Rx => "rx",
                    },
                    bytes: entry.bytes,
                })
                .collect(),
        }
    }
}

fn desktop_event(event: CoreEvent) -> Event {
    match event {
        CoreEvent::Connected => Event::Connected,
        CoreEvent::Disconnected => Event::Disconnected,
        CoreEvent::ConnectionError { message } => Event::ConnectionError { message },
        CoreEvent::Data { direction, bytes } => Event::Data {
            direction: match direction {
                Direction::Tx => "tx",
                Direction::Rx => "rx",
            },
            bytes,
        },
    }
}

#[derive(Default)]
pub struct SessionManager {
    runtime: PersistentRuntime,
    closing: std::sync::atomic::AtomicBool,
    // Serializes connect against close cleanup so a connection cannot be
    // created after the close path has disconnected the previous one.
    connect_gate: std::sync::Mutex<()>,
}

impl SessionManager {
    fn ensure_open(&self) -> Result<(), String> {
        if self.closing.load(std::sync::atomic::Ordering::SeqCst) {
            Err("Application is closing".into())
        } else {
            Ok(())
        }
    }

    /// Claim the one main-window close cleanup; later requests are ignored.
    pub fn begin_close(&self) -> bool {
        !self.closing.swap(true, std::sync::atomic::Ordering::SeqCst)
    }

    /// Disconnect for application exit. Not being connected is success, so
    /// repeated or already-disconnected closes cannot get stuck.
    pub fn disconnect_for_close(&self) -> Result<(), String> {
        self.closing
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let _gate = self
            .connect_gate
            .lock()
            .map_err(|error| error.to_string())?;
        match self.runtime.disconnect() {
            Ok(()) | Err(RuntimeError::Disconnected) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn connect(
        &self,
        mode: Mode,
        settings: SerialSettings,
        events: impl Fn(Event) + Send + 'static,
    ) -> Result<(), String> {
        let _gate = self
            .connect_gate
            .lock()
            .map_err(|error| error.to_string())?;
        self.ensure_open()?;
        self.runtime
            .connect(mode, settings, move |event| events(desktop_event(event)))
            .map_err(|error| error.to_string())
    }

    pub fn connect_tcp(
        &self,
        mode: Mode,
        settings: TcpSettings,
        events: impl Fn(Event) + Send + 'static,
    ) -> Result<(), String> {
        let _gate = self
            .connect_gate
            .lock()
            .map_err(|error| error.to_string())?;
        self.ensure_open()?;
        self.runtime
            .connect_tcp(mode, settings, move |event| events(desktop_event(event)))
            .map_err(|error| error.to_string())
    }

    pub fn send(&self, bytes: Vec<u8>) -> Result<(), String> {
        self.ensure_open()?;
        self.runtime.send(bytes).map_err(|error| error.to_string())
    }

    pub fn start_periodic(
        &self,
        bytes: Vec<u8>,
        interval: std::time::Duration,
    ) -> Result<(), String> {
        self.ensure_open()?;
        self.runtime
            .start_periodic(bytes, interval)
            .map_err(|error| error.to_string())
    }

    pub fn stop_periodic(&self) -> Result<(), String> {
        self.runtime
            .stop_periodic()
            .map_err(|error| error.to_string())
    }

    pub fn run(&self, sequence: Sequence) -> Result<RunResult, String> {
        self.ensure_open()?;
        match self.runtime.run(sequence) {
            Ok(report) => Ok(RunResult::from_report(report, None)),
            Err(RuntimeError::Sequence(error)) => match *error {
                RunError::Execution(failure) => Ok(RunResult::from_report(
                    *failure.report,
                    Some((
                        failure.step_id.as_str().to_owned(),
                        failure.error,
                        failure.file_transfer.map(|progress| *progress),
                    )),
                )),
                RunError::Validation(error) => Err(error.to_string()),
            },
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn disconnect(&self) -> Result<(), String> {
        self.runtime.disconnect().map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_tool_core::{DataBits, FlowControl, Parity, StopBits};
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::mpsc,
        thread,
        time::Duration,
    };

    fn settings() -> SerialSettings {
        SerialSettings {
            port: "simulation".into(),
            baud_rate: 115_200,
            data_bits: DataBits::Eight,
            parity: Parity::None,
            stop_bits: StopBits::One,
            flow_control: FlowControl::None,
            timeout: Duration::from_millis(1000),
        }
    }

    fn connect() -> (SessionManager, mpsc::Receiver<Event>) {
        let manager = SessionManager::default();
        let (sender, events) = mpsc::channel();
        manager
            .connect(Mode::Simulation, settings(), move |event| {
                sender.send(event).unwrap();
            })
            .unwrap();
        assert!(matches!(
            events.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Connected
        ));
        (manager, events)
    }

    fn next_data(events: &mpsc::Receiver<Event>) -> (&'static str, Vec<u8>) {
        match events.recv_timeout(Duration::from_secs(1)).unwrap() {
            Event::Data { direction, bytes } => (direction, bytes),
            other => panic!("expected data event, got {other:?}"),
        }
    }

    fn tcp_settings(host: &str, port: u16) -> TcpSettings {
        TcpSettings {
            host: host.into(),
            port,
            connect_timeout: Duration::from_millis(3000),
            io_timeout: Duration::from_millis(1000),
        }
    }

    #[test]
    fn tcp_simulation_uses_shared_session_and_matches_sequence() {
        let manager = SessionManager::default();
        let (sender, events) = mpsc::channel();
        // Neither valid Host nor Port is required for Simulation.
        manager
            .connect_tcp(Mode::Simulation, tcp_settings("", 0), move |event| {
                sender.send(event).unwrap();
            })
            .unwrap();
        assert!(matches!(
            events.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Connected
        ));
        let sequence = Sequence::from_json_str(
            r#"{
            "sequence_version": 1,
            "transport": {"type":"tcp","settings":{"io_timeout_ms":1000}},
            "steps": [
                {"id":"send","type":"send_bytes","hex":"00ff"},
                {"id":"read","type":"read","max_bytes":2}
            ]
        }"#,
        )
        .unwrap();
        assert_eq!(manager.run(sequence).unwrap().status, "success");
        let mismatch = Sequence::from_json_str(
            r#"{
            "sequence_version": 1,
            "transport": {"type":"tcp","settings":{"io_timeout_ms":2000}},
            "steps": [{"id":"send","type":"send_bytes","hex":"aa"}]
        }"#,
        )
        .unwrap();
        assert!(manager.run(mismatch).is_err());
        manager.send(vec![0x77]).unwrap();
        assert_eq!(next_data(&events), ("tx", vec![0x77]));
        assert_eq!(next_data(&events), ("rx", vec![0x77]));
        manager.disconnect().unwrap();
    }

    #[test]
    fn tcp_live_adapter_sends_and_receives_via_local_socket() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut payload = [0; 3];
            socket.read_exact(&mut payload).unwrap();
            assert_eq!(&payload, b"ABC");
            socket.write_all(&payload).unwrap();
            let mut tail = [0; 1];
            assert_eq!(socket.read(&mut tail).unwrap(), 0);
        });
        let manager = SessionManager::default();
        let (sender, events) = mpsc::channel();
        manager
            .connect_tcp(Mode::Live, tcp_settings("127.0.0.1", port), move |event| {
                sender.send(event).unwrap();
            })
            .unwrap();
        assert!(matches!(
            events.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Connected
        ));
        manager.send(b"ABC".to_vec()).unwrap();
        assert_eq!(next_data(&events), ("tx", b"ABC".to_vec()));
        assert_eq!(next_data(&events), ("rx", b"ABC".to_vec()));
        manager.disconnect().unwrap();
        server.join().unwrap();
    }

    #[test]
    fn simulation_session_send_rx_and_disconnect() {
        let (manager, events) = connect();
        manager.send(b"OK\r\n".to_vec()).unwrap();
        assert_eq!(next_data(&events), ("tx", b"OK\r\n".to_vec()));
        assert_eq!(next_data(&events), ("rx", b"OK\r\n".to_vec()));
        manager.disconnect().unwrap();
        assert!(matches!(
            events.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Disconnected
        ));
        let (sender, reconnect_events) = mpsc::channel();
        manager
            .connect(Mode::Simulation, settings(), move |event| {
                sender.send(event).unwrap();
            })
            .unwrap();
        manager.disconnect().unwrap();
        assert!(matches!(
            reconnect_events
                .recv_timeout(Duration::from_secs(1))
                .unwrap(),
            Event::Connected
        ));
    }

    #[test]
    fn sequence_exclusively_reads_and_monitor_resumes() {
        let (manager, events) = connect();
        let sequence = Sequence::from_json_str(r#"{
            "sequence_version": 1,
            "transport": {"type":"serial","settings":{"baud_rate":115200,"data_bits":8,"parity":"none","stop_bits":1,"flow_control":"none","timeout_ms":1000}},
            "steps": [
                {"id":"send-frame","type":"send_bytes","hex":"0055aaff0d0a"},
                {"id":"read-frame","type":"read_until","delimiter_hex":"0d0a","max_bytes":64}
            ]
        }"#).unwrap();
        let result = manager.run(sequence).unwrap();
        assert_eq!(result.status, "success");
        assert_eq!(result.step_results.len(), 2);
        assert_eq!(result.step_results[0].step_id, "send-frame");
        assert_eq!(result.step_results[0].bytes_written, Some(6));
        assert_eq!(result.step_results[1].step_id, "read-frame");
        assert_eq!(
            result.step_results[1].bytes,
            Some(vec![0, 0x55, 0xaa, 0xff, 0x0d, 0x0a])
        );
        assert_eq!(result.transcript.len(), 2);
        assert_eq!(result.transcript[0].direction, "tx");
        assert_eq!(result.transcript[1].direction, "rx");
        assert_eq!(
            result.transcript[1].bytes,
            vec![0, 0x55, 0xaa, 0xff, 0x0d, 0x0a]
        );
        manager.send(vec![0xaa]).unwrap();
        assert_eq!(next_data(&events), ("tx", vec![0xaa]));
        assert_eq!(next_data(&events), ("rx", vec![0xaa]));
        manager.disconnect().unwrap();
    }

    #[test]
    fn periodic_adapter_preserves_binary_rx_and_busy_errors() {
        let (manager, events) = connect();
        let bytes = vec![0, 255, 128, 13, 10];
        manager
            .start_periodic(bytes.clone(), Duration::from_millis(40))
            .unwrap();
        for _ in 0..2 {
            assert_eq!(next_data(&events), ("tx", bytes.clone()));
            assert_eq!(next_data(&events), ("rx", bytes.clone()));
        }
        assert_eq!(manager.send(vec![1]).unwrap_err(), "Connection busy");
        manager.stop_periodic().unwrap();
        while events.try_recv().is_ok() {}
        manager.send(vec![2]).unwrap();
        assert_eq!(next_data(&events), ("tx", vec![2]));
        assert_eq!(next_data(&events), ("rx", vec![2]));
        manager.disconnect().unwrap();
    }

    #[test]
    fn sequence_raw_file_reports_summary_and_missing_file_without_payload() {
        let (manager, _events) = connect();
        let path = std::env::temp_dir().join(format!(
            "serial-desktop-sequence-{}.bin",
            std::process::id()
        ));
        std::fs::write(&path, [0x00, 0xff, 0x0d, 0x0a]).unwrap();
        let value = serde_json::json!({
            "sequence_version": 1,
            "transport": {"type": "serial", "settings": {
                "baud_rate": 115200, "data_bits": 8, "parity": "none",
                "stop_bits": 1, "flow_control": "none", "timeout_ms": 1000
            }},
            "steps": [{"id":"file","type":"send_file","path":path}]
        });
        let result = manager
            .run(Sequence::from_json_str(&value.to_string()).unwrap())
            .unwrap();
        let serialized = serde_json::to_value(&result).unwrap();
        assert_eq!(result.status, "success");
        assert_eq!(serialized["step_results"][0]["kind"], "send_file");
        assert_eq!(serialized["step_results"][0]["file_bytes"], 4);
        assert_eq!(serialized["step_results"][0]["bytes_written"], 4);
        assert_eq!(serialized["transcript"], serde_json::json!([]));
        std::fs::remove_file(&path).unwrap();

        let failed = manager
            .run(Sequence::from_json_str(&value.to_string()).unwrap())
            .unwrap();
        let serialized = serde_json::to_value(&failed).unwrap();
        assert_eq!(failed.status, "failed");
        assert_eq!(serialized["failing_step_id"], "file");
        assert_eq!(serialized["failed_file"]["bytes_written"], 0);
        assert!(serialized["failed_file"]["file_bytes"].is_null());
        assert_eq!(serialized["transcript"], serde_json::json!([]));
        manager.disconnect().unwrap();
    }

    #[test]
    fn auto_tx_file_repeats_the_snapshot_until_restart() {
        let (manager, events) = connect();
        let path =
            std::env::temp_dir().join(format!("serial-desktop-auto-tx-{}.bin", std::process::id()));
        std::fs::write(&path, [0, 0x41, 0xff, 0x80, 0x0d, 0x0a]).unwrap();
        let bytes = crate::periodic_file_payload(path.to_str().unwrap()).unwrap();
        manager
            .start_periodic(bytes.clone(), Duration::from_millis(40))
            .unwrap();
        for _ in 0..2 {
            assert_eq!(next_data(&events), ("tx", bytes.clone()));
            assert_eq!(next_data(&events), ("rx", bytes.clone()));
        }
        // Rewriting the source mid-run must not change the payload.
        std::fs::write(&path, b"changed").unwrap();
        for _ in 0..2 {
            assert_eq!(next_data(&events), ("tx", bytes.clone()));
            assert_eq!(next_data(&events), ("rx", bytes.clone()));
        }
        manager.stop_periodic().unwrap();
        while events.try_recv().is_ok() {}
        // Restart re-reads the file.
        let bytes = crate::periodic_file_payload(path.to_str().unwrap()).unwrap();
        assert_eq!(bytes, b"changed".to_vec());
        manager
            .start_periodic(bytes.clone(), Duration::from_millis(40))
            .unwrap();
        assert_eq!(next_data(&events), ("tx", bytes));
        manager.stop_periodic().unwrap();
        let _ = std::fs::remove_file(&path);
        manager.disconnect().unwrap();
    }

    #[test]
    fn auto_tx_file_rejects_empty_and_missing_files() {
        let (manager, events) = connect();
        let empty = std::env::temp_dir().join(format!(
            "serial-desktop-auto-tx-empty-{}.bin",
            std::process::id()
        ));
        std::fs::write(&empty, b"").unwrap();
        assert!(
            crate::periodic_file_payload(empty.to_str().unwrap())
                .unwrap_err()
                .contains("must not be empty")
        );
        let _ = std::fs::remove_file(&empty);
        let missing = std::env::temp_dir().join(format!(
            "serial-desktop-auto-tx-missing-{}.bin",
            std::process::id()
        ));
        assert!(crate::periodic_file_payload(missing.to_str().unwrap()).is_err());
        manager.send(vec![1]).unwrap();
        assert_eq!(next_data(&events), ("tx", vec![1]));
        assert_eq!(next_data(&events), ("rx", vec![1]));
        manager.disconnect().unwrap();
    }

    #[test]
    fn failed_sequence_json_retains_partial_bytes_and_completed_transcript() {
        let (manager, _events) = connect();
        let sequence = Sequence::from_json_str(r#"{
            "sequence_version": 1,
            "transport": {"type":"serial","settings":{"baud_rate":115200,"data_bits":8,"parity":"none","stop_bits":1,"flow_control":"none","timeout_ms":1000}},
            "steps": [
                {"id":"send","type":"send_bytes","hex":"00ff80"},
                {"id":"read","type":"read_until","delimiter_hex":"0d0a","max_bytes":64}
            ]
        }"#).unwrap();
        let result = manager.run(sequence).unwrap();
        let json: serde_json::Value =
            serde_json::from_str(&serde_json::to_string_pretty(&result).unwrap()).unwrap();
        assert_eq!(json["status"], "failed");
        assert_eq!(json["failing_step_id"], "read");
        assert!(json["error"].as_str().unwrap().contains("timed out"));
        assert_eq!(json["partial_bytes"], serde_json::json!([0, 255, 128]));
        assert_eq!(json["step_results"].as_array().unwrap().len(), 1);
        assert_eq!(
            json["transcript"][0]["bytes"],
            serde_json::json!([0, 255, 128])
        );
        assert_eq!(json["transcript"].as_array().unwrap().len(), 1);
        manager.disconnect().unwrap();
    }

    #[test]
    fn mismatched_sequence_keeps_connection_usable() {
        let (manager, events) = connect();
        let sequence = Sequence::from_json_str(r#"{
            "sequence_version": 1,
            "transport": {"type":"serial","settings":{"baud_rate":9600,"data_bits":8,"parity":"none","stop_bits":1,"flow_control":"none","timeout_ms":1000}},
            "steps": [{"id":"send-byte","type":"send_bytes","hex":"aa"}]
        }"#).unwrap();
        assert!(manager.run(sequence).unwrap_err().contains("do not match"));
        manager.send(vec![0xbb]).unwrap();
        assert_eq!(next_data(&events), ("tx", vec![0xbb]));
        assert_eq!(next_data(&events), ("rx", vec![0xbb]));
        manager.disconnect().unwrap();
    }

    #[test]
    fn close_cleanup_disconnects_once_and_rejects_new_work() {
        let (manager, events) = connect();
        manager
            .start_periodic(b"OK".to_vec(), Duration::from_millis(40))
            .unwrap();
        assert!(manager.begin_close());
        assert!(!manager.begin_close());
        manager.disconnect_for_close().unwrap();
        // Repeated cleanup after disconnect is not an error.
        manager.disconnect_for_close().unwrap();
        while let Ok(event) = events.try_recv() {
            let _ = event;
        }
        assert!(manager.send(vec![1]).is_err());
        assert!(
            manager
                .start_periodic(vec![1], Duration::from_millis(40))
                .is_err()
        );
        let (sender, _events) = mpsc::channel();
        assert!(
            manager
                .connect(Mode::Simulation, settings(), move |event| {
                    let _ = sender.send(event);
                })
                .is_err()
        );
    }

    #[test]
    fn close_cleanup_without_connection_succeeds() {
        let manager = SessionManager::default();
        assert!(manager.begin_close());
        manager.disconnect_for_close().unwrap();
        manager.disconnect_for_close().unwrap();
    }
}
