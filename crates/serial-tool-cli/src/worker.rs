use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use clap::{Args, ValueEnum};
use serde_json::{Map, Value, json};
use serial_tool_core::{
    Direction, Error, RunError, Sequence, SequenceTransport, SerialSession, SimulationTransport,
    StepRunner, Transport,
    runtime::{Event as RuntimeEvent, Mode as RuntimeMode, PersistentRuntime},
};
use uuid::Uuid;

#[cfg(test)]
use crate::settings_json;
#[cfg(test)]
use serial_tool_core::{DataBits, FlowControl, Parity, SerialSettings, StopBits};

use crate::{
    CliError, ConnectionSettings, DeviceTransport, SerialArgs, hex, max_bytes, parse_bytes,
    sequence_result, timestamp,
};

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum WorkerMode {
    Live,
    Simulate,
}

#[derive(Debug, Args)]
pub(crate) struct WorkerArgs {
    #[arg(long, value_enum)]
    mode: WorkerMode,
    #[command(flatten)]
    device: SerialArgs,
    #[arg(long)]
    simulation_profile_id: Option<String>,
    #[arg(long, default_value_t = 0)]
    control_port: u16,
    #[arg(long, default_value_t = false)]
    streaming: bool,
}

#[derive(Clone)]
struct JobIdentity {
    worker_job_id: String,
    command: String,
    job_id: Option<String>,
    state: &'static str,
    timestamp_utc: String,
}

struct State {
    active: Option<JobIdentity>,
    last_job: Option<Value>,
    stopping: bool,
    accepted: u64,
    succeeded: u64,
    failed: u64,
    fatal: Option<String>,
    output_error: Option<String>,
}

struct HttpContext<'a, W: Write> {
    state: &'a Arc<Mutex<State>>,
    sender: &'a mpsc::Sender<Job>,
    output: &'a Mutex<W>,
    run_id: &'a str,
    urls: &'a Value,
    mode: &'a str,
    connection: &'a ConnectionSettings,
    details: &'a Value,
    simulation_profile_id: Option<&'a str>,
    stream: Option<&'a Arc<StreamControl>>,
}

impl State {
    fn new() -> Self {
        Self {
            active: None,
            last_job: None,
            stopping: false,
            accepted: 0,
            succeeded: 0,
            failed: 0,
            fatal: None,
            output_error: None,
        }
    }
}

enum Operation {
    Send(Vec<u8>),
    SendFile(PathBuf),
    Receive(usize),
    ReceiveDelimited(Vec<u8>, usize),
    ReceiveFixed(usize),
    ReceiveIdle(Duration, usize),
    Query(Vec<u8>, Vec<u8>, usize),
    QueryFixed(Vec<u8>, usize),
    QueryIdle(Vec<u8>, Duration, usize),
    RunSequence(Sequence),
}

#[derive(Debug)]
enum WorkerOperationError {
    Serial(Error),
    Sequence(RunError),
    SendFile {
        error: &'static str,
        message: String,
        result: Value,
    },
    Runtime(String),
}

impl From<Error> for WorkerOperationError {
    fn from(error: Error) -> Self {
        Self::Serial(error)
    }
}

struct Job {
    identity: JobIdentity,
    operation: Operation,
}

enum WorkerSession {
    Live(SerialSession<DeviceTransport>, bool),
    Simulate(SerialSession<SimulationTransport>),
}

impl WorkerSession {
    fn run_jobs(
        self,
        receiver: mpsc::Receiver<Job>,
        state: Arc<Mutex<State>>,
        output: Arc<Mutex<io::Stdout>>,
        run_id: String,
    ) {
        match self {
            Self::Live(session, tcp) => run_jobs_tcp(session, receiver, state, output, run_id, tcp),
            Self::Simulate(session) => run_jobs(session, receiver, state, output, run_id),
        }
    }
}

fn execute<T: Transport>(
    session: &mut SerialSession<T>,
    operation: Operation,
    state: &Mutex<State>,
) -> Result<Value, WorkerOperationError> {
    match operation {
        Operation::Send(tx) => {
            session.write_all(&tx)?;
            session.flush()?;
            Ok(json!({ "tx_hex": hex(&tx), "tx_bytes": tx.len() }))
        }
        Operation::SendFile(path) => send_file(session, &path, state),
        Operation::Receive(limit) => {
            let mut rx = vec![0; limit];
            let count = session.read(&mut rx)?;
            rx.truncate(count);
            Ok(json!({ "rx_hex": hex(&rx), "rx_bytes": rx.len() }))
        }
        Operation::ReceiveDelimited(delimiter, limit) => {
            let result = session.read_until(&delimiter, limit);
            let rx = finish_ordinary_read(session, result)?;
            Ok(json!({
                "rx_hex": hex(&rx), "rx_bytes": rx.len(),
                "delimiter_hex": hex(&delimiter),
            }))
        }
        Operation::ReceiveFixed(expected) => {
            let result = session.read_fixed_length(expected);
            let rx = finish_ordinary_read(session, result)?;
            Ok(json!({ "rx_hex": hex(&rx), "rx_bytes": rx.len() }))
        }
        Operation::ReceiveIdle(gap, limit) => {
            let result = session.read_until_idle(gap, limit);
            let rx = finish_ordinary_read(session, result)?;
            Ok(json!({ "rx_hex": hex(&rx), "rx_bytes": rx.len() }))
        }
        Operation::Query(tx, delimiter, limit) => {
            session.write_all(&tx)?;
            session.flush()?;
            let result = session.read_until(&delimiter, limit);
            let rx = finish_ordinary_read(session, result)?;
            Ok(json!({
                "tx_hex": hex(&tx), "tx_bytes": tx.len(),
                "rx_hex": hex(&rx), "rx_bytes": rx.len(),
                "delimiter_hex": hex(&delimiter),
            }))
        }
        Operation::QueryFixed(tx, expected) => {
            session.write_all(&tx)?;
            session.flush()?;
            let result = session.read_fixed_length(expected);
            let rx = finish_ordinary_read(session, result)?;
            Ok(json!({
                "tx_hex": hex(&tx), "tx_bytes": tx.len(),
                "rx_hex": hex(&rx), "rx_bytes": rx.len(),
            }))
        }
        Operation::QueryIdle(tx, gap, limit) => {
            session.write_all(&tx)?;
            session.flush()?;
            let result = session.read_until_idle(gap, limit);
            let rx = finish_ordinary_read(session, result)?;
            Ok(json!({
                "tx_hex": hex(&tx), "tx_bytes": tx.len(),
                "rx_hex": hex(&rx), "rx_bytes": rx.len(),
            }))
        }
        Operation::RunSequence(sequence) => {
            let report = StepRunner::new(session)
                .run(&sequence.steps)
                .map_err(WorkerOperationError::Sequence)?;
            Ok(json!({
                "sequence_version": sequence.sequence_version,
                "step_results": sequence_result::step_results_json(&report),
                "transcript": sequence_result::transcript_json(&report),
            }))
        }
    }
}

/// Ordinary Worker jobs consume reported partial RX without discarding trailing
/// bytes; standalone Core/Sequence retry semantics remain unchanged.
fn finish_ordinary_read<T: Transport>(
    session: &mut SerialSession<T>,
    result: Result<Vec<u8>, Error>,
) -> Result<Vec<u8>, WorkerOperationError> {
    if let Err(error @ (Error::Timeout { .. } | Error::ReadLimitExceeded { .. })) = &result
        && let Some(partial) = error.partial()
    {
        session.consume_reported_rx(partial)?;
    }
    result.map_err(Into::into)
}

fn send_file_failure(
    error: &'static str,
    message: impl ToString,
    result: &Value,
) -> WorkerOperationError {
    WorkerOperationError::SendFile {
        error,
        message: message.to_string(),
        result: result.clone(),
    }
}

fn execute_stream(
    runtime: &PersistentRuntime,
    operation: Operation,
    state: &Mutex<State>,
) -> Result<Value, WorkerOperationError> {
    match operation {
        Operation::Send(tx) => {
            runtime
                .send(tx.clone())
                .map_err(|error| WorkerOperationError::Runtime(error.to_string()))?;
            Ok(json!({ "tx_hex": hex(&tx), "tx_bytes": tx.len() }))
        }
        Operation::SendFile(path) => send_file_stream(runtime, &path, state),
        _ => Err(WorkerOperationError::Runtime(
            "command not available in streaming mode".into(),
        )),
    }
}

fn send_file_stream(
    runtime: &PersistentRuntime,
    path: &Path,
    state: &Mutex<State>,
) -> Result<Value, WorkerOperationError> {
    send_file_with(path, state, |bytes| {
        runtime
            .send(bytes.to_vec())
            .map_err(|error| WorkerOperationError::Runtime(error.to_string()))
    })
}

fn send_file<T: Transport>(
    session: &mut SerialSession<T>,
    path: &Path,
    state: &Mutex<State>,
) -> Result<Value, WorkerOperationError> {
    send_file_with(path, state, |bytes| {
        session
            .write_all(bytes)
            .and_then(|()| session.flush())
            .map_err(WorkerOperationError::Serial)
    })
}

fn send_file_with<F>(
    path: &Path,
    state: &Mutex<State>,
    mut send: F,
) -> Result<Value, WorkerOperationError>
where
    F: FnMut(&[u8]) -> Result<(), WorkerOperationError>,
{
    let mut result = json!({ "bytes_written": 0 });
    if state.lock().unwrap().stopping {
        return Err(send_file_failure(
            "stopped_by_request",
            "send-file stopped by request",
            &result,
        ));
    }
    let mut file =
        File::open(path).map_err(|error| send_file_failure("file_error", error, &result))?;
    let metadata = file
        .metadata()
        .map_err(|error| send_file_failure("file_error", error, &result))?;
    if !metadata.is_file() {
        return Err(send_file_failure(
            "file_error",
            "path must refer to a regular file",
            &result,
        ));
    }
    result["file_bytes"] = json!(metadata.len());
    if metadata.len() == 0 {
        return Err(send_file_failure(
            "file_error",
            "file must not be empty",
            &result,
        ));
    }
    send_file_chunks_with(&mut file, state, result, &mut send)
}

#[cfg(test)]
fn send_file_chunks<T: Transport, R: Read>(
    session: &mut SerialSession<T>,
    file: &mut R,
    state: &Mutex<State>,
    result: Value,
) -> Result<Value, WorkerOperationError> {
    send_file_chunks_with(file, state, result, &mut |bytes| {
        session
            .write_all(bytes)
            .and_then(|()| session.flush())
            .map_err(WorkerOperationError::Serial)
    })
}

