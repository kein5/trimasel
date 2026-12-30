//! `MozcIpcBackend`: a [`ConversionEngine`] over Mozc's session protocol.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use prost::Message;
use trimasel_conversion::{
    AsyncDelay, CandidateId, ConversionEngine, ConversionState, EngineAction, EngineCapabilities,
    EngineError, EngineFlavor, EngineHealth, EngineResult, Key, KeyStroke, SegmentDirection,
    SessionHandle, ZenzExtension, ZenzSettings,
};
use trimasel_platform::{
    IpcTransport, LaunchMode, LaunchSpec, ProcessSupervisor, SupervisorError, TransportError,
};

use crate::local_zenz::{Ranking, promote};
use crate::mapping;
use crate::proto::mozc::commands::{
    CompositionMode, Context, Input, KeyEvent, Output, SessionCommand, input,
    key_event::SpecialKey, output, session_command,
};
use crate::proto::mozc::config::{
    Config,
    config::{HistoryLearningLevel, SessionKeymap},
};
use crate::proto::mozc::ipc::IpcPathInfo;

/// Mozc's IPC protocol version (`ipc/ipc.h`, `IPC_PROTOCOL_VERSION`).
pub const IPC_PROTOCOL_VERSION: u32 = 3;

/// File name of TRIMASEL's launcher helper built from the Mozkey fork.
pub const LAUNCHER_EXE: &str = "trimasel_mozc_launcher.exe";

/// Session-pipe prefix of TRIMASEL's isolated build (patch `0003`).
pub const ISOLATED_PIPE_PREFIX: &str = r"\\.\pipe\trimasel.mozc.";

/// Environment variable that names the verified Zenz model for the server
/// (set from [`MozcBackendConfig::zenz_model`]).
pub const ZENZ_MODEL_ENV: &str = "TRIMASEL_MOZC_ZENZ_MODEL";

/// Settings of one backend instance.
#[derive(Clone, Debug)]
pub struct MozcBackendConfig {
    /// Mozkey (Zenz available) or upstream `google/mozc` (D14).
    pub flavor: EngineFlavor,
    /// Folder that holds `mozc_server.exe` and the launcher.
    pub server_dir: PathBuf,
    /// Isolated Mozc user profile (for example
    /// `%LOCALAPPDATA%\trimasel\profile\mozc`).
    pub profile_dir: PathBuf,
    /// Prefix of the session pipe name; must match the server build.
    pub pipe_prefix: String,
    /// Time limit for one request.
    pub request_timeout: Duration,
    /// Time limit for the server to come up.
    pub startup_timeout: Duration,
    /// Start the server below normal priority (Issue #6 implementation
    /// note; off by default, see the M1 notes).
    pub below_normal_priority: bool,
    /// `MOZC_ZENZ_THREADS` for the Zenz scorer (V3 decision 2: 2 threads).
    pub zenz_threads: Option<u32>,
    /// Zenz settings applied after start.
    pub zenz: ZenzSettings,
    /// Verified Zenz model file (from `trimasel-models`). For upstream Mozc
    /// this enables the separate local scorer. For Mozkey it is passed to the
    /// server as `TRIMASEL_MOZC_ZENZ_MODEL` (Mozkey only). The packaged scorer reads
    /// this variable after the build step in `scripts/prepare-zenz-scorer.ps1`.
    pub zenz_model: Option<PathBuf>,
    /// Host policy for the lifetime of this backend. False forces history
    /// off even if a subsequent settings update requests learning.
    pub history_learning: bool,
}

impl MozcBackendConfig {
    pub fn new(flavor: EngineFlavor, server_dir: PathBuf, profile_dir: PathBuf) -> Self {
        Self {
            flavor,
            server_dir,
            profile_dir,
            pipe_prefix: ISOLATED_PIPE_PREFIX.to_owned(),
            request_timeout: Duration::from_secs(2),
            startup_timeout: Duration::from_secs(30),
            below_normal_priority: false,
            zenz_threads: Some(2),
            zenz: ZenzSettings::default(),
            zenz_model: None,
            history_learning: true,
        }
    }
}

#[derive(Debug)]
struct Session {
    id: u64,
    context: Option<Context>,
    /// Callback requested by the last output, and when it is due.
    pending: Option<(SessionCommand, Instant)>,
    /// The server holds text that is not committed yet.
    composing: bool,
    converted: bool,
    ranking: Option<Ranking>,
    live_due: Option<Instant>,
    // An automatic conversion can be edited without committing it first.
    live_preview: Option<LivePreview>,
}

