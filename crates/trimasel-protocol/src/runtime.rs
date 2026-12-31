//! Runs a [`ProtocolServer`] over a platform [`IpcListener`].
//!
//! Threads: one accepts clients, each connection has a reader (frames into
//! the core) and a writer (frames out of a bounded queue), and one core
//! thread owns the server and the conversion engine. A client that stops
//! reading fills its queue and is disconnected instead of blocking the core.
//! The overlay talks to the core through [`HostHandle`] and receives
//! [`HostEvent`]s.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use trimasel_conversion::{ConversionEngine, EngineAction, KeyStroke};
use trimasel_platform::{IpcListener, IpcStream, TransportError};

use crate::frame::{FrameError, FrameReader, write_frame};
use crate::message::WireMessage;
use crate::server::{ConnId, FieldOpening, HostEvent, Output, ProtocolServer, RetryRevision};

/// Frames queued for one client before it counts as stuck.
const OUTBOX: usize = 256;
/// Events queued for the core before readers wait.
const INBOX: usize = 1024;
/// Time a closing connection gets to receive its last frames before its
/// stream is shut down, even if the client stopped reading.
const CLOSE_GRACE: Duration = Duration::from_secs(2);

/// Overlay input forwarded to the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostCommand {
    Key(KeyStroke),
    /// One fixed keyboard label, never a submit action.
    InsertLiteral(&'static str),
    Action(EngineAction),
    Submit,
    Dismiss,
    Cancel,
    Clear,
    ResendUndelivered,
    DiscardUndelivered,
    /// Apply the button only to the retry list displayed by the overlay.
    AnswerNotice {
        revision: RetryRevision,
        resend: bool,
    },
}

enum Event {
    Accepted(ConnId, Connection),
    Frame(ConnId, Result<String, FrameError>),
    Closed(ConnId),
    Host(Option<FieldOpening>, HostCommand),
    Phrase(FieldOpening, String),
    Shutdown,
}

struct Connection {
    outbox: SyncSender<String>,
    shutdown: Box<dyn Fn() + Send>,
}

impl Connection {
    /// Lets the writer send what is queued, then close the stream. Returns
    /// the shutdown to run if the writer has not finished by
    /// [`CLOSE_GRACE`] (a client that stopped reading blocks it).
    fn finish(self) -> Box<dyn Fn() + Send> {
        drop(self.outbox);
        self.shutdown
    }

    /// Closes the stream now.
    fn abort(self) {
        (self.shutdown)();
    }
}

/// Sends overlay input to the running server. Every method returns `false`
/// once the runtime has stopped.
#[derive(Clone, Debug)]
pub struct HostHandle {
    tx: SyncSender<Event>,
}

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Accepted(id, _) => write!(f, "Accepted({id})"),
            Self::Frame(id, _) => write!(f, "Frame({id})"),
            Self::Closed(id) => write!(f, "Closed({id})"),
            Self::Host(_, c) => write!(f, "Host({c:?})"),
            Self::Phrase(..) => f.write_str("Phrase(..)"),
            Self::Shutdown => f.write_str("Shutdown"),
        }
    }
}

impl HostHandle {
    pub fn send(&self, command: HostCommand) -> bool {
        self.tx.send(Event::Host(None, command)).is_ok()
    }

    /// Drop the command if the displayed field closes before processing.
    pub fn send_for_field(&self, opening: &FieldOpening, command: HostCommand) -> bool {
        self.tx
            .send(Event::Host(Some(opening.clone()), command))
            .is_ok()
    }

    /// The confirmed phrase belongs only to the field that displayed its preview.
    pub fn insert_phrase(&self, opening: FieldOpening, text: String) -> bool {
        self.tx.send(Event::Phrase(opening, text)).is_ok()
    }

    pub fn key(&self, key: KeyStroke) -> bool {
        self.send(HostCommand::Key(key))
    }

    pub fn action(&self, action: EngineAction) -> bool {
        self.send(HostCommand::Action(action))
    }

    pub fn submit(&self) -> bool {
        self.send(HostCommand::Submit)
    }

    pub fn dismiss(&self) -> bool {
        self.send(HostCommand::Dismiss)
    }

    pub fn cancel(&self) -> bool {
        self.send(HostCommand::Cancel)
    }

    pub fn clear(&self) -> bool {
        self.send(HostCommand::Clear)
    }

    pub fn resend_undelivered(&self) -> bool {
        self.send(HostCommand::ResendUndelivered)
    }

    pub fn discard_undelivered(&self) -> bool {
        self.send(HostCommand::DiscardUndelivered)
    }
}