fn send_file_chunks_with<R: Read, F: FnMut(&[u8]) -> Result<(), WorkerOperationError>>(
    file: &mut R,
    state: &Mutex<State>,
    mut result: Value,
    send: &mut F,
) -> Result<Value, WorkerOperationError> {
    let mut buffer = [0; 4096];
    let mut bytes_written = 0u64;
    loop {
        // Resolve EOF before stop so a completed final chunk remains successful.
        let count = match file.read(&mut buffer) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            read => read.map_err(|error| send_file_failure("file_error", error, &result))?,
        };
        if count == 0 {
            return if bytes_written == 0 {
                Err(send_file_failure(
                    "file_error",
                    "file must not be empty",
                    &result,
                ))
            } else {
                Ok(result)
            };
        }
        if state.lock().unwrap().stopping {
            return Err(send_file_failure(
                "stopped_by_request",
                "send-file stopped by request",
                &result,
            ));
        }
        send(&buffer[..count]).map_err(|error| match error {
            WorkerOperationError::Serial(error) => {
                send_file_failure("serial_error", error, &result)
            }
            WorkerOperationError::Runtime(message) => {
                send_file_failure("serial_error", message, &result)
            }
            other => other,
        })?;
        bytes_written += count as u64;
        result["bytes_written"] = json!(bytes_written);
    }
}

fn event_json(name: &str, run_id: &str) -> Value {
    json!({ "event": name, "schema_version": 3, "run_id": run_id, "timestamp_utc": timestamp() })
}

fn event(name: &str, run_id: &str) -> Value {
    json!({ "event": name, "schema_version": 3, "run_id": run_id, "timestamp_utc": timestamp() })
}

#[derive(Default)]
struct StreamControl {
    state: Mutex<StreamState>,
    changed: Condvar,
}

#[derive(Default)]
struct StreamState {
    connected: bool,
    active: bool,
    disconnected: bool,
    error: Option<String>,
    output_failed: bool,
}

fn stream_event<W: Write>(
    event: RuntimeEvent,
    control: &StreamControl,
    output: &Mutex<W>,
    run_id: &str,
    worker: &Mutex<State>,
) {
    match event {
        RuntimeEvent::Connected => {
            let mut state = control.state.lock().unwrap();
            state.connected = true;
            control.changed.notify_all();
        }
        RuntimeEvent::Data {
            direction: Direction::Rx,
            bytes,
        } => {
            let mut state = control.state.lock().unwrap();
            while !state.active && !state.disconnected && state.error.is_none() {
                state = control.changed.wait(state).unwrap();
            }
            if state.active && !state.disconnected && state.error.is_none() && !state.output_failed
            {
                drop(state);
                // Another entry point may have already recorded an output
                // failure; do not write RX data to the known-bad pipe.
                if worker.lock().unwrap().output_error.is_some() {
                    let mut current = control.state.lock().unwrap();
                    current.output_failed = true;
                    current
                        .error
                        .get_or_insert_with(|| "RX output failed".to_string());
                    control.changed.notify_all();
                    return;
                }
                let mut data = event_json("rx", run_id);
                data["rx_hex"] = json!(hex(&bytes));
                data["rx_bytes"] = json!(bytes.len());
                if let Err(error) = try_emit(output, &data) {
                    // Record the shared failure before diagnosing it, so
                    // admission, the runner, send-file chunking, status,
                    // and cleanup all observe it immediately even when
                    // stderr is also unavailable.
                    let first = mark_output_failure(&mut worker.lock().unwrap(), &error);
                    let mut current = control.state.lock().unwrap();
                    current.output_failed = true;
                    current
                        .error
                        .get_or_insert_with(|| format!("RX output failed: {error}"));
                    control.changed.notify_all();
                    drop(current);
                    if first {
                        crate::diag!("Worker output unavailable: {error}");
                    }
                }
            }
        }
        RuntimeEvent::Data { .. } => {}
        RuntimeEvent::ConnectionError { message } => {
            let mut state = control.state.lock().unwrap();
            state.error = Some(message);
            control.changed.notify_all();
        }
        RuntimeEvent::Disconnected => {
            let mut state = control.state.lock().unwrap();
            state.disconnected = true;
            control.changed.notify_all();
        }
    }
}

fn await_connected(control: &StreamControl) -> Result<(), String> {
    let state = control.state.lock().unwrap();
    let (state, _) = control
        .changed
        .wait_timeout_while(state, Duration::from_secs(5), |value| {
            !value.connected && !value.disconnected && value.error.is_none()
        })
        .unwrap();
    if let Some(error) = &state.error {
        Err(error.clone())
    } else if !state.connected || state.disconnected {
        Err("Serial RX owner did not become ready".into())
    } else {
        Ok(())
    }
}

fn cancel_pending_stream(control: &StreamControl) {
    let mut current = control.state.lock().unwrap();
    current.disconnected = true;
    control.changed.notify_all();
}

fn abort_stream_start(runtime: &PersistentRuntime, control: &StreamControl) {
    cancel_pending_stream(control);
    let _ = runtime.disconnect();
}

fn stream_status(run_id: &str, stream_state: &str, worker: &State, error: Option<&str>) -> Value {
    let mut value = event_json("status", run_id);
    value["worker_state"] = json!(if error.is_some() {
        "failed"
    } else if worker.stopping {
        "stopping"
    } else {
        "running"
    });
    value["fatal_error"] = error.map_or(Value::Null, |message| {
        common_error("worker", "runtime_error", message)
    });
    value["active_job"] = json!(worker.active.as_ref().map(identity_json));
    value["last_job"] = worker.last_job.clone().unwrap_or(Value::Null);
    value["stream"] = json!({ "lifecycle": "run_bound", "state": stream_state });
    value
}

fn with_details(mut value: Value, details: &Value) -> Value {
    for (key, item) in details.as_object().unwrap() {
        value[key] = item.clone();
    }
    value
}

fn stream_features() -> Value {
    json!({
        "common.async_jobs": { "contract_version": 1 },
        "common.streaming": { "contract_version": 1, "lifecycles": ["run_bound"] }
    })
}

fn features() -> Value {
    json!({ "common.async_jobs": { "contract_version": 1 } })
}

fn common_error(category: &str, code: &str, message: &str) -> Value {
    json!({ "category": category, "code": code, "message": message, "details": {} })
}

fn try_emit<W: Write>(output: &Mutex<W>, value: &Value) -> io::Result<()> {
    let mut stdout = output.lock().expect("stdout lock poisoned");
    crate::write_output_line(&mut *stdout, value.to_string())
}

/// Record a stdout failure as fatal and stop accepting new work. Returns
/// true only for the first failure, which is the only one diagnosed on
/// stderr; later writes to the broken pipe are not retried as a reporting
/// channel. Callers must record before diagnosing, and diagnostics use
/// `crate::diag!` so a failing stderr cannot panic or lose this state.
fn mark_output_failure(state: &mut State, error: &io::Error) -> bool {
    state.stopping = true;
    let message = format!("Worker output unavailable: {error}");
    let first = state.output_error.is_none();
    state.output_error.get_or_insert_with(|| message.clone());
    state.fatal.get_or_insert(message);
    first
}

fn fatal_stream<W: Write>(output: &Mutex<W>, run_id: &str, message: &str, state: &State) -> i32 {
    // Stdout is already known to be unavailable and the failure was
    // diagnosed on stderr when it was first detected; do not write the
    // error or summary to the broken pipe again. A fatal error with
    // stdout still available (for example a TCP fatal) is delivered
    // normally below.
    if state.output_error.is_some() {
        return 3;
    }
    let mut error = event("error", run_id);
    error["ok"] = json!(false);
    error["exit_code"] = json!(3);
    error["message"] = json!(message);
    error["scope"] = json!("worker");
    error["fatal"] = json!(true);
    error["error"] = common_error("worker", "runtime_error", message);
    if let Err(write_error) = try_emit(output, &error) {
        crate::diag!("Worker output unavailable: {write_error}; cause: {message}");
        return 3;
    }
    let mut terminal = summary(run_id, state, false);
    terminal["fatal_error"] = error["error"].clone();
    if let Err(write_error) = try_emit(output, &terminal) {
        crate::diag!("Worker summary output unavailable: {write_error}; cause: {message}");
    }
    3
}

fn fatal(output: &Mutex<io::Stdout>, run_id: &str, message: &str, state: &State) -> i32 {
    fatal_stream(output, run_id, message, state)
}

fn summary(run_id: &str, state: &State, ok: bool) -> Value {
    let mut value = event("summary", run_id);
    value["ok"] = json!(ok);
    value["exit_code"] = json!(if ok { 0 } else { 3 });
    value["accepted"] = json!(state.accepted);
    value["succeeded"] = json!(state.succeeded);
    value["failed"] = json!(state.failed);
    value["fatal_error"] = Value::Null;
    value
}

impl WorkerArgs {
    fn settings(&self) -> Result<ConnectionSettings, CliError> {
        match self.mode {
            WorkerMode::Live if self.simulation_profile_id.is_some() => {
                return Err(CliError::Input("live forbids --simulation-profile-id"));
            }
            WorkerMode::Simulate
                if !matches!(
                    self.simulation_profile_id.as_deref(),
                    Some("loopback-v1" | "periodic-rx-v1")
                ) || (self.simulation_profile_id.as_deref() == Some("periodic-rx-v1")
                    && !self.streaming) =>
            {
                return Err(CliError::Input(
                    "simulate requires loopback-v1 (or periodic-rx-v1 with --streaming)",
                ));
            }
            _ => {}
        }
        self.device
            .settings(matches!(self.mode, WorkerMode::Simulate))
    }