#[derive(Debug, Default)]
struct LivePreview {
    // Only the first plain Space after a correction starts from this ID.
    corrected_from: Option<CandidateId>,
}

#[derive(Debug)]
struct Running {
    server_pid: u32,
    endpoint: String,
}

/// Mozc / Mozkey session-protocol backend.
///
/// Speaks `commands.proto` with a separate `mozc_server.exe` child process
/// (D9, D14). The same code serves Mozkey and upstream `google/mozc`; only
/// `MozcBackendConfig::flavor` and the server binary differ.
#[derive(Debug)]
pub struct MozcIpcBackend<S: ProcessSupervisor, T: IpcTransport> {
    config: MozcBackendConfig,
    supervisor: S,
    transport: T,
    running: Option<Running>,
    health: EngineHealth,
    sessions: HashMap<u64, Session>,
    next_handle: u64,
}

fn unavailable(e: impl std::fmt::Display) -> EngineError {
    EngineError::Unavailable(e.to_string())
}

fn debounce_millis(delay: Duration) -> u32 {
    u32::try_from(delay.as_millis()).unwrap_or(u32::MAX)
}

fn applied_debounce(delay: Duration) -> Duration {
    Duration::from_millis(u64::from(debounce_millis(delay)))
}

impl<S: ProcessSupervisor, T: IpcTransport> MozcIpcBackend<S, T> {
    pub fn new(mut config: MozcBackendConfig, supervisor: S, transport: T) -> Self {
        if !config.history_learning {
            config.zenz.history = trimasel_conversion::HistoryMode::Off;
            config.zenz.feedback_learning = false;
        }
        if config.flavor == EngineFlavor::Mozkey {
            config.zenz.debounce = config.zenz.debounce.map(applied_debounce);
        } else {
            config.zenz.live_conversion = config.zenz.enabled && config.zenz_model.is_some();
            config.zenz.feedback_learning = false;
        }
        Self {
            config,
            supervisor,
            transport,
            running: None,
            health: EngineHealth::Stopped,
            sessions: HashMap::new(),
            next_handle: 0,
        }
    }

    pub fn config(&self) -> &MozcBackendConfig {
        &self.config
    }

    /// PID of the running `mozc_server.exe`.
    pub fn server_pid(&self) -> Option<u32> {
        self.running.as_ref().map(|r| r.server_pid)
    }

    /// Session pipe in use.
    pub fn endpoint(&self) -> Option<&str> {
        self.running.as_ref().map(|r| r.endpoint.as_str())
    }

    /// PIDs of every process in the supervised group (server, scorer,
    /// `llama-server`, and their console hosts).
    pub fn supervised_pids(&self) -> Vec<u32> {
        self.supervisor.member_pids()
    }

    fn launch_spec(&self) -> LaunchSpec {
        let server = self.config.server_dir.join("mozc_server.exe");
        let mut spec = if cfg!(windows) {
            let mut spec = LaunchSpec::new(
                self.config.server_dir.join(LAUNCHER_EXE),
                LaunchMode::Launcher,
            );
            if self.config.below_normal_priority {
                spec.args.push("--below-normal".into());
            }
            spec.args.push(server.into_os_string());
            spec
        } else {
            let mut spec = LaunchSpec::new(server, LaunchMode::Direct);
            spec.below_normal_priority = self.config.below_normal_priority;
            spec
        };
        // External variables must not change how the bundled server, scorer,
        // or llama-server behave (Issue #6 implementation note).
        spec.env_remove_prefixes = vec![
            "LLAMA_".into(),
            "MOZC_ZENZ_".into(),
            "TRIMASEL_MOZC_".into(),
        ];
        spec.env_set.push((
            "TRIMASEL_MOZC_PROFILE_DIR".into(),
            self.config.profile_dir.clone().into_os_string(),
        ));
        if let Some(n) = self.config.zenz_threads {
            spec.env_set
                .push(("MOZC_ZENZ_THREADS".into(), OsString::from(n.to_string())));
        }
        if self.config.flavor == EngineFlavor::Mozkey
            && let Some(model) = &self.config.zenz_model
        {
            spec.env_set
                .push((ZENZ_MODEL_ENV.into(), model.clone().into_os_string()));
        }
        spec.launch_timeout = self.config.startup_timeout;
        spec
    }

    /// Reads `session.ipc`, which the server writes into its profile when
    /// it starts listening.
    fn read_ipc_info(profile: &Path) -> Option<IpcPathInfo> {
        let name = if cfg!(windows) {
            "session.ipc"
        } else {
            ".session.ipc"
        };
        let bytes = std::fs::read(profile.join(name)).ok()?;
        IpcPathInfo::decode(bytes.as_slice()).ok()
    }