/// A running local-protocol server.
pub struct ServerRuntime {
    endpoint: String,
    host: HostHandle,
    close_listener: Box<dyn Fn() + Send + Sync>,
    accept: Option<JoinHandle<()>>,
    core: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for ServerRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerRuntime")
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

impl ServerRuntime {
    /// Starts serving `listener` with `server`. Returns the runtime and the
    /// overlay events.
    pub fn start<L, E>(listener: L, server: ProtocolServer<E>) -> (Self, Receiver<HostEvent>)
    where
        L: IpcListener,
        E: ConversionEngine + 'static,
    {
        let endpoint = listener.endpoint().to_owned();
        let listener = Arc::new(listener);
        let (tx, rx) = mpsc::sync_channel(INBOX);
        let (events_tx, events_rx) = mpsc::channel();

        let core = std::thread::Builder::new()
            .name("trimasel-ipc-core".into())
            .spawn(move || core_loop(server, rx, events_tx))
            .expect("spawn core thread");

        let accept_listener = Arc::clone(&listener);
        let accept_tx = tx.clone();
        let accept = std::thread::Builder::new()
            .name("trimasel-ipc-accept".into())
            .spawn(move || accept_loop(&*accept_listener, accept_tx))
            .expect("spawn accept thread");

        let runtime = Self {
            endpoint,
            host: HostHandle { tx },
            close_listener: Box::new(move || listener.close()),
            accept: Some(accept),
            core: Some(core),
        };
        (runtime, events_rx)
    }

    /// The endpoint clients connect to.
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Handle for overlay input.
    pub fn host(&self) -> HostHandle {
        self.host.clone()
    }

    /// Stops accepting, ends the open session, closes every connection, and
    /// waits for the accept and core threads.
    pub fn stop(mut self) {
        self.shut_down();
    }