    pub(crate) fn run(self) -> i32 {
        let output = Arc::new(Mutex::new(io::stdout()));
        let run_id = Uuid::new_v4().to_string();
        let settings = match self.settings() {
            Ok(settings) => settings,
            Err(error) => {
                let mut value = event("error", &run_id);
                value["ok"] = json!(false);
                value["exit_code"] = json!(2);
                value["message"] = json!(error.to_string());
                value["scope"] = json!("request");
                value["fatal"] = json!(false);
                value["error"] = common_error("validation", "validation_error", &error.to_string());
                if let Err(write_error) = try_emit(&output, &value) {
                    crate::diag!("Worker output unavailable: {write_error}; cause: {}", error);
                }
                return 2;
            }
        };
        // Shared worker state exists before streaming starts so the RX
        // owner records output failures where admission, the runner,
        // send-file chunking, status, and cleanup can all observe them.
        let state = Arc::new(Mutex::new(State::new()));
        let mut streaming_runtime = None;
        let session = if self.streaming {
            let runtime = Arc::new(PersistentRuntime::default());
            let control = Arc::new(StreamControl::default());
            let events_control = Arc::clone(&control);
            let events_output = Arc::clone(&output);
            let events_run_id = run_id.clone();
            let events_state = Arc::clone(&state);
            let mode = match self.mode {
                WorkerMode::Live => RuntimeMode::Live,
                WorkerMode::Simulate => RuntimeMode::Simulation,
            };
            let on_event = move |event| {
                stream_event(
                    event,
                    &events_control,
                    &events_output,
                    &events_run_id,
                    &events_state,
                );
            };
            let periodic = self.simulation_profile_id.as_deref() == Some("periodic-rx-v1");
            let connected = match &settings {
                ConnectionSettings::Serial(serial) if periodic => runtime.connect_simulation(
                    serial.clone(),
                    SimulationTransport::periodic_rx(),
                    on_event,
                ),
                ConnectionSettings::Serial(serial) => {
                    runtime.connect(mode, serial.clone(), on_event)
                }
                ConnectionSettings::Tcp(tcp) if periodic => runtime.connect_tcp_simulation(
                    tcp.clone(),
                    SimulationTransport::periodic_rx(),
                    on_event,
                ),
                ConnectionSettings::Tcp(tcp) => runtime.connect_tcp(mode, tcp.clone(), on_event),
            };
            if let Err(error) = connected {
                return fatal(&output, &run_id, &error.to_string(), &State::new());
            }
            if let Err(error) = await_connected(&control) {
                abort_stream_start(&runtime, &control);
                return fatal(&output, &run_id, &error, &State::new());
            }
            streaming_runtime = Some((runtime, control));
            None
        } else {
            Some(match self.mode {
                WorkerMode::Live => match settings.open() {
                    Ok(transport) => WorkerSession::Live(
                        SerialSession::new(transport),
                        matches!(settings, ConnectionSettings::Tcp(_)),
                    ),
                    Err(error) => {
                        return fatal(&output, &run_id, &error.to_string(), &State::new());
                    }
                },
                WorkerMode::Simulate => {
                    WorkerSession::Simulate(SerialSession::new(SimulationTransport::loopback()))
                }
            })
        };
        let listener = match TcpListener::bind(("127.0.0.1", self.control_port)) {
            Ok(listener) => listener,
            Err(error) => {
                if let Some((runtime, control)) = &streaming_runtime {
                    abort_stream_start(runtime, control);
                }
                return fatal(
                    &output,
                    &run_id,
                    &format!("HTTP bind failed: {error}"),
                    &State::new(),
                );
            }
        };
        let port = listener
            .local_addr()
            .expect("bound listener has address")
            .port();
        let base = format!("http://127.0.0.1:{port}");
        let urls = json!({
            "status_url": format!("{base}/status"),
            "command_url": format!("{base}/command"),
            "stop_url": format!("{base}/stop"),
        });
        let mut details = settings.output(matches!(self.mode, WorkerMode::Simulate));
        if let Some(profile) = self.simulation_profile_id.as_deref() {
            details["simulation_profile_id"] = json!(profile);
        }
        let mode = match self.mode {
            WorkerMode::Live => "live",
            WorkerMode::Simulate => "simulate",
        };
        let (sender, receiver) = mpsc::channel::<Job>();
        let runner_state = Arc::clone(&state);
        let runner_output = Arc::clone(&output);
        let runner_id = run_id.clone();
        let streaming_tcp = matches!(settings, ConnectionSettings::Tcp(_));
        let runner = if let Some((runtime, _)) = &streaming_runtime {
            let runtime = Arc::clone(runtime);
            thread::spawn(move || {
                run_stream_jobs(
                    runtime,
                    receiver,
                    runner_state,
                    runner_output,
                    runner_id,
                    streaming_tcp,
                )
            })
        } else {
            thread::spawn(move || {
                session
                    .unwrap()
                    .run_jobs(receiver, runner_state, runner_output, runner_id)
            })
        };
        if let Err(error) = listener.set_nonblocking(true) {
            if let Some((_, control)) = &streaming_runtime {
                cancel_pending_stream(control);
            }
            drop(sender);
            let _ = runner.join();
            if let Some((runtime, _)) = &streaming_runtime {
                let _ = runtime.disconnect();
            }
            return fatal(
                &output,
                &run_id,
                &format!("HTTP control failure: {error}"),
                &state.lock().unwrap(),
            );
        }
        let mut ready = event("ready", &run_id);
        ready["service"] = json!("serial-tool");
        ready["mode"] = json!(mode);
        ready["features"] = if self.streaming {
            stream_features()
        } else {
            features()
        };
        if self.streaming {
            ready["stream"] = json!({ "lifecycle": "run_bound" });
        }
        for (key, value) in urls.as_object().unwrap() {
            ready[key] = value.clone();
        }
        for (key, item) in details.as_object().unwrap() {
            ready[key] = item.clone();
        }
        if let Some(profile) = self.simulation_profile_id.as_deref() {
            ready["simulation_profile_id"] = json!(profile);
        }
        if self.streaming {
            if let Err(error) = try_emit(&output, &ready) {
                let first = mark_output_failure(&mut state.lock().unwrap(), &error);
                if let Some((runtime, control)) = &streaming_runtime {
                    cancel_pending_stream(control);
                    drop(sender);
                    let _ = runner.join();
                    let _ = runtime.disconnect();
                }
                if first {
                    crate::diag!("Serial Worker ready output failed: {error}");
                }
                return 3;
            }
        } else if let Err(error) = try_emit(&output, &ready) {
            let first = mark_output_failure(&mut state.lock().unwrap(), &error);
            drop(sender);
            let _ = runner.join();
            if first {
                crate::diag!("Serial Worker ready output failed: {error}");
            }
            return 3;
        }
        if let Some((runtime, control)) = &streaming_runtime {
            let active = {
                let current = state.lock().unwrap();
                with_details(stream_status(&run_id, "active", &current, None), &details)
            };
            let mut current = control.state.lock().unwrap();
            if current.error.is_some() || current.disconnected {
                let message = current
                    .error
                    .clone()
                    .unwrap_or_else(|| "Serial RX owner disconnected during startup".into());
                let output_failed = current.output_failed;
                current.disconnected = true;
                control.changed.notify_all();
                drop(current);
                drop(sender);
                let _ = runner.join();
                let _ = runtime.disconnect();
                let mut worker = state.lock().unwrap();
                if output_failed {
                    worker.output_error.get_or_insert_with(|| message.clone());
                } else {
                    let ended = with_details(
                        stream_status(&run_id, "ended", &worker, Some(&message)),
                        &details,
                    );
                    if worker.output_error.is_none()
                        && let Err(error) = try_emit(&output, &ended)
                        && mark_output_failure(&mut worker, &error)
                    {
                        crate::diag!("Worker output unavailable: {error}");
                    }
                }
                return fatal_stream(&output, &run_id, &message, &worker);
            }
            if let Err(error) = try_emit(&output, &active) {
                current.disconnected = true;
                control.changed.notify_all();
                drop(current);
                let first = mark_output_failure(&mut state.lock().unwrap(), &error);
                drop(sender);
                let _ = runner.join();
                let _ = runtime.disconnect();
                if first {
                    crate::diag!("Serial Worker active status output failed: {error}");
                }
                return 3;
            }
            current.active = true;
            control.changed.notify_all();
        }
        let context = HttpContext {
            state: &state,
            sender: &sender,
            output: &output,
            run_id: &run_id,
            urls: &urls,
            mode,
            connection: &settings,
            details: &details,
            simulation_profile_id: self.simulation_profile_id.as_deref(),
            stream: streaming_runtime.as_ref().map(|(_, control)| control),
        };
        let mut control_error = None;
        let mut shutdown_after = None;
        loop {
            if let Some((_, control)) = &streaming_runtime {
                let current = control.state.lock().unwrap();
                if current.disconnected || current.error.is_some() {
                    control_error = Some(
                        current
                            .error
                            .clone()
                            .unwrap_or_else(|| "Serial RX owner disconnected unexpectedly".into()),
                    );
                    break;
                }
            }
            if let Some(error) = state.lock().unwrap().fatal.clone() {
                control_error = Some(error);
                break;
            }
            if runner.is_finished() && !state.lock().unwrap().stopping {
                control_error = Some("runner stopped unexpectedly".to_string());
                break;
            }
            match listener.accept() {
                Ok((mut stream, _)) => {
                    if let Err(error) = handle_http(&mut stream, &context) {
                        crate::diag!("HTTP request failed: {error}");
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => {
                    control_error = Some(format!("HTTP control failure: {error}"));
                    break;
                }
            }
            let current = state.lock().unwrap();
            if current.stopping && current.active.is_none() {
                let deadline = shutdown_after
                    .get_or_insert_with(|| Instant::now() + Duration::from_millis(200));
                if Instant::now() >= *deadline {
                    break;
                }
            }
            drop(current);
            thread::sleep(Duration::from_millis(10));
        }
        drop(sender);
        if runner.join().is_err() {
            control_error = Some("runner internal failure".into());
        }
        if let Some((runtime, control)) = &streaming_runtime {
            // Once stdout is known to be unavailable, stop RX events from
            // writing to it again during cleanup, and skip the ended
            // status below instead of retrying the broken pipe.
            let output_known_failed = state.lock().unwrap().output_error.is_some()
                || control.state.lock().unwrap().output_failed;
            if output_known_failed {
                let mut current = control.state.lock().unwrap();
                current.disconnected = true;
                control.changed.notify_all();
            }
            if let Err(error) = runtime.disconnect() {
                control_error.get_or_insert_with(|| error.to_string());
            }
            let mut current = control.state.lock().unwrap();
            if let Some(error) = &current.error {
                control_error.get_or_insert_with(|| error.clone());
            }
            let stream_output_failed = current.output_failed;
            current.active = false;
            control.changed.notify_all();
            drop(current);
            if stream_output_failed {
                let mut worker = state.lock().unwrap();
                if let Some(message) = &control_error {
                    worker.output_error.get_or_insert_with(|| message.clone());
                }
            }
            // Recheck after disconnect: an RX output failure during
            // cleanup must not be retried by the ended status.
            if !output_known_failed && state.lock().unwrap().output_error.is_none() {
                let ended = {
                    let worker = state.lock().unwrap();
                    with_details(
                        stream_status(&run_id, "ended", &worker, control_error.as_deref()),
                        &details,
                    )
                };
                if let Err(error) = try_emit(&output, &ended) {
                    let first = mark_output_failure(&mut state.lock().unwrap(), &error);
                    control_error
                        .get_or_insert_with(|| format!("Stream end output failed: {error}"));
                    if first {
                        crate::diag!("Worker output unavailable: {error}");
                    }
                }
            }
        }
        let current = state.lock().unwrap();
        if let Some(message) = control_error {
            if self.streaming {
                fatal_stream(&output, &run_id, &message, &current)
            } else {
                fatal(&output, &run_id, &message, &current)
            }
        } else if current.output_error.is_some() {
            3
        } else if let Err(error) = try_emit(&output, &summary(&run_id, &current, true)) {
            crate::diag!("Worker summary output unavailable: {error}");
            3
        } else {
            0
        }
    }
}

fn run_jobs<T: Transport, W: Write>(
    session: SerialSession<T>,
    receiver: mpsc::Receiver<Job>,
    state: Arc<Mutex<State>>,
    output: Arc<Mutex<W>>,
    run_id: String,
) {
    run_jobs_tcp(session, receiver, state, output, run_id, false);
}

fn run_jobs_tcp<T: Transport, W: Write>(
    mut session: SerialSession<T>,
    receiver: mpsc::Receiver<Job>,
    state: Arc<Mutex<State>>,
    output: Arc<Mutex<W>>,
    run_id: String,
    tcp: bool,
) {
    run_jobs_with(receiver, state, output, run_id, tcp, |operation, state| {
        execute(&mut session, operation, state)
    });
}

fn run_stream_jobs<W: Write>(
    runtime: Arc<PersistentRuntime>,
    receiver: mpsc::Receiver<Job>,
    state: Arc<Mutex<State>>,
    output: Arc<Mutex<W>>,
    run_id: String,
    tcp: bool,
) {
    run_jobs_with(receiver, state, output, run_id, tcp, |operation, state| {
        execute_stream(&runtime, operation, state)
    });
}

fn run_jobs_with<W: Write>(
    receiver: mpsc::Receiver<Job>,
    state: Arc<Mutex<State>>,
    output: Arc<Mutex<W>>,
    run_id: String,
    tcp: bool,
    mut execute_job: impl FnMut(Operation, &Mutex<State>) -> Result<Value, WorkerOperationError>,
) {
    for job in receiver {
        let mut started = job_event("job_started", &run_id, &job.identity);
        started["status"] = json!("running");
        {
            let mut current = state.lock().unwrap();
            if let Some(active) = current.active.as_mut() {
                active.state = "running";
                active.timestamp_utc = started["timestamp_utc"].as_str().unwrap().to_owned();
            }
        }
        // If stdout is already known to be unavailable, or job_started
        // cannot be delivered, do not start the device operation.
        let output_failure = {
            let current = state.lock().unwrap();
            current.output_error.clone()
        };
        let result = if let Some(message) = output_failure {
            Err(WorkerOperationError::Runtime(message))
        } else if let Err(error) = try_emit(&output, &started) {
            let mut current = state.lock().unwrap();
            let first = mark_output_failure(&mut current, &error);
            let message = current.output_error.clone().unwrap();
            drop(current);
            if first {
                crate::diag!("Worker output unavailable: {error}");
            }
            Err(WorkerOperationError::Runtime(message))
        } else {
            execute_job(job.operation, &state)
        };
        let mut terminal = job_event("job_finished", &run_id, &job.identity);
        terminal["result"] = Value::Null;
        terminal["error"] = Value::Null;
        match result {
            Ok(value) => {
                terminal["state"] = json!("succeeded");
                terminal["ok"] = json!(true);
                terminal["result"] = value;
            }
            Err(error) => {
                let fatal_tcp = tcp && is_fatal_tcp_error(&error);
                terminal["state"] = json!("failed");
                terminal["ok"] = json!(false);
                terminal["exit_code"] = json!(3);
                match error {
                    WorkerOperationError::Serial(error) => {
                        terminal["error"] = common_error(
                            "execution",
                            if tcp { "tcp_error" } else { "serial_error" },
                            &error.to_string(),
                        );
                        terminal["message"] = json!(error.to_string());
                        if matches!(&error, Error::Timeout { .. }) {
                            terminal["error"]["details"]["reason"] = json!("read_timeout");
                        }
                        if let Some(partial) = error.partial() {
                            terminal["partial_hex"] = json!(hex(partial));
                            terminal["partial_bytes"] = json!(partial.len());
                        }
                    }
                    WorkerOperationError::SendFile {
                        error,
                        message,
                        result,
                    } => {
                        terminal["error"] = common_error(
                            "execution",
                            if tcp && error == "serial_error" {
                                "tcp_error"
                            } else {
                                error
                            },
                            &message,
                        );
                        terminal["message"] = json!(message);
                        terminal["result"] = result;
                    }
                    WorkerOperationError::Runtime(message) => {
                        terminal["error"] = common_error(
                            "execution",
                            if tcp { "tcp_error" } else { "serial_error" },
                            &message,
                        );
                        terminal["message"] = json!(message);
                    }
                    WorkerOperationError::Sequence(error) => {
                        terminal["error"] = common_error(
                            "execution",
                            "sequence_execution_error",
                            &error.to_string(),
                        );
                        terminal["message"] = json!(error.to_string());
                        if let RunError::Execution(failure) = error {
                            terminal["step_id"] = json!(failure.step_id.as_str());
                            terminal["step_results"] =
                                sequence_result::step_results_json(&failure.report);
                            terminal["transcript"] =
                                sequence_result::transcript_json(&failure.report);
                            if let Some(progress) = &failure.file_transfer {
                                terminal["file_name"] = json!(progress.file_name);
                                terminal["bytes_written"] = json!(progress.bytes_written);
                                if let Some(file_bytes) = progress.file_bytes {
                                    terminal["file_bytes"] = json!(file_bytes);
                                }
                            }
                            if let Some(partial) = failure.error.partial() {
                                terminal["partial_hex"] = json!(hex(partial));
                                terminal["partial_bytes"] = json!(partial.len());
                            }
                        }
                    }
                }
                if fatal_tcp {
                    state.lock().unwrap().fatal = terminal["message"].as_str().map(str::to_owned);
                }
            }
        }
        {
            let mut current = state.lock().unwrap();
            if terminal["ok"] == true {
                current.succeeded += 1;
            } else {
                current.failed += 1;
            }
            current.last_job = Some(terminal.clone());
            if current.output_error.is_none()
                && let Err(error) = try_emit(&output, &terminal)
                && mark_output_failure(&mut current, &error)
            {
                crate::diag!("Worker output unavailable: {error}");
            }
            current.active = None;
            if current.fatal.is_some() {
                break;
            }
        }
    }
}

fn is_fatal_tcp_error(error: &WorkerOperationError) -> bool {
    fn fatal(error: &Error) -> bool {
        matches!(
            error,
            Error::ReadFailed(_)
                | Error::ReadFailedWithPartial { .. }
                | Error::WriteFailed(_)
                | Error::FlushFailed(_)
        )
    }
    match error {
        WorkerOperationError::Serial(error) => fatal(error),
        WorkerOperationError::Sequence(RunError::Execution(failure)) => fatal(&failure.error),
        WorkerOperationError::SendFile { error, .. } => *error == "serial_error",
        _ => false,
    }
}

fn job_event(name: &str, run_id: &str, identity: &JobIdentity) -> Value {
    let mut value = event(name, run_id);
    value["worker_job_id"] = json!(identity.worker_job_id);
    value["command"] = json!(identity.command);
    value["job_id"] = json!(identity.job_id);
    value
}

fn handle_http<W: Write>(stream: &mut TcpStream, context: &HttpContext<'_, W>) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    let HttpContext {
        state,
        sender,
        output,
        run_id,
        urls,
        mode,
        connection,
        details,
        simulation_profile_id,
        stream: streaming,
    } = context;
    let (method, path, body) = match read_request(stream) {
        Ok(request) => request,
        Err(error) => {
            write_response(
                stream,
                400,
                &validation(run_id, None, None, &error.to_string()),
            )?;
            return Ok(());
        }
    };
    match (method.as_str(), path.as_str()) {
        ("GET", "/status") => {
            let current = state.lock().unwrap();
            let mut value = json!({
                "schema_version": 3, "service": "serial-tool", "run_id": run_id,
                "status": if current.stopping || current.fatal.is_some() { "stopping" } else if current.active.is_some() { "busy" } else { "ready" },
                "worker_state": if current.fatal.is_some() { "failed" } else if current.stopping { "stopping" } else { "running" },
                "features": features(),
                "mode": mode, "active_job": current.active.as_ref().map(identity_json),
                "last_job": current.last_job, "fatal_error": current.fatal.as_deref().map(|message| common_error("worker", "runtime_error", message)),
                "timestamp_utc": timestamp(),
            });
            for (key, item) in urls.as_object().unwrap() {
                value[key] = item.clone();
            }
            for (key, item) in details.as_object().unwrap() {
                value[key] = item.clone();
            }
            if let Some(profile) = simulation_profile_id {
                value["simulation_profile_id"] = json!(profile);
            }
            if let Some(streaming) = streaming {
                let current = streaming.state.lock().unwrap();
                let state = if current.disconnected {
                    "ended"
                } else if current.active {
                    "active"
                } else {
                    "waiting"
                };
                value["features"] = stream_features();
                value["stream"] = json!({ "lifecycle": "run_bound", "state": state });
                if let Some(message) = current.error.as_deref().or_else(|| {
                    current
                        .disconnected
                        .then_some("Serial RX owner disconnected unexpectedly")
                }) {
                    value["worker_state"] = json!("failed");
                    value["fatal_error"] = common_error("worker", "runtime_error", message);
                }
            }
            write_response(stream, 200, &value)
        }
        ("POST", "/command") => {
            let (identity, operation) = match parse_command(&body, connection, run_id) {
                Ok(parsed) => parsed,
                Err(value) => return write_response(stream, 400, &value),
            };
            if streaming.is_some()
                && !matches!(&operation, Operation::Send(_) | Operation::SendFile(_))
            {
                return write_response(
                    stream,
                    400,
                    &validation(
                        run_id,
                        Some(&identity.command),
                        identity.job_id.as_deref(),
                        "command is not available in streaming mode",
                    ),
                );
            }
            let mut current = state.lock().unwrap();
            let reason = if current.stopping || current.fatal.is_some() {
                Some("stopping")
            } else if current.active.is_some() {
                Some("busy")
            } else {
                None
            };
            if let Some(reason) = reason {
                return write_response(
                    stream,
                    409,
                    &json!({
                        "schema_version": 3, "run_id": run_id, "status": "rejected",
                        "command": identity.command, "job_id": identity.job_id,
                        "kind": "async_job", "worker_job_id": null, "reason": reason,
                        "error": common_error("admission", reason, reason),
                    }),
                );
            }
            current.accepted += 1;
            let identity = JobIdentity {
                worker_job_id: format!("job-{}", current.accepted),
                timestamp_utc: timestamp(),
                ..identity
            };
            current.active = Some(identity.clone());
            let response = json!({
                "schema_version": 3, "run_id": run_id, "status": "accepted",
                "command": identity.command, "job_id": identity.job_id,
                "kind": "async_job", "worker_job_id": identity.worker_job_id, "error": null,
            });
            let mut accepted = job_event("job_accepted", run_id, &identity);
            accepted["status"] = json!("accepted");
            // Queue first, then deliver job_accepted, holding the State
            // lock throughout: an unavailable runner must not produce a
            // job_accepted event with no terminal event, and the runner
            // cannot start the job until this lock is released. If the
            // delivery fails, the output failure is marked before
            // unlocking, so the runner skips the device operation (no TX)
            // and synthesizes the failed terminal count instead of
            // writing to the broken pipe.
            if sender
                .send(Job {
                    identity,
                    operation,
                })
                .is_err()
            {
                current.active = None;
                current.accepted -= 1;
                current.stopping = true;
                current
                    .fatal
                    .get_or_insert_with(|| "runner unavailable".to_string());
                return write_response(
                    stream,
                    500,
                    &json!({
                        "schema_version": 3, "run_id": run_id, "status": "error",
                        "command": response["command"], "job_id": response["job_id"],
                        "kind": "async_job", "worker_job_id": null,
                        "error": common_error("worker", "runtime_error", "runner unavailable"),
                    }),
                );
            }
            if let Err(error) = try_emit(output, &accepted) {
                if mark_output_failure(&mut current, &error) {
                    crate::diag!("Worker output unavailable: {error}");
                }
                return write_response(
                    stream,
                    500,
                    &json!({
                        "schema_version": 3, "run_id": run_id, "status": "error",
                        "command": response["command"], "job_id": response["job_id"],
                        "kind": "async_job", "worker_job_id": null,
                        "error": common_error("worker", "runtime_error", "worker output unavailable"),
                    }),
                );
            }
            drop(current);
            write_response(stream, 202, &response)
        }
        ("POST", "/stop") => {
            if !valid_stop_body(&body) {
                return write_response(
                    stream,
                    400,
                    &json!({
                        "schema_version": 3, "run_id": run_id, "status": "error",
                        "error": common_error("validation", "validation_error", "stop body must be empty or an object with optional integer schema_version 3 and string reason"),
                    }),
                );
            }
            let mut current = state.lock().unwrap();
            if !current.stopping {
                current.stopping = true;
                if let Err(error) = try_emit(output, &event("stop_requested", run_id))
                    && mark_output_failure(&mut current, &error)
                {
                    crate::diag!("Worker output unavailable: {error}");
                }
            }
            write_response(
                stream,
                200,
                &json!({"schema_version": 3, "run_id": run_id, "status": "accepted", "error": null}),
            )
        }
        _ => write_response(
            stream,
            404,
            &json!({"schema_version": 3, "run_id": run_id, "status": "error", "error": common_error("validation", "not_found", "unknown endpoint")}),
        ),
    }
}

fn identity_json(identity: &JobIdentity) -> Value {
    json!({
        "worker_job_id": identity.worker_job_id, "command": identity.command, "job_id": identity.job_id,
        "state": identity.state, "timestamp_utc": identity.timestamp_utc,
    })
}

fn valid_stop_body(body: &[u8]) -> bool {
    if body.is_empty() {
        return true;
    }
    let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(body) else {
        return false;
    };
    object.iter().all(|(key, value)| match key.as_str() {
        "schema_version" => value.as_u64() == Some(3),
        "reason" => value.is_string(),
        _ => false,
    })
}

fn parse_command(
    body: &[u8],
    settings: &ConnectionSettings,
    run_id: &str,
) -> Result<(JobIdentity, Operation), Value> {
    let parsed: Value = serde_json::from_slice(body)
        .map_err(|_| validation(run_id, None, None, "malformed JSON"))?;
    let object = parsed
        .as_object()
        .ok_or_else(|| validation(run_id, None, None, "request must be an object"))?;
    let command = object.get("command").and_then(Value::as_str);
    let job_id = object.get("job_id").and_then(Value::as_str);
    let reject = |message| validation(run_id, command, job_id, message);
    if object.keys().any(|key| {
        !matches!(
            key.as_str(),
            "schema_version" | "command" | "arguments" | "job_id"
        )
    }) {
        return Err(reject("unknown top-level field"));
    }
    if object.get("schema_version").and_then(Value::as_u64) != Some(3) {
        return Err(reject("schema_version must be integer 3"));
    }
    let command = command
        .filter(|name| !name.is_empty())
        .ok_or_else(|| validation(run_id, None, job_id, "command must be a non-empty string"))?;
    if object.contains_key("job_id") && job_id.is_none() {
        return Err(validation(
            run_id,
            Some(command),
            None,
            "job_id must be a string",
        ));
    }
    let arguments = match object.get("arguments") {
        Some(value) => value
            .as_object()
            .ok_or_else(|| reject("arguments must be an object"))?,
        None => &Map::new(),
    };
    let operation = match command {
        "send" => {
            exact_keys(arguments, &["tx_hex"]).map_err(reject)?;
            Operation::Send(required_hex(arguments, "tx_hex").map_err(reject)?)
        }
        "send-file" => {
            exact_keys(arguments, &["path"]).map_err(reject)?;
            let value = arguments
                .get("path")
                .and_then(Value::as_str)
                .filter(|path| !path.trim().is_empty() && !path.contains('\0'))
                .ok_or_else(|| reject("path must be a non-empty string"))?;
            let path = Path::new(value);
            if !path.is_absolute() {
                return Err(reject("path must be an absolute local file path"));
            }
            #[cfg(windows)]
            if !matches!(path.components().next(), Some(std::path::Component::Prefix(prefix))
                if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
            {
                return Err(reject("path must be an absolute local file path"));
            }
            Operation::SendFile(path.to_owned())
        }
        "receive" => match rx_mode(arguments, "single").map_err(reject)? {
            "single" => {
                exact_keys(arguments, &["receive_mode", "max_bytes"]).map_err(reject)?;
                Operation::Receive(read_limit(arguments).map_err(reject)?)
            }
            "delimiter" => {
                exact_keys(arguments, &["receive_mode", "delimiter_hex", "max_bytes"])
                    .map_err(reject)?;
                let delimiter = required_hex(arguments, "delimiter_hex").map_err(reject)?;
                let limit = read_limit(arguments).map_err(reject)?;
                if delimiter.is_empty() || delimiter.len() > limit {
                    return Err(reject("delimiter must contain 1..=max_bytes bytes"));
                }
                Operation::ReceiveDelimited(delimiter, limit)
            }
            "fixed" => {
                exact_keys(arguments, &["receive_mode", "expected_bytes"]).map_err(reject)?;
                Operation::ReceiveFixed(required_expected_bytes(arguments).map_err(reject)?)
            }
            "idle" => {
                exact_keys(arguments, &["receive_mode", "idle_gap_ms", "max_bytes"])
                    .map_err(reject)?;
                Operation::ReceiveIdle(
                    required_idle_gap(arguments).map_err(reject)?,
                    read_limit(arguments).map_err(reject)?,
                )
            }
            _ => return Err(reject("unsupported receive mode")),
        },
        "query" => {
            let tx = required_hex(arguments, "tx_hex").map_err(reject)?;
            match rx_mode(arguments, "delimiter").map_err(reject)? {
                "delimiter" => {
                    exact_keys(
                        arguments,
                        &["tx_hex", "receive_mode", "delimiter_hex", "max_bytes"],
                    )
                    .map_err(reject)?;
                    let delimiter = required_hex(arguments, "delimiter_hex").map_err(reject)?;
                    let limit = read_limit(arguments).map_err(reject)?;
                    if delimiter.is_empty() || delimiter.len() > limit {
                        return Err(reject("delimiter must contain 1..=max_bytes bytes"));
                    }
                    Operation::Query(tx, delimiter, limit)
                }
                "fixed" => {
                    exact_keys(arguments, &["tx_hex", "receive_mode", "expected_bytes"])
                        .map_err(reject)?;
                    Operation::QueryFixed(tx, required_expected_bytes(arguments).map_err(reject)?)
                }
                "idle" => {
                    exact_keys(
                        arguments,
                        &["tx_hex", "receive_mode", "idle_gap_ms", "max_bytes"],
                    )
                    .map_err(reject)?;
                    Operation::QueryIdle(
                        tx,
                        required_idle_gap(arguments).map_err(reject)?,
                        read_limit(arguments).map_err(reject)?,
                    )
                }
                _ => return Err(reject("unsupported query mode")),
            }
        }
        "run-sequence" => {
            exact_keys(arguments, &["sequence"]).map_err(reject)?;
            let value = arguments
                .get("sequence")
                .filter(|value| value.is_object())
                .ok_or_else(|| reject("sequence must be an object"))?;
            let sequence = Sequence::from_json_str(&value.to_string())
                .map_err(|error| validation(run_id, Some(command), job_id, &error.to_string()))?;
            match (&sequence.transport, settings) {
                (SequenceTransport::Serial(config), ConnectionSettings::Serial(serial))
                    if config.matches_serial_settings(serial) => {}
                (SequenceTransport::Tcp(_), ConnectionSettings::Tcp(tcp))
                    if sequence.transport.matches_tcp_settings(tcp) => {}
                (SequenceTransport::Serial(_), ConnectionSettings::Serial(_))
                | (SequenceTransport::Tcp(_), ConnectionSettings::Tcp(_)) => {
                    return Err(reject(
                        "sequence settings must match Worker startup settings",
                    ));
                }
                _ => {
                    return Err(reject(
                        "sequence transport must match Worker startup transport",
                    ));
                }
            }
            Operation::RunSequence(sequence)
        }
        _ => return Err(reject("unknown command")),
    };
    Ok((
        JobIdentity {
            worker_job_id: String::new(),
            command: command.into(),
            job_id: job_id.map(str::to_owned),
            state: "queued",
            timestamp_utc: String::new(),
        },
        operation,
    ))
}

fn exact_keys(arguments: &Map<String, Value>, allowed: &[&str]) -> Result<(), &'static str> {
    if arguments.keys().any(|key| !allowed.contains(&key.as_str())) {
        Err("unknown argument field")
    } else {
        Ok(())
    }
}

fn required_hex(arguments: &Map<String, Value>, name: &str) -> Result<Vec<u8>, &'static str> {
    let value = arguments
        .get(name)
        .and_then(Value::as_str)
        .ok_or("required hex argument must be a string")?;
    parse_bytes(None, Some(value)).map_err(|_| "invalid hex bytes")
}