    fn wait_for_endpoint(&self, server_pid: u32) -> EngineResult<String> {
        let start = Instant::now();
        let remaining = || self.config.startup_timeout.saturating_sub(start.elapsed());
        let ping = Input {
            r#type: input::CommandType::NoOperation as i32,
            ..Input::default()
        }
        .encode_to_vec();
        loop {
            if !self.supervisor.is_main_alive() {
                return Err(EngineError::Unavailable(
                    "conversion server exited during startup".into(),
                ));
            }
            if let Some(info) = Self::read_ipc_info(&self.config.profile_dir)
                && info.process_id() == server_pid
            {
                if info.protocol_version() != IPC_PROTOCOL_VERSION {
                    return Err(EngineError::Protocol(format!(
                        "server IPC protocol {} (expected {IPC_PROTOCOL_VERSION})",
                        info.protocol_version()
                    )));
                }
                let endpoint = format!("{}{}.session", self.config.pipe_prefix, info.key());
                match self.transport.round_trip(
                    &endpoint,
                    &ping,
                    Some(server_pid),
                    remaining().min(Duration::from_millis(500)),
                ) {
                    Ok(_) => return Ok(endpoint),
                    Err(TransportError::WrongServer { expected, actual }) => {
                        return Err(EngineError::Unavailable(format!(
                            "pipe collision: {endpoint} is served by process {actual}, not {expected}"
                        )));
                    }
                    Err(_) => {}
                }
            }
            let delay = remaining().min(Duration::from_millis(20));
            if delay.is_zero() {
                return Err(EngineError::Timeout);
            }
            std::thread::sleep(delay);
            if remaining().is_zero() {
                return Err(EngineError::Timeout);
            }
        }
    }

    fn raw_call(&self, input: &Input) -> EngineResult<Output> {
        let running = self
            .running
            .as_ref()
            .ok_or_else(|| EngineError::Unavailable("conversion server not started".into()))?;
        let bytes = input.encode_to_vec();
        let response = self
            .transport
            .round_trip(
                &running.endpoint,
                &bytes,
                Some(running.server_pid),
                self.config.request_timeout,
            )
            .map_err(|e| match e {
                TransportError::Timeout => EngineError::Timeout,
                other => unavailable(other),
            })?;
        let out = Output::decode(response.as_slice())
            .map_err(|e| EngineError::Protocol(e.to_string()))?;
        let code = out
            .error_code
            .map(output::ErrorCode::try_from)
            .transpose()
            .map_err(|_| EngineError::Protocol("Mozc returned an unknown error code".into()))?;
        if code == Some(output::ErrorCode::SessionFailure) {
            return Err(EngineError::Rejected(format!(
                "Mozc returned SESSION_FAILURE for {:?}",
                input.r#type()
            )));
        }
        Ok(out)
    }

    fn call(&mut self, input: &Input) -> EngineResult<Output> {
        let result = self.raw_call(input);
        if let Err(e) = &result
            && self.running.is_some()
            && e.is_backend_failure()
        {
            self.health = EngineHealth::Degraded {
                reason: e.to_string(),
            };
        }
        result
    }

    fn session(&mut self, handle: SessionHandle) -> EngineResult<&mut Session> {
        self.sessions
            .get_mut(&handle.0)
            .ok_or(EngineError::UnknownSession(handle))
    }

    fn session_input(
        &mut self,
        handle: SessionHandle,
        kind: input::CommandType,
    ) -> EngineResult<Input> {
        let s = self.session(handle)?;
        Ok(Input {
            r#type: kind as i32,
            id: Some(s.id),
            context: s.context.clone(),
            ..Input::default()
        })
    }

    fn finish(
        &mut self,
        handle: SessionHandle,
        out: Output,
        convert: bool,
    ) -> EngineResult<ConversionState> {
        let mut state = mapping::conversion_state(&out);
        if convert && self.local_zenz() && self.config.zenz.enabled {
            let delay = self
                .config
                .zenz
                .debounce
                .unwrap_or(Duration::from_millis(700));
            let session = self.session(handle)?;
            session.ranking = Ranking::new(&state, &out, session.context.as_ref(), delay);
            state.async_pending |= session.ranking.is_some();
        }
        let pending = out.callback.and_then(|cb| {
            let command = cb.session_command?;
            let delay = Duration::from_millis(u64::from(cb.delay_millisec.unwrap_or(0)));
            Some((command, Instant::now() + delay))
        });
        let session = self.session(handle)?;
        session.pending = pending;
        session.composing = !state.preedit.segments.is_empty();
        session.converted = state.preedit.focused_segment().is_some();
        Ok(state)
    }