    fn shut_down(&mut self) {
        (self.close_listener)();
        let _ = self.host.tx.send(Event::Shutdown);
        if let Some(t) = self.accept.take() {
            let _ = t.join();
        }
        if let Some(t) = self.core.take() {
            let _ = t.join();
        }
    }
}

impl Drop for ServerRuntime {
    fn drop(&mut self) {
        self.shut_down();
    }
}

fn accept_loop<L: IpcListener>(listener: &L, tx: SyncSender<Event>) {
    let mut next_id: ConnId = 1;
    loop {
        let stream = match listener.accept() {
            Ok(s) => s,
            Err(TransportError::Closed) => return,
            Err(_) => {
                // Transient failure (for example out of pipe instances).
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        let id = next_id;
        next_id += 1;
        let (reader, writer) = match (stream.try_clone(), stream.try_clone()) {
            (Ok(r), Ok(w)) => (r, w),
            _ => {
                stream.shutdown();
                continue;
            }
        };
        let (outbox, queue) = mpsc::sync_channel::<String>(OUTBOX);
        spawn_writer(id, writer, queue);
        let connection = Connection {
            outbox,
            shutdown: Box::new(move || stream.shutdown()),
        };
        // `Accepted` reaches the core before any frame of this connection.
        if tx.send(Event::Accepted(id, connection)).is_err() {
            return;
        }
        spawn_reader(id, reader, tx.clone());
    }
}

fn spawn_writer<S: IpcStream>(id: ConnId, mut stream: S, queue: Receiver<String>) {
    let _ = std::thread::Builder::new()
        .name(format!("trimasel-ipc-w{id}"))
        .spawn(move || {
            for frame in queue {
                if write_frame(&mut stream, &frame).is_err() {
                    break;
                }
            }
            stream.shutdown();
        });
}

fn spawn_reader<S: IpcStream>(id: ConnId, stream: S, tx: SyncSender<Event>) {
    let _ = std::thread::Builder::new()
        .name(format!("trimasel-ipc-r{id}"))
        .spawn(move || {
            let mut reader = FrameReader::new(stream);
            while let Ok(Some(frame)) = reader.next_frame() {
                if tx.send(Event::Frame(id, frame)).is_err() {
                    return;
                }
            }
            let _ = tx.send(Event::Closed(id));
        });
}

/// Open connections and connections being closed.
#[derive(Default)]
struct Links {
    conns: HashMap<ConnId, Connection>,
    /// Shutdowns to run at their deadline (see [`Connection::finish`]).
    closing: Vec<(Instant, Box<dyn Fn() + Send>)>,
}

impl Links {
    fn finish(&mut self, id: ConnId) {
        if let Some(c) = self.conns.remove(&id) {
            self.closing
                .push((Instant::now() + CLOSE_GRACE, c.finish()));
        }
    }

    fn abort(&mut self, id: ConnId) {
        if let Some(c) = self.conns.remove(&id) {
            c.abort();
        }
    }

    /// Shuts down connections whose grace period has passed.
    fn expire(&mut self, now: Instant) {
        self.closing.retain(|(at, shutdown)| {
            if *at <= now {
                shutdown();
                false
            } else {
                true
            }
        });
    }

    fn next_deadline(&self) -> Option<Instant> {
        self.closing.iter().map(|(at, _)| *at).min()
    }
}

fn host_command<E: ConversionEngine>(
    server: &mut ProtocolServer<E>,
    opening: Option<FieldOpening>,
    command: HostCommand,
) -> Output {
    let session = server.active_session();
    if let Some(expected) = opening
        && session.is_none_or(|s| s.opening != expected)
    {
        return Output::default();
    }
    let had_retries = session.is_some_and(|s| !s.undelivered.is_empty());
    if let HostCommand::AnswerNotice { revision, .. } = &command
        && session.is_none_or(|s| &s.retry_revision != revision)
    {
        // The event that invalidated this notice is already queued for the overlay.
        return Output::default();
    }
    let mut out = match command {
        HostCommand::Key(k) => return server.key(k),
        HostCommand::InsertLiteral(text) => return server.insert_literal(text),
        HostCommand::Action(a) => return server.action(a),
        HostCommand::Submit => return server.submit(),
        HostCommand::Dismiss => return server.dismiss(),
        HostCommand::Cancel => return server.cancel(),
        HostCommand::Clear => server.clear(),
        HostCommand::ResendUndelivered | HostCommand::AnswerNotice { resend: true, .. } => {
            server.resend_undelivered()
        }
        HostCommand::DiscardUndelivered | HostCommand::AnswerNotice { resend: false, .. } => {
            server.discard_undelivered()
        }
    };
    if had_retries {
        out.events.push(HostEvent::RetryListCleared);
    }
    out
}

fn core_loop<E: ConversionEngine>(
    mut server: ProtocolServer<E>,
    rx: Receiver<Event>,
    events: mpsc::Sender<HostEvent>,
) {
    let mut links = Links::default();
    loop {
        let now = Instant::now();
        links.expire(now);
        let wake = server
            .next_wakeup(now)
            .into_iter()
            .chain(links.next_deadline())
            .min();
        let event = match wake {
            Some(at) => match rx.recv_timeout(at.saturating_duration_since(now)) {
                Ok(e) => Some(e),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            },
            None => match rx.recv() {
                Ok(e) => Some(e),
                Err(_) => break,
            },
        };
        let now = Instant::now();
        let out = match event {
            None => server.poll(now),
            Some(Event::Accepted(id, c)) => {
                links.conns.insert(id, c);
                server.connect(id, now)
            }
            Some(Event::Frame(id, frame)) => match &frame {
                Ok(line) => server.receive(id, Ok(line), now),
                Err(e) => server.receive(id, Err(e), now),
            },
            Some(Event::Closed(id)) => {
                links.abort(id);
                server.disconnect(id)
            }
            Some(Event::Host(opening, command)) => host_command(&mut server, opening, command),
            Some(Event::Phrase(opening, text)) => {
                if server
                    .active_session()
                    .is_some_and(|s| s.opening == opening)
                {
                    server.insert_literal(&text)
                } else {
                    Output::default()
                }
            }
            Some(Event::Shutdown) => {
                let out = server.shutdown();
                apply(&mut server, &mut links, out, &events);
                break;
            }
        };
        apply(&mut server, &mut links, out, &events);
        // Keep pings and timeouts running while events arrive back to back.
        let now = Instant::now();
        if server.next_wakeup(now).is_some_and(|at| at <= now) {
            let out = server.poll(now);
            apply(&mut server, &mut links, out, &events);
        }
    }
    let ids: Vec<ConnId> = links.conns.keys().copied().collect();
    for id in ids {
        links.finish(id);
    }
    // Give the writers their grace period without delaying the caller.
    if !links.closing.is_empty() {
        let _ = std::thread::Builder::new()
            .name("trimasel-ipc-linger".into())
            .spawn(move || {
                while let Some(at) = links.next_deadline() {
                    std::thread::sleep(at.saturating_duration_since(Instant::now()));
                    links.expire(Instant::now());
                }
            });
    }
}

fn apply<E: ConversionEngine>(
    server: &mut ProtocolServer<E>,
    links: &mut Links,
    out: Output,
    events: &mpsc::Sender<HostEvent>,
) {
    let mut stuck = Vec::new();
    for (id, message) in out.messages {
        if let Some(c) = links.conns.get(&id)
            && c.outbox.try_send(message.encode()).is_err()
            && !stuck.contains(&id)
        {
            stuck.push(id);
        }
    }
    for id in out.disconnect {
        links.finish(id);
    }
    for e in out.events {
        let _ = events.send(e);
    }
    for id in stuck {
        if links.conns.contains_key(&id) {
            links.abort(id);
            let more = server.disconnect(id);
            apply(server, links, more, events);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn closing_connections_are_shut_down_after_the_grace_period() {
        let shut = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&shut);
        let (outbox, _queue) = mpsc::sync_channel(1);
        let mut links = Links::default();
        links.conns.insert(
            7,
            Connection {
                outbox,
                shutdown: Box::new(move || flag.store(true, Ordering::SeqCst)),
            },
        );
        let start = Instant::now();
        links.finish(7);
        assert!(links.conns.is_empty());
        let deadline = links.next_deadline().unwrap();
        assert!(deadline >= start + CLOSE_GRACE);
        links.expire(deadline - Duration::from_millis(1));
        assert!(!shut.load(Ordering::SeqCst));
        links.expire(deadline);
        assert!(shut.load(Ordering::SeqCst));
        assert!(links.next_deadline().is_none());
    }
}