fn rx_mode<'a>(
    arguments: &'a Map<String, Value>,
    default: &'a str,
) -> Result<&'a str, &'static str> {
    match arguments.get("receive_mode") {
        None => Ok(default),
        Some(value) => value.as_str().ok_or("receive_mode must be a string"),
    }
}

fn required_expected_bytes(arguments: &Map<String, Value>) -> Result<usize, &'static str> {
    let value = arguments
        .get("expected_bytes")
        .and_then(Value::as_u64)
        .ok_or("expected_bytes must be a positive integer")?;
    let value = usize::try_from(value).map_err(|_| "invalid expected_bytes")?;
    max_bytes(value).map_err(|_| "expected_bytes must be between 1 and 1048576")
}

fn required_idle_gap(arguments: &Map<String, Value>) -> Result<Duration, &'static str> {
    let value = arguments
        .get("idle_gap_ms")
        .and_then(Value::as_u64)
        .filter(|value| *value > 0 && *value <= u32::MAX as u64)
        .ok_or("idle_gap_ms must be a positive integer in milliseconds")?;
    Ok(Duration::from_millis(value))
}

fn read_limit(arguments: &Map<String, Value>) -> Result<usize, &'static str> {
    match arguments.get("max_bytes") {
        None => Ok(1024),
        Some(value) => {
            let number = value.as_u64().ok_or("max_bytes must be an integer")?;
            let number = usize::try_from(number).map_err(|_| "invalid max_bytes")?;
            max_bytes(number).map_err(|_| "max_bytes must be between 1 and 1048576")
        }
    }
}