    /// Sends a key or command of a session.
    ///
    /// Mozc drops a session nobody used for an hour and refuses its next
    /// request. A new server session then takes its place and gets the
    /// request, unless that would hide the loss of a composition.
    fn request(
        &mut self,
        handle: SessionHandle,
        mut input: Input,
    ) -> EngineResult<ConversionState> {
        // A new command supersedes the exact candidate snapshot being scored.
        let session = self.session(handle)?;
        session.ranking = None;
        session.live_due = None;
        let convert = input
            .key
            .as_ref()
            .is_some_and(|k| k.special_key() == SpecialKey::Space)
            && !session.converted;
        let mut result = self.call(&input);
        if matches!(result, Err(EngineError::Rejected(_))) {
            use session_command::CommandType as C;
            let discards = input
                .command
                .as_ref()
                .is_some_and(|c| matches!(c.r#type(), C::Revert | C::ResetContext));
            if discards || !self.session(handle)?.composing {
                let id = self.new_server_session()?;
                self.session(handle)?.id = id;
                input.id = Some(id);
                result = self.call(&input);
            }
        }
        self.finish(handle, result?, convert)
    }

    /// Creates a session on the server, in Hiragana mode.
    fn new_server_session(&mut self) -> EngineResult<u64> {
        let out = self.call(&Input {
            r#type: input::CommandType::CreateSession as i32,
            ..Input::default()
        })?;
        let id = out
            .id
            .ok_or_else(|| EngineError::Protocol("CREATE_SESSION returned no id".into()))?;
        if self.sessions.values().any(|session| session.id == id) {
            return Err(EngineError::Protocol(
                "CREATE_SESSION returned an id already in use".into(),
            ));
        }
        let mut on = Self::command(session_command::CommandType::TurnOnIme);
        on.composition_mode = Some(CompositionMode::Hiragana as i32);
        let turned_on = self.call(&Input {
            r#type: input::CommandType::SendCommand as i32,
            id: Some(id),
            command: Some(on),
            ..Input::default()
        });
        if let Err(e) = turned_on {
            if !e.is_backend_failure() {
                let _ = self.delete_server_session(id);
            }
            return Err(e);
        }
        Ok(id)
    }

    fn delete_server_session(&mut self, id: u64) -> EngineResult<()> {
        self.call(&Input {
            r#type: input::CommandType::DeleteSession as i32,
            id: Some(id),
            ..Input::default()
        })?;
        Ok(())
    }

    fn send_key_event(
        &mut self,
        handle: SessionHandle,
        key: KeyEvent,
    ) -> EngineResult<ConversionState> {
        let mut input = self.session_input(handle, input::CommandType::SendKey)?;
        input.key = Some(key);
        self.request(handle, input)
    }

    fn send_command(
        &mut self,
        handle: SessionHandle,
        command: SessionCommand,
    ) -> EngineResult<ConversionState> {
        let mut input = self.session_input(handle, input::CommandType::SendCommand)?;
        input.command = Some(command);
        self.request(handle, input)
    }

    fn command(kind: session_command::CommandType) -> SessionCommand {
        SessionCommand {
            r#type: kind as i32,
            ..SessionCommand::default()
        }
    }

    // Highlight updates Mozc's selected ID without submitting or learning.
    fn highlight_candidate(
        &mut self,
        handle: SessionHandle,
        id: CandidateId,
    ) -> EngineResult<ConversionState> {
        let mut command = Self::command(session_command::CommandType::HighlightCandidate);
        command.id = Some(id.0);
        self.send_command(handle, command)
    }

    fn get_config(&mut self) -> EngineResult<Config> {
        let out = self.call(&Input {
            r#type: input::CommandType::GetConfig as i32,
            ..Input::default()
        })?;
        out.config
            .ok_or_else(|| EngineError::Protocol("GET_CONFIG returned no config".into()))
    }

    fn set_config(&mut self, config: Config) -> EngineResult<()> {
        self.call(&Input {
            r#type: input::CommandType::SetConfig as i32,
            config: Some(config),
            ..Input::default()
        })?;
        Ok(())
    }

    /// Writes TRIMASEL-owned settings into a server config. Fields not named
    /// here keep the server's values.
    fn apply_owned_settings(&self, config: &mut Config, z: &ZenzSettings) {
        config.session_keymap = Some(SessionKeymap::Msime as i32);
        config.history_learning_level = Some(match z.history {
            trimasel_conversion::HistoryMode::Learn => HistoryLearningLevel::DefaultHistory,
            trimasel_conversion::HistoryMode::ReadOnly => HistoryLearningLevel::ReadOnly,
            trimasel_conversion::HistoryMode::Off => HistoryLearningLevel::NoHistory,
        } as i32);
        if self.config.flavor == EngineFlavor::Mozkey {
            // Mozkey enables spelling exceptions when the field is absent.
            // TRIMASEL handles English input before sending keys to Mozkey.
            config.enable_english_input_exceptions = Some(false);
            config.auto_update_english_presets = Some(false);
            config.enable_external_dictionary = Some(false);
            // Use the fork's private default even with a migrated profile.
            config.zenz_live_correction_pipe_name = None;
            // Mozkey turns live conversion, Zenz, and Zenz feedback learning
            // on when the fields are unset (config_handler.cc), so TRIMASEL
            // always sets them explicitly.
            let live = z.live_conversion || z.enabled;
            if live {
                // Mozkey gives punctuation-triggered conversion priority
                // over live conversion when both are set in an old profile.
                config.use_auto_conversion = Some(false);
            }
            config.use_live_conversion = Some(live);
            config.use_zenz_live_correction = Some(z.enabled);
            config.use_zenz_feedback_learning = Some(z.feedback_learning);
            config.use_zenz_feedback_recording = Some(z.feedback_learning);
            config.use_zenz_feedback_reuse = Some(z.feedback_learning);
            config.use_zenz_mozc_history_learning = Some(z.feedback_learning);
            if let Some(d) = z.debounce {
                config.zenz_live_correction_delay_msec = Some(debounce_millis(d));
            }
        }
    }

    fn local_zenz(&self) -> bool {
        self.config.flavor == EngineFlavor::UpstreamMozc && self.config.zenz_model.is_some()
    }

    fn poll_ranking(
        &mut self,
        handle: SessionHandle,
        mut rank: Ranking,
    ) -> EngineResult<Option<ConversionState>> {
        let Some(model) = self.config.zenz_model.as_deref() else {
            return Ok(None);
        };
        let Some(text) = rank.poll(&self.supervisor, &self.config.server_dir, model) else {
            self.session(handle)?.ranking = Some(rank);
            return Ok(None);
        };
        let original_id = rank.original_id;
        let (original, id) = rank.resolve(&text);
        let Some(id) = id else {
            return Ok(Some(original));
        };
        let mut state = self.highlight_candidate(handle, id)?;
        if state.committed.is_none() && state.preedit.text() == text {
            if let Some(list) = state.candidates.as_mut() {
                promote(list, id);
            }
            if let Some(preview) = self.session(handle)?.live_preview.as_mut()
                && original.preedit.text() != text
            {
                preview.corrected_from = original_id;
            }
            state.zenz_applied = true;
        }
        Ok(Some(state))
    }

    fn push_config(&mut self, settings: Option<&ZenzSettings>) -> EngineResult<()> {
        let mut config = self.get_config()?;
        self.apply_owned_settings(&mut config, settings.unwrap_or(&self.config.zenz));
        self.set_config(config)
    }

    fn start_inner(&mut self) -> EngineResult<()> {
        self.supervisor
            .prepare_profile(&self.config.profile_dir)
            .map_err(unavailable)?;

        let spec = self.launch_spec();
        let launched = self.supervisor.launch(&spec).map_err(|e| match e {
            SupervisorError::Timeout => EngineError::Timeout,
            other => unavailable(other),
        })?;
        let endpoint = self.wait_for_endpoint(launched.main_pid)?;
        self.running = Some(Running {
            server_pid: launched.main_pid,
            endpoint,
        });
        self.push_config(None)?;
        Ok(())
    }
}

impl<S: ProcessSupervisor, T: IpcTransport> ConversionEngine for MozcIpcBackend<S, T> {
    fn flavor(&self) -> EngineFlavor {
        self.config.flavor
    }

    fn start(&mut self) -> EngineResult<()> {
        if self.running.is_some() && self.supervisor.is_main_alive() {
            return Ok(());
        }
        self.stop();
        self.health = EngineHealth::Starting;
        match self.start_inner() {
            Ok(()) => {
                self.health = EngineHealth::Ready;
                Ok(())
            }
            Err(e) => {
                self.stop();
                self.health = EngineHealth::Degraded {
                    reason: e.to_string(),
                };
                Err(e)
            }
        }
    }

    fn stop(&mut self) {
        // V3 decision 5: when the server is gone, the scorer and
        // llama-server can stay alive, so the whole group is ended.
        self.supervisor.shutdown();
        self.running = None;
        self.sessions.clear();
        self.health = EngineHealth::Stopped;
    }

    fn health(&self) -> EngineHealth {
        if self.running.is_some() && !self.supervisor.is_main_alive() {
            return EngineHealth::Degraded {
                reason: "conversion server exited".into(),
            };
        }
        self.health.clone()
    }

    fn capabilities(&self) -> EngineCapabilities {
        let mozkey = self.config.flavor == EngineFlavor::Mozkey;
        EngineCapabilities {
            zenz_rescoring: mozkey || self.local_zenz(),
            live_conversion: mozkey || self.local_zenz(),
            kana_kanji: true,
        }
    }

    fn create_session(&mut self) -> EngineResult<SessionHandle> {
        let id = self.new_server_session()?;
        self.next_handle += 1;
        let handle = SessionHandle(self.next_handle);
        self.sessions.insert(
            handle.0,
            Session {
                id,
                context: None,
                pending: None,
                composing: false,
                converted: false,
                ranking: None,
                live_due: None,
                live_preview: None,
            },
        );
        Ok(handle)
    }

    fn delete_session(&mut self, handle: SessionHandle) -> EngineResult<()> {
        let id = self
            .sessions
            .remove(&handle.0)
            .ok_or(EngineError::UnknownSession(handle))?
            .id;
        self.delete_server_session(id)
    }

    fn set_context(
        &mut self,
        handle: SessionHandle,
        preceding_text: &str,
        following_text: &str,
    ) -> EngineResult<()> {
        let s = self.session(handle)?;
        s.ranking = None;
        s.live_due = None;
        s.context = if preceding_text.is_empty() && following_text.is_empty() {
            None
        } else {
            Some(Context {
                preceding_text: Some(preceding_text.to_owned()).filter(|t| !t.is_empty()),
                following_text: Some(following_text.to_owned()).filter(|t| !t.is_empty()),
                ..Context::default()
            })
        };
        Ok(())
    }

    fn send_key(&mut self, handle: SessionHandle, key: KeyStroke) -> EngineResult<ConversionState> {
        let preview = self.session(handle)?.live_preview.take();
        if key == Key::Space.into()
            && let Some(id) = preview.as_ref().and_then(|p| p.corrected_from)
        {
            // The automatic preview already moved Mozc's focus. Start
            // browsing at the original candidate without committing.
            return self.highlight_candidate(handle, id);
        }
        if preview.is_some()
            && matches!(
                key.key,
                Key::Char(_)
                    | Key::Backspace
                    | Key::Delete
                    | Key::Left
                    | Key::Right
                    | Key::Home
                    | Key::End
            )
        {
            // MS-IME Escape returns to the kana composition. Otherwise a
            // printable key would implicitly commit the automatic preview.
            let mut restored =
                self.send_key_event(handle, mapping::key_event(Key::Escape.into()))?;
            if restored.committed.is_some() || restored.preedit.focused_segment().is_some() {
                // The editing key itself has not been sent.
                restored.consumed = false;
                return Ok(restored);
            }
        }
        let mut state = self.send_key_event(handle, mapping::key_event(key))?;
        if self.local_zenz()
            && self.config.zenz.enabled
            && matches!(key.key, Key::Char(_) | Key::Backspace | Key::Delete)
            && state.consumed
            && state.committed.is_none()
            && !state.async_pending
            && state.preedit.focused_segment().is_none()
        {
            let text = state.preedit.text();
            if !text.is_empty()
                && state.preedit.cursor == text.chars().count()
                && state.preedit.cursor <= 64
                && text
                    .chars()
                    .all(|c| matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヶ' | 'ー'))
            {
                let delay = self
                    .config
                    .zenz
                    .debounce
                    .unwrap_or(Duration::from_millis(700));
                let due = Instant::now().checked_add(delay);
                self.session(handle)?.live_due = due;
                state.async_pending = due.is_some();
            }
        }
        Ok(state)
    }

    fn send_action(
        &mut self,
        handle: SessionHandle,
        action: EngineAction,
    ) -> EngineResult<ConversionState> {
        use session_command::CommandType as C;
        if action != EngineAction::Convert {
            self.session(handle)?.live_preview = None;
        }
        match action {
            EngineAction::Convert => self.send_key(handle, Key::Space.into()),
            EngineAction::SelectCandidate(id) => {
                let mut c = Self::command(C::SelectCandidate);
                c.id = Some(id.0);
                self.send_command(handle, c)
            }
            EngineAction::HighlightCandidate(id) => self.highlight_candidate(handle, id),
            EngineAction::Submit => self.send_command(handle, Self::command(C::Submit)),
            EngineAction::Revert => self.send_command(handle, Self::command(C::Revert)),
            EngineAction::ResetContext => {
                self.session(handle)?.context = None;
                self.send_command(handle, Self::command(C::ResetContext))
            }
            EngineAction::MoveSegment(dir) => {
                let key = match dir {
                    SegmentDirection::Left => Key::Left,
                    SegmentDirection::Right => Key::Right,
                };
                self.send_key(handle, key.into())
            }
            EngineAction::ResizeSegment(0) => {
                self.session(handle)?;
                Ok(ConversionState::default())
            }
            EngineAction::ResizeSegment(delta) => {
                // MS-IME keymap: Shift+Left shrinks, Shift+Right extends the
                // focused segment.
                let key = if delta < 0 { Key::Left } else { Key::Right };
                let mut state = ConversionState::default();
                for _ in 0..delta.unsigned_abs() {
                    state = self.send_key(handle, KeyStroke::shifted(key))?;
                }
                Ok(state)
            }
            EngineAction::TransliterateHalfAscii => {
                self.send_key_event(handle, mapping::function_key(SpecialKey::F10))
            }
            EngineAction::TransliterateKatakana => {
                self.send_key_event(handle, mapping::function_key(SpecialKey::F7))
            }
        }
    }

    fn next_async_delay(&self, handle: SessionHandle) -> Option<AsyncDelay> {
        let session = self.sessions.get(&handle.0)?;
        if let Some(due) = session.live_due {
            return Some(due.saturating_duration_since(Instant::now()));
        }
        if let Some(rank) = &session.ranking {
            return Some(rank.delay());
        }
        let (_, due) = session.pending.as_ref()?;
        Some(due.saturating_duration_since(Instant::now()))
    }

    fn poll_async(&mut self, handle: SessionHandle) -> EngineResult<Option<ConversionState>> {
        let session = self.session(handle)?;
        if let Some(due) = session.live_due {
            if due > Instant::now() {
                return Ok(None);
            }
            let state = self.send_key_event(handle, mapping::key_event(Key::Space.into()))?;
            let session = self.session(handle)?;
            session.live_preview = session.converted.then(LivePreview::default);
            if let Some(rank) = &mut session.ranking {
                rank.start_now();
            }
            return Ok(Some(state));
        }
        if let Some(rank) = session.ranking.take() {
            return self.poll_ranking(handle, rank);
        }
        let due = matches!(&session.pending, Some((_, at)) if *at <= Instant::now());
        if !due {
            return Ok(None);
        }
        let (command, _) = session.pending.take().expect("checked above");
        self.send_command(handle, command).map(Some)
    }

    fn zenz(&mut self) -> Option<&mut dyn ZenzExtension> {
        if self.config.flavor == EngineFlavor::Mozkey || self.local_zenz() {
            Some(self)
        } else {
            None
        }
    }

    fn clear_user_history(&mut self) -> EngineResult<()> {
        for session in self.sessions.values_mut() {
            session.ranking = None;
            session.live_due = None;
        }
        // Mozc keeps two learning stores in the isolated profile: the user
        // history (conversion ranking) and the user prediction history.
        // Mozkey's Zenz feedback store stays off by default (Issue #5) and
        // is not reachable through these commands.
        let history = match self.call(&Input {
            r#type: input::CommandType::ClearUserHistory as i32,
            ..Input::default()
        }) {
            Ok(_) => Ok(()),
            Err(e @ EngineError::Rejected(_)) => Err(e),
            Err(e) => return Err(e),
        };
        self.call(&Input {
            r#type: input::CommandType::ClearUserPrediction as i32,
            ..Input::default()
        })?;
        history
    }
}

impl<S: ProcessSupervisor, T: IpcTransport> ZenzExtension for MozcIpcBackend<S, T> {
    fn zenz_settings(&self) -> ZenzSettings {
        self.config.zenz.clone()
    }

    fn apply_zenz_settings(&mut self, settings: &ZenzSettings) -> EngineResult<()> {
        if self.config.flavor != EngineFlavor::Mozkey && !self.local_zenz() {
            return Err(EngineError::Unsupported("Zenz unavailable"));
        }
        let mut effective = settings.clone();
        effective.debounce = effective.debounce.map(applied_debounce);
        if !self.config.history_learning {
            effective.history = trimasel_conversion::HistoryMode::Off;
            effective.feedback_learning = false;
        }
        if self.running.is_some() {
            self.push_config(Some(&effective))?;
        }
        if self.local_zenz() {
            effective.feedback_learning = false;
            effective.live_conversion = effective.enabled;
            for session in self.sessions.values_mut() {
                session.ranking = None;
                session.live_due = None;
            }
        }
        self.config.zenz = effective;
        Ok(())
    }
}

impl<S: ProcessSupervisor, T: IpcTransport> Drop for MozcIpcBackend<S, T> {
    fn drop(&mut self) {
        self.supervisor.shutdown();
    }
}

#[cfg(windows)]
mod windows_impl {
    use super::*;
    use trimasel_platform::windows::{JobObjectSupervisor, NamedPipeTransport};

    /// The Windows v1 backend: Job Object supervision and Named Pipe IPC.
    pub type WindowsMozcBackend = MozcIpcBackend<JobObjectSupervisor, NamedPipeTransport>;

    impl WindowsMozcBackend {
        pub fn windows(config: MozcBackendConfig) -> Self {
            Self::new(config, JobObjectSupervisor::new(), NamedPipeTransport)
        }
    }
}

#[cfg(windows)]
pub use windows_impl::WindowsMozcBackend;

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct NoSupervisor;

    impl ProcessSupervisor for NoSupervisor {
        fn launch(
            &mut self,
            _: &LaunchSpec,
        ) -> Result<trimasel_platform::Launched, SupervisorError> {
            Err(SupervisorError::Launcher("not used in this test".into()))
        }
        fn main_pid(&self) -> Option<u32> {
            None
        }
        fn is_main_alive(&self) -> bool {
            false
        }
        fn member_pids(&self) -> Vec<u32> {
            Vec::new()
        }
        fn shutdown(&mut self) {}
    }

    #[derive(Debug)]
    struct NoTransport;

    impl IpcTransport for NoTransport {
        fn round_trip(
            &self,
            _: &str,
            _: &[u8],
            _: Option<u32>,
            _: Duration,
        ) -> Result<Vec<u8>, TransportError> {
            Err(TransportError::NotFound)
        }
    }

    fn env_of(config: MozcBackendConfig) -> Vec<(OsString, OsString)> {
        MozcIpcBackend::new(config, NoSupervisor, NoTransport)
            .launch_spec()
            .env_set
    }

    fn config(flavor: EngineFlavor) -> MozcBackendConfig {
        MozcBackendConfig::new(flavor, PathBuf::from("bundle"), PathBuf::from("profile"))
    }

    #[test]
    fn verified_model_path_is_passed_to_mozkey_only() {
        let mut c = config(EngineFlavor::Mozkey);
        c.zenz_model = Some(PathBuf::from("models").join("zenz-v3.2-small-Q5_K_M.gguf"));
        let env = env_of(c.clone());
        assert!(
            env.contains(&(
                OsString::from(ZENZ_MODEL_ENV),
                PathBuf::from("models")
                    .join("zenz-v3.2-small-Q5_K_M.gguf")
                    .into_os_string()
            ))
        );

        c.flavor = EngineFlavor::UpstreamMozc;
        assert!(!env_of(c).iter().any(|(k, _)| k == ZENZ_MODEL_ENV));
        assert!(
            !env_of(config(EngineFlavor::Mozkey))
                .iter()
                .any(|(k, _)| k == ZENZ_MODEL_ENV)
        );
    }

    #[test]
    fn both_servers_isolate_the_profile_and_inference_environment() {
        for flavor in [EngineFlavor::Mozkey, EngineFlavor::UpstreamMozc] {
            let mut c = config(flavor);
            c.profile_dir = PathBuf::from("日本語 user").join("profile");
            let profile = c.profile_dir.clone().into_os_string();
            let spec = MozcIpcBackend::new(c, NoSupervisor, NoTransport).launch_spec();
            for inherited in [
                "LLAMA_ARG_MODEL",
                "MOZC_ZENZ_THREADS",
                "TRIMASEL_MOZC_PROFILE_DIR",
                ZENZ_MODEL_ENV,
            ] {
                assert!(
                    spec.env_remove_prefixes
                        .iter()
                        .any(|p| inherited.starts_with(p)),
                    "{flavor:?}: {inherited}"
                );
            }
            assert!(
                spec.env_set
                    .contains(&("TRIMASEL_MOZC_PROFILE_DIR".into(), profile))
            );
            assert!(
                spec.env_set
                    .contains(&("MOZC_ZENZ_THREADS".into(), "2".into()))
            );
        }
    }
}