fn validation(run_id: &str, command: Option<&str>, job_id: Option<&str>, message: &str) -> Value {
    let kind = match command {
        Some("send" | "send-file" | "receive" | "query" | "run-sequence") => Some("async_job"),
        _ => None,
    };
    json!({
        "schema_version": 3, "run_id": run_id, "status": "error", "command": command,
        "job_id": job_id, "kind": kind, "worker_job_id": null,
        "error": common_error("validation", "validation_error", message),
    })
}

fn read_request(stream: &mut TcpStream) -> io::Result<(String, String, Vec<u8>)> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing method"))?
        .to_owned();
    let path = parts
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing path"))?
        .to_owned();
    if parts.next() != Some("HTTP/1.1") && !line.ends_with("HTTP/1.0\r\n") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid HTTP version",
        ));
    }
    let mut length = 0usize;
    let mut header_bytes = line.len();
    loop {
        line.clear();
        reader.read_line(&mut line)?;
        header_bytes += line.len();
        if header_bytes > 16 * 1024 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "headers too large",
            ));
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        if line.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "incomplete headers",
            ));
        }
        if let Some(value) = line
            .split_once(':')
            .filter(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        {
            length = value.1.trim().parse().map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "invalid content length")
            })?;
        }
    }
    if length > 16 * 1024 * 1024 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "body too large"));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok((method, path, body))
}

fn write_response(stream: &mut TcpStream, status: u16, value: &Value) -> io::Result<()> {
    let body = value.to_string();
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        404 => "Not Found",
        409 => "Conflict",
        _ => "Internal Server Error",
    };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_summary_is_not_flushed_when_stdout_recovers() {
        // Model stdout's line buffering and the final flush at process exit.
        // Allow either no delivery or a short prefix before the sink fills.
        let value = summary("run", &State::new(), true);
        for capacity in [0, 8] {
            let mut prefix = [0; 8];
            let mut recovered = [0; 1024];
            let output = Mutex::new(io::LineWriter::new(&mut prefix[..capacity]));
            let error = try_emit(&output, &value).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::WriteZero);
            let mut writer = output.into_inner().unwrap();
            *writer.get_mut() = &mut recovered[..];
            writer.flush().unwrap();
            assert_eq!(writer.get_ref().len(), 1024, "late summary bytes");
            drop(writer);
            assert_eq!(
                &prefix[..capacity],
                &value.to_string().as_bytes()[..capacity]
            );
        }
    }

    #[test]
    fn fatal_output_is_not_retried_after_known_stdout_failure() {
        struct CountingWriter {
            attempts: usize,
            flush_attempts: usize,
            fail: bool,
            flush_fail: bool,
            bytes: Vec<u8>,
        }
        impl Write for CountingWriter {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.attempts += 1;
                if self.fail {
                    return Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"));
                }
                self.bytes.extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                self.flush_attempts += 1;
                if self.flush_fail {
                    return Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"));
                }
                Ok(())
            }
        }
        let writer = |fail| {
            Mutex::new(CountingWriter {
                attempts: 0,
                flush_attempts: 0,
                fail,
                flush_fail: false,
                bytes: Vec::new(),
            })
        };

        // Known stdout failure: neither the error nor the summary is
        // written to the broken pipe again.
        let mut known = State::new();
        known.output_error = Some("Worker output unavailable: closed".into());
        let output = writer(true);
        assert_eq!(fatal_stream(&output, "run", "fatal", &known), 3);
        assert_eq!(output.lock().unwrap().attempts, 0);

        // Stdout still available (for example a TCP fatal): the error
        // and failed summary are both delivered.
        let output = writer(false);
        assert_eq!(fatal_stream(&output, "run", "tcp fatal", &State::new()), 3);
        let written = String::from_utf8(output.lock().unwrap().bytes.clone()).unwrap();
        assert_eq!(written.lines().count(), 2, "{written}");
        assert!(written.contains("\"event\":\"error\""), "{written}");
        assert!(written.contains("\"event\":\"summary\""), "{written}");

        // First discovery of the failure: one attempt, no summary retry.
        let output = writer(true);
        assert_eq!(fatal_stream(&output, "run", "fatal", &State::new()), 3);
        assert_eq!(output.lock().unwrap().attempts, 1);

        // Flush-only failure is also a delivery failure: the error event
        // is attempted once and the summary is not retried.
        let output = Mutex::new(CountingWriter {
            attempts: 0,
            flush_attempts: 0,
            fail: false,
            flush_fail: true,
            bytes: Vec::new(),
        });
        assert_eq!(fatal_stream(&output, "run", "fatal", &State::new()), 3);
        let output = output.lock().unwrap();
        assert!(output.attempts >= 1);
        assert_eq!(output.flush_attempts, 1);
        let written = String::from_utf8(output.bytes.clone()).unwrap();
        assert_eq!(written.lines().count(), 1, "{written}");
        assert!(written.contains("\"event\":\"error\""), "{written}");
    }

    #[test]
    fn ordinary_receive_and_query_support_new_completion_modes() {
        let state = Mutex::new(State::new());
        let mut fixed = SerialSession::new(SimulationTransport::with_rx_chunks([
            b"AB".to_vec(),
            b"CD".to_vec(),
        ]));
        let result = execute(&mut fixed, Operation::ReceiveFixed(4), &state).unwrap();
        assert_eq!(result["rx_hex"], "41424344");
        assert_eq!(result["rx_bytes"], 4);

        let mut delimited =
            SerialSession::new(SimulationTransport::with_rx_chunks([b"OK\r\n".to_vec()]));
        let result = execute(
            &mut delimited,
            Operation::ReceiveDelimited(b"\r\n".to_vec(), 32),
            &state,
        )
        .unwrap();
        assert_eq!(result["rx_hex"], "4f4b0d0a");
        assert_eq!(result["delimiter_hex"], "0d0a");

        let mut query = SerialSession::new(SimulationTransport::loopback());
        let result = execute(&mut query, Operation::QueryFixed(b"HI".to_vec(), 2), &state).unwrap();
        assert_eq!(result["tx_bytes"], 2);
        assert_eq!(result["rx_bytes"], 2);

        let mut idle = SerialSession::new(SimulationTransport::loopback());
        let result = execute(
            &mut idle,
            Operation::QueryIdle(b"OK".to_vec(), Duration::from_millis(1), 16),
            &state,
        )
        .unwrap();
        assert_eq!(result["rx_hex"], "4f4b");
        assert_eq!(result["rx_bytes"], 2);
    }

    #[test]
    fn ordinary_read_limit_does_not_repeat_partial_or_discard_trailing_rx() {
        let state = Mutex::new(State::new());
        let mut session = SerialSession::new(SimulationTransport::with_rx_chunks([
            b"FIRST\nTAIL".to_vec()
        ]));
        let result = execute(
            &mut session,
            Operation::ReceiveDelimited(b"\n".to_vec(), 4),
            &state,
        );
        assert!(matches!(
            result,
            Err(WorkerOperationError::Serial(Error::ReadLimitExceeded { partial, .. }))
                if partial == b"FIRS"
        ));
        let response = execute(
            &mut session,
            Operation::ReceiveDelimited(b"\n".to_vec(), 8),
            &state,
        )
        .unwrap();
        assert_eq!(response["rx_hex"], "540a");
        let tail = execute(&mut session, Operation::ReceiveFixed(4), &state).unwrap();
        assert_eq!(tail["rx_hex"], "5441494c");
    }

    #[test]
    fn worker_validates_new_receive_mode_arguments() {
        let settings = ConnectionSettings::Serial(SerialSettings {
            port: "COM1".into(),
            baud_rate: 115_200,
            data_bits: DataBits::Eight,
            parity: Parity::None,
            stop_bits: StopBits::One,
            flow_control: FlowControl::None,
            timeout: Duration::from_millis(1000),
        });
        let command = |name: &str, args: Value| {
            let body = json!({
                "schema_version": 3,
                "command": name,
                "arguments": args,
            })
            .to_string();
            parse_command(body.as_bytes(), &settings, "test")
        };
        assert!(
            command(
                "receive",
                json!({"receive_mode":"fixed","expected_bytes":4})
            )
            .is_ok()
        );
        assert!(
            command(
                "query",
                json!({"tx_hex":"4f4b","receive_mode":"idle","idle_gap_ms":20})
            )
            .is_ok()
        );
        assert!(command("receive", json!({"receive_mode":"fixed"})).is_err());
        assert!(command("receive", json!({"receive_mode":"idle","idle_gap_ms":0})).is_err());
        assert!(
            command(
                "receive",
                json!({"receive_mode":"fixed","expected_bytes":4,"max_bytes":8})
            )
            .is_err()
        );
        assert!(command("query", json!({"tx_hex":"00","receive_mode":"single"})).is_err());
        assert!(command("query", json!({"tx_hex":"00","delimiter_hex":"0d0a"})).is_ok());
        assert!(command("receive", json!({"max_bytes":32})).is_ok());
    }

    #[test]
    fn ordinary_query_timeout_consumes_only_reported_session_rx() {
        let mut session =
            SerialSession::new(SimulationTransport::with_rx_chunks([b"REA".to_vec()]));
        let state = Mutex::new(State::new());
        let result = execute(
            &mut session,
            Operation::Query(b"CMD".to_vec(), b"\r\n".to_vec(), 32),
            &state,
        );
        assert!(matches!(
            result,
            Err(WorkerOperationError::Serial(Error::Timeout { partial }))
                if partial == b"REA"
        ));
        assert_eq!(session.buffered_len(), 0);
        // A later Query must also start with no stale bytes from the timed-out Query.
        assert!(matches!(
            execute(
                &mut session,
                Operation::Query(b"NEXT".to_vec(), b"\r\n".to_vec(), 32),
                &state,
            ),
            Err(WorkerOperationError::Serial(Error::Timeout { partial }))
                if partial.is_empty()
        ));
        assert_eq!(session.buffered_len(), 0);
        assert!(matches!(
            execute(&mut session, Operation::Receive(32), &state),
            Err(WorkerOperationError::Serial(Error::Timeout { partial }))
                if partial.is_empty()
        ));
    }

    #[test]
    fn ordinary_timeout_job_emits_native_error_reason_and_partial() {
        for tcp in [false, true] {
            let state = Arc::new(Mutex::new(State::new()));
            let output = Arc::new(Mutex::new(Vec::<u8>::new()));
            let (sender, receiver) = mpsc::channel();
            let identity = JobIdentity {
                worker_job_id: "job-1".into(),
                command: "query".into(),
                job_id: Some("query-1".into()),
                state: "accepted",
                timestamp_utc: timestamp(),
            };
            state.lock().unwrap().active = Some(identity.clone());
            sender
                .send(Job {
                    identity,
                    operation: Operation::Query(b"CMD".to_vec(), b"\r\n".to_vec(), 32),
                })
                .unwrap();
            drop(sender);
            run_jobs_with(
                receiver,
                Arc::clone(&state),
                Arc::clone(&output),
                "run".into(),
                tcp,
                |_, _| {
                    Err(WorkerOperationError::Serial(Error::Timeout {
                        partial: b"REA".to_vec(),
                    }))
                },
            );
            let data = output.lock().unwrap();
            let events: Vec<Value> = std::str::from_utf8(&data)
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert_eq!(events.len(), 2);
            let terminal = &events[1];
            assert_eq!(terminal["state"], "failed");
            assert_eq!(terminal["ok"], false);
            assert_eq!(terminal["error"]["category"], "execution");
            assert_eq!(
                terminal["error"]["code"],
                if tcp { "tcp_error" } else { "serial_error" }
            );
            assert_eq!(terminal["error"]["details"]["reason"], "read_timeout");
            assert_eq!(terminal["partial_hex"], "524541");
            assert_eq!(terminal["partial_bytes"], 3);
            assert_eq!(state.lock().unwrap().failed, 1);
            assert!(state.lock().unwrap().fatal.is_none());
        }
    }

    #[test]
    fn stream_status_includes_async_job_snapshot_and_shutdown_state() {
        let mut worker = State::new();
        let active = stream_status("test", "active", &worker, None);
        assert_eq!(active["worker_state"], "running");
        assert_eq!(active["active_job"], Value::Null);
        assert_eq!(active["last_job"], Value::Null);
        assert_eq!(active["fatal_error"], Value::Null);
        worker.stopping = true;
        worker.last_job = Some(json!({"worker_job_id": "job-1", "state": "succeeded"}));
        let ended = stream_status("test", "ended", &worker, None);
        assert_eq!(ended["worker_state"], "stopping");
        assert_eq!(ended["last_job"], worker.last_job.as_ref().unwrap().clone());
        assert_eq!(ended["active_job"], Value::Null);
        let failed = stream_status("test", "ended", &worker, Some("port disconnected"));
        assert_eq!(failed["worker_state"], "failed");
        assert_eq!(failed["fatal_error"]["code"], "runtime_error");
    }

    #[test]
    fn cancelling_pre_active_rx_unblocks_without_emitting_data() {
        let control = Arc::new(StreamControl::default());
        let output = Arc::new(Mutex::new(Vec::new()));
        let (done, finished) = mpsc::sync_channel(1);
        let rx_control = Arc::clone(&control);
        let rx_output = Arc::clone(&output);
        let rx_worker = Arc::new(Mutex::new(State::new()));
        let handle = thread::spawn(move || {
            stream_event(
                RuntimeEvent::Data {
                    direction: Direction::Rx,
                    bytes: vec![0xaa],
                },
                &rx_control,
                &rx_output,
                "test",
                &rx_worker,
            );
            done.send(()).unwrap();
        });
        cancel_pending_stream(&control);
        finished.recv_timeout(Duration::from_secs(1)).unwrap();
        handle.join().unwrap();
        assert!(output.lock().unwrap().is_empty());
    }

    #[test]
    fn stream_rx_output_error_is_reported_without_panicking() {
        struct BrokenOutput;
        impl Write for BrokenOutput {
            fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
                Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "injected failure",
                ))
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let control = StreamControl::default();
        control.state.lock().unwrap().active = true;
        let worker = Mutex::new(State::new());
        stream_event(
            RuntimeEvent::Data {
                direction: Direction::Rx,
                bytes: vec![0xaa, 0xff],
            },
            &control,
            &Mutex::new(BrokenOutput),
            "test",
            &worker,
        );
        let state = control.state.lock().unwrap();
        assert!(state.error.as_deref().unwrap().contains("RX output failed"));
        assert!(state.output_failed);
        // The shared worker state is marked immediately, so admission,
        // the runner, send-file chunking, and status observe the failure
        // without waiting for the control loop to synchronize it.
        let worker = worker.lock().unwrap();
        assert!(worker.stopping);
        assert!(worker.output_error.is_some());
        assert!(worker.fatal.is_some());
    }

    #[test]
    fn active_slot_rejects_busy_or_unavailable_runner() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        let body = json!({"schema_version": 3, "command": "send", "arguments": {"tx_hex": "01"}})
            .to_string();
        write!(
            client,
            "POST /command HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let state = Arc::new(Mutex::new(State::new()));
        state.lock().unwrap().active = Some(JobIdentity {
            worker_job_id: "job-1".into(),
            command: "receive".into(),
            job_id: None,
            state: "running",
            timestamp_utc: timestamp(),
        });
        let (sender, receiver) = mpsc::channel();
        let output = Mutex::new(Vec::<u8>::new());
        let urls = json!({});
        let settings = SerialSettings {
            port: "simulation".into(),
            baud_rate: 115200,
            data_bits: DataBits::Eight,
            parity: Parity::None,
            stop_bits: StopBits::One,
            flow_control: FlowControl::None,
            timeout: Duration::from_millis(1000),
        };
        let settings_json = settings_json(&settings);
        let context = HttpContext {
            state: &state,
            sender: &sender,
            output: &output,
            run_id: "run",
            urls: &urls,
            mode: "simulate",
            connection: &ConnectionSettings::Serial(settings),
            details: &json!({"transport": "serial", "serial_settings": settings_json}),
            simulation_profile_id: Some("loopback-v1"),
            stream: None,
        };
        handle_http(&mut server, &context).unwrap();
        drop(server);
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 409 Conflict"));
        let (_, body) = response.split_once("\r\n\r\n").unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(body).unwrap()["reason"],
            "busy"
        );
        assert!(receiver.try_recv().is_err());
        assert_eq!(state.lock().unwrap().accepted, 0);

        drop(receiver);
        state.lock().unwrap().active = None;
        let (code, response) = send_file_http(
            &state,
            &sender,
            &output,
            "/command",
            json!({"schema_version": 3, "command": "send", "arguments": {"tx_hex": "01"}, "job_id": "closed-runner"}),
        );
        assert_eq!(code, 500);
        assert_eq!(response["schema_version"], 3);
        assert_eq!(response["run_id"], "send-file-run");
        assert_eq!(response["status"], "error");
        assert_eq!(response["command"], "send");
        assert_eq!(response["job_id"], "closed-runner");
        assert_eq!(response["kind"], "async_job");
        assert!(response.get("worker_job_id").unwrap().is_null());
        assert_eq!(response["error"]["category"], "worker");
        assert_eq!(response["error"]["code"], "runtime_error");
        assert!(!response["error"]["message"].as_str().unwrap().is_empty());
        assert!(response["error"]["details"].is_object());
        let current = state.lock().unwrap();
        assert!(current.active.is_none());
        assert!(current.last_job.is_none());
        assert_eq!(current.accepted, 0);
        assert_eq!(current.succeeded, 0);
        assert_eq!(current.failed, 0);
        assert!(output.lock().unwrap().is_empty());
    }

    struct SendFileFixture(PathBuf);

    impl SendFileFixture {
        fn new(size: usize) -> Self {
            let path = std::env::temp_dir().join(format!("serial-worker-{}.bin", Uuid::new_v4()));
            let mut file = File::create(&path).unwrap();
            let buffer: [u8; 4096] = std::array::from_fn(|index| index as u8);
            let mut remaining = size;
            while remaining > 0 {
                let count = remaining.min(buffer.len());
                file.write_all(&buffer[..count]).unwrap();
                remaining -= count;
            }
            Self(path)
        }
    }

    impl Drop for SendFileFixture {
        fn drop(&mut self) {
            std::fs::remove_file(&self.0).unwrap();
        }
    }

    struct SendFileGate {
        call: usize,
        on_flush: bool,
        entered: mpsc::Sender<()>,
        release: mpsc::Receiver<()>,
    }

    #[derive(Default)]
    struct SendFileTransport {
        written: usize,
        writes: usize,
        flushes: usize,
        fail_write: Option<usize>,
        fail_flush: Option<usize>,
        gate: Option<SendFileGate>,
        state: Option<Arc<Mutex<State>>>,
        dropped: Option<Arc<std::sync::atomic::AtomicBool>>,
    }

    impl SendFileTransport {
        fn gate(&self, call: usize, on_flush: bool) {
            if let Some(state) = &self.state {
                assert!(
                    state.try_lock().is_ok(),
                    "State mutex held during serial I/O"
                );
            }
            if let Some(gate) = &self.gate
                && gate.call == call
                && gate.on_flush == on_flush
            {
                gate.entered.send(()).unwrap();
                gate.release.recv_timeout(Duration::from_secs(5)).unwrap();
            }
        }
    }

    impl Transport for SendFileTransport {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            panic!("send-file must not read the serial session")
        }

        fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
            self.writes += 1;
            self.gate(self.writes, false);
            assert!(!bytes.is_empty() && bytes.len() <= 4096);
            for (index, byte) in bytes.iter().enumerate() {
                assert_eq!(*byte, (self.written + index) as u8);
            }
            if self.fail_write == Some(self.writes) {
                // An unconfirmed partial write must never enter bytes_written.
                self.written += bytes.len() / 2;
                return Err(io::Error::other("test write failure"));
            }
            self.written += bytes.len();
            Ok(())
        }

        fn flush(&mut self) -> io::Result<()> {
            self.flushes += 1;
            self.gate(self.flushes, true);
            if self.fail_flush == Some(self.flushes) {
                return Err(io::Error::other("test flush failure"));
            }
            Ok(())
        }
    }

    impl Drop for SendFileTransport {
        fn drop(&mut self) {
            if let Some(dropped) = &self.dropped {
                dropped.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
    }

    #[test]
    fn send_file_chunks_and_large_file_use_bounded_transport() {
        for size in [6, 4095, 4096, 4097, 12299, 8 * 1024 * 1024 + 17] {
            let fixture = SendFileFixture::new(size);
            let state = Arc::new(Mutex::new(State::new()));
            let mut session = SerialSession::new(SendFileTransport {
                state: Some(state.clone()),
                written: 0,
                writes: 0,
                flushes: 0,
                fail_write: None,
                fail_flush: None,
                gate: None,
                dropped: None,
            });
            let result =
                execute(&mut session, Operation::SendFile(fixture.0.clone()), &state).unwrap();
            assert_eq!(result, json!({"file_bytes": size, "bytes_written": size}));
            assert_eq!(session.transport().written, size);
            assert_eq!(session.transport().writes, size.div_ceil(4096));
            assert_eq!(session.transport().flushes, size.div_ceil(4096));
        }
    }

    #[test]
    fn send_file_serial_failures_count_only_flushed_chunks() {
        let fixture = SendFileFixture::new(3 * 4096);
        for (fail_write, fail_flush, expected) in [
            (Some(1), None, 0),
            (None, Some(1), 0),
            (Some(2), None, 4096),
            (None, Some(2), 4096),
        ] {
            let mut session = SerialSession::new(SendFileTransport {
                fail_write,
                fail_flush,
                written: 0,
                writes: 0,
                flushes: 0,
                gate: None,
                state: None,
                dropped: None,
            });
            let error = send_file(&mut session, &fixture.0, &Mutex::new(State::new())).unwrap_err();
            let WorkerOperationError::SendFile {
                error,
                message,
                result,
            } = error
            else {
                panic!("expected send-file error");
            };
            assert_eq!(error, "serial_error");
            assert!(message.contains("test"));
            assert_eq!(
                result,
                json!({"file_bytes": 12288, "bytes_written": expected})
            );
            assert_eq!(
                session.transport().writes,
                if expected == 0 { 1 } else { 2 }
            );
        }
    }

    #[test]
    fn send_file_read_failure_preserves_confirmed_bytes() {
        struct FailingReader {
            read_once: bool,
            state: Arc<Mutex<State>>,
        }
        impl Read for FailingReader {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                assert!(
                    self.state.try_lock().is_ok(),
                    "State mutex held during file I/O"
                );
                if self.read_once {
                    return Err(io::Error::other("test file read failure"));
                }
                self.read_once = true;
                for (index, byte) in buffer.iter_mut().enumerate() {
                    *byte = index as u8;
                }
                Ok(buffer.len())
            }
        }
        let state = Arc::new(Mutex::new(State::new()));
        let mut reader = FailingReader {
            read_once: false,
            state: state.clone(),
        };
        let mut session = SerialSession::new(SendFileTransport::default());
        let error = send_file_chunks(
            &mut session,
            &mut reader,
            &state,
            json!({"file_bytes": 8192, "bytes_written": 0}),
        )
        .unwrap_err();
        let WorkerOperationError::SendFile { error, result, .. } = error else {
            panic!("expected file error");
        };
        assert_eq!(error, "file_error");
        assert_eq!(result, json!({"file_bytes": 8192, "bytes_written": 4096}));
        assert_eq!(session.transport().writes, 1);
    }

    fn send_file_http(
        state: &Arc<Mutex<State>>,
        sender: &mpsc::Sender<Job>,
        output: &Mutex<Vec<u8>>,
        path: &str,
        body: Value,
    ) -> (u16, Value) {
        worker_http(state, sender, output, "POST", path, body)
    }

    fn worker_http(
        state: &Arc<Mutex<State>>,
        sender: &mpsc::Sender<Job>,
        output: &Mutex<Vec<u8>>,
        method: &str,
        path: &str,
        body: Value,
    ) -> (u16, Value) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let (mut server, _) = listener.accept().unwrap();
        let body = body.to_string();
        write!(
            client,
            "{method} {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let urls = json!({});
        let settings = SerialSettings {
            port: "simulation".into(),
            baud_rate: 115200,
            data_bits: DataBits::Eight,
            parity: Parity::None,
            stop_bits: StopBits::One,
            flow_control: FlowControl::None,
            timeout: Duration::from_millis(1000),
        };
        let serial_settings = settings_json(&settings);
        handle_http(
            &mut server,
            &HttpContext {
                state,
                sender,
                output,
                run_id: "send-file-run",
                urls: &urls,
                mode: "simulate",
                connection: &ConnectionSettings::Serial(settings),
                details: &json!({"transport": "serial", "serial_settings": serial_settings}),
                simulation_profile_id: Some("loopback-v1"),
                stream: None,
            },
        )
        .unwrap();
        drop(server);
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        let (head, body) = response.split_once("\r\n\r\n").unwrap();
        (
            head.split_whitespace().nth(1).unwrap().parse().unwrap(),
            serde_json::from_str(body).unwrap(),
        )
    }

    #[test]
    fn tcp_streaming_runtime_failures_report_tcp_error() {
        let fixture = SendFileFixture::new(8);
        for (command, operation) in [
            ("send", Operation::Send(vec![0xaa])),
            ("send-file", Operation::SendFile(fixture.0.clone())),
        ] {
            let state = Arc::new(Mutex::new(State::new()));
            let output = Arc::new(Mutex::new(Vec::<u8>::new()));
            let (sender, receiver) = mpsc::channel();
            let identity = JobIdentity {
                worker_job_id: "job-1".into(),
                command: command.into(),
                job_id: None,
                state: "accepted",
                timestamp_utc: timestamp(),
            };
            state.lock().unwrap().active = Some(identity.clone());
            sender
                .send(Job {
                    identity,
                    operation,
                })
                .unwrap();
            drop(sender);
            run_stream_jobs(
                Arc::new(PersistentRuntime::default()),
                receiver,
                Arc::clone(&state),
                Arc::clone(&output),
                "run".into(),
                true,
            );
            let data = output.lock().unwrap();
            let events: Vec<Value> = std::str::from_utf8(&data)
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert_eq!(events.len(), 2, "{command}");
            assert_eq!(events[1]["event"], "job_finished");
            assert_eq!(events[1]["state"], "failed");
            assert_eq!(events[1]["error"]["code"], "tcp_error", "{command}");
            assert_eq!(state.lock().unwrap().failed, 1);
        }
    }

    #[test]
    fn fatal_worker_status_is_failed_and_rejects_new_jobs() {
        let state = Arc::new(Mutex::new(State::new()));
        state.lock().unwrap().fatal = Some("TCP socket closed".into());
        let (sender, receiver) = mpsc::channel();
        let output = Mutex::new(Vec::<u8>::new());

        let (status_code, status) =
            worker_http(&state, &sender, &output, "GET", "/status", json!({}));
        assert_eq!(status_code, 200);
        assert_eq!(status["status"], "stopping");
        assert_eq!(status["worker_state"], "failed");
        assert_eq!(status["fatal_error"]["code"], "runtime_error");

        let (code, rejected) = send_file_http(
            &state,
            &sender,
            &output,
            "/command",
            json!({"schema_version": 3, "command": "send", "arguments": {"tx_hex": "01"}}),
        );
        assert_eq!(code, 409);
        assert_eq!(rejected["reason"], "stopping");
        assert!(receiver.try_recv().is_err());
        assert_eq!(state.lock().unwrap().accepted, 0);
    }

    #[test]
    fn send_file_http_stop_at_write_flush_and_completion_boundaries() {
        for (size, call, on_flush, stopped) in [
            (12288, 1, false, true),
            (12288, 2, true, true),
            (4096, 1, true, false),
            (4097, 2, true, false),
        ] {
            let fixture = SendFileFixture::new(size);
            let state = Arc::new(Mutex::new(State::new()));
            let output = Arc::new(Mutex::new(Vec::<u8>::new()));
            let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let (entered_tx, entered_rx) = mpsc::channel();
            let (release_tx, release_rx) = mpsc::channel();
            let session = SerialSession::new(SendFileTransport {
                gate: Some(SendFileGate {
                    call,
                    on_flush,
                    entered: entered_tx,
                    release: release_rx,
                }),
                state: Some(state.clone()),
                dropped: Some(dropped.clone()),
                ..Default::default()
            });
            let (sender, receiver) = mpsc::channel();
            let runner_state = state.clone();
            let runner_output = output.clone();
            let runner = thread::spawn(move || {
                run_jobs(
                    session,
                    receiver,
                    runner_state,
                    runner_output,
                    "send-file-run".into(),
                )
            });
            let body = json!({"schema_version": 3, "command": "send-file", "arguments": {"path": fixture.0}, "job_id": "client-file"});
            let (code, accepted) =
                send_file_http(&state, &sender, &output, "/command", body.clone());
            assert_eq!(code, 202);
            entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            let (code, busy) = send_file_http(&state, &sender, &output, "/command", body.clone());
            assert_eq!(code, 409);
            assert_eq!(busy["reason"], "busy");
            let (code, response) = send_file_http(&state, &sender, &output, "/stop", json!({}));
            assert_eq!(code, 200);
            assert_eq!(response["status"], "accepted");
            let (code, response) = send_file_http(&state, &sender, &output, "/stop", json!({}));
            assert_eq!(code, 200);
            assert_eq!(response["status"], "accepted");
            let (code, rejected) = send_file_http(&state, &sender, &output, "/command", body);
            assert_eq!(code, 409);
            assert_eq!(rejected["reason"], "stopping");
            assert!(!runner.is_finished());
            release_tx.send(()).unwrap();
            drop(sender);
            runner.join().unwrap();
            assert!(dropped.load(std::sync::atomic::Ordering::SeqCst));
            let current = state.lock().unwrap();
            assert!(current.active.is_none());
            assert_eq!(current.accepted, 1);
            assert_eq!(current.failed, u64::from(stopped));
            assert_eq!(current.succeeded, u64::from(!stopped));
            try_emit(&output, &summary("send-file-run", &current, true)).unwrap();
            let bytes = output.lock().unwrap();
            let events: Vec<Value> = std::str::from_utf8(&bytes)
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert_eq!(events.len(), 5);
            assert_eq!(events[0]["event"], "job_accepted");
            assert_eq!(events[0]["worker_job_id"], "job-1");
            assert_eq!(events[0]["worker_job_id"], accepted["worker_job_id"]);
            assert_eq!(events[1]["event"], "job_started");
            assert_eq!(events[1]["worker_job_id"], accepted["worker_job_id"]);
            assert_eq!(events[2]["event"], "stop_requested");
            let terminal = &events[3];
            assert_eq!(terminal, current.last_job.as_ref().unwrap());
            assert_eq!(terminal["worker_job_id"], accepted["worker_job_id"]);
            assert_eq!(terminal["job_id"], "client-file");
            assert_eq!(terminal["run_id"], "send-file-run");
            assert_eq!(terminal["schema_version"], 3);
            assert_eq!(terminal["event"], "job_finished");
            assert_eq!(
                terminal["state"],
                if stopped { "failed" } else { "succeeded" }
            );
            assert_eq!(terminal["ok"], !stopped);
            if !stopped {
                assert_eq!(terminal["error"], Value::Null);
            }
            assert_eq!(
                terminal["result"],
                json!({"file_bytes": size, "bytes_written": if stopped {call * 4096} else {size}})
            );
            if stopped {
                assert_eq!(terminal["error"]["code"], "stopped_by_request");
                assert_eq!(terminal["exit_code"], 3);
            }
            assert_eq!(events[4]["event"], "summary");
            assert_eq!(events[4]["ok"], true);
            assert_eq!(events[4]["exit_code"], 0);
            assert!(terminal.get("tx_hex").is_none());
        }
    }

    #[test]
    fn send_file_stop_before_runner_starts_emits_one_failure() {
        let fixture = SendFileFixture::new(4097);
        let state = Arc::new(Mutex::new(State::new()));
        let (sender, receiver) = mpsc::channel();
        let body =
            json!({"schema_version": 3, "command": "send-file", "arguments": {"path": fixture.0}});
        let output = Arc::new(Mutex::new(Vec::<u8>::new()));
        assert_eq!(
            send_file_http(&state, &sender, &output, "/command", body).0,
            202
        );
        assert_eq!(
            send_file_http(&state, &sender, &output, "/stop", json!({})).0,
            200
        );
        drop(sender);
        // Failing the first write would expose any I/O after this stop.
        let session = SerialSession::new(SendFileTransport {
            fail_write: Some(1),
            fail_flush: None,
            written: 0,
            writes: 0,
            flushes: 0,
            gate: None,
            state: None,
            dropped: None,
        });
        run_jobs(
            session,
            receiver,
            state.clone(),
            output.clone(),
            "send-file-run".into(),
        );
        let current = state.lock().unwrap();
        assert_eq!(current.failed, 1);
        assert_eq!(current.succeeded, 0);
        let terminal = current.last_job.as_ref().unwrap();
        assert_eq!(terminal["event"], "job_finished");
        assert_eq!(terminal["error"]["code"], "stopped_by_request");
        assert_eq!(terminal["result"], json!({"bytes_written": 0}));
        assert_eq!(
            output
                .lock()
                .unwrap()
                .iter()
                .filter(|byte| **byte == b'\n')
                .count(),
            4
        );
    }
}
