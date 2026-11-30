// SPDX-License-Identifier: GPL-3.0-only
//! The phone's side: pair with a TV, connect to it, send requests, mirror its state.

use std::net::SocketAddr;
use std::sync::Arc;

use infrasonic_engine::Event;
use parking_lot::Mutex;
use rustls::pki_types::ServerName;
use serde::{Deserialize, Serialize};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::pairing::{Code, PhoneSide};
use crate::wire::{self, Answer, Hello, Message, Request, Secret, State, Wire as _};
use crate::{Error, PROTOCOL_VERSION, Result, VisualizerState, limits, tls};

/// A TV this phone paired with: what it takes to connect again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairedTv {
    /// The id of the TV's key; no other key is accepted.
    pub id: String,
    pub name: String,
    /// The id the TV gave this phone, and its token.
    pub phone: String,
    pub token: Secret,
}

/// What the TV reports, for the phone's app.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    /// An event of the TV's engine; [`Connection::state`] is already up to date.
    Event(Event),
    /// The queue or everything changed; read [`Connection::state`].
    State,
    Visualizer(VisualizerState),
    /// A request of this phone failed.
    Problem(String),
    /// The connection ended, and why if not on purpose.
    Closed(Option<String>),
}

async fn open(addr: SocketAddr, config: Arc<rustls::ClientConfig>) -> Result<TlsStream<TcpStream>> {
    let tcp = TcpStream::connect(addr).await?;
    let _ = tcp.set_nodelay(true);
    let name = ServerName::IpAddress(addr.ip().into());
    Ok(TlsConnector::from(config).connect(name, tcp).await?)
}

fn unexpected(m: &Answer) -> Error {
    match m {
        Answer::Refused { reason } => Error::Refused(*reason),
        _ => Error::Protocol("an unexpected answer".into()),
    }
}

fn unhex(s: &str) -> Result<Vec<u8>> {
    hex::decode(s).map_err(|e| Error::Protocol(e.to_string()))
}

/// Pair with the TV at `addr` with the code it shows.
pub async fn pair(addr: SocketAddr, code: &Code, phone_name: &str) -> Result<PairedTv> {
    timeout(limits::HANDSHAKE_TIME, async {
        let (config, key) = tls::client_config(None)?;
        let mut stream = open(addr, config).await?;
        let (side, message) = PhoneSide::start(code);
        let hello = Hello::Pair {
            version: PROTOCOL_VERSION,
            name: phone_name
                .chars()
                .filter(|c| !c.is_control())
                .take(limits::NAME)
                .collect(),
            spake: hex::encode(message),
        };
        wire::write_message(&mut stream, &hello).await?;
        let proof = match wire::read_message(&mut stream, limits::FRAME_BEFORE_AUTH).await? {
            Answer::Challenge { spake } => side.finish(&unhex(&spake)?)?,
            other => return Err(unexpected(&other)),
        };
        let exporter = tls::exporter(stream.get_ref().1)?;
        let confirm = Hello::Confirm {
            mac: hex::encode(proof.phone_mac(&exporter)),
        };
        wire::write_message(&mut stream, &confirm).await?;
        match wire::read_message(&mut stream, limits::FRAME_BEFORE_AUTH).await? {
            Answer::Paired {
                mac,
                phone,
                token,
                tv,
            } => {
                if !proof.tv_is(&exporter, &unhex(&mac)?) {
                    return Err(Error::Protocol(
                        "the TV could not prove the code; something is in between".into(),
                    ));
                }
                let id = key.seen().ok_or_else(|| Error::Protocol("no key".into()))?;
                Ok(PairedTv {
                    id,
                    name: tv,
                    phone,
                    token,
                })
            }
            other => Err(unexpected(&other)),
        }
    })
    .await?
}

/// Connect to a paired TV. The connection ends when the returned [`Connection`] is dropped;
/// the receiver gets what the TV reports, last [`Update::Closed`].
pub async fn connect(
    addr: SocketAddr,
    tv: &PairedTv,
) -> Result<(Connection, mpsc::UnboundedReceiver<Update>)> {
    let (config, _) = tls::client_config(Some(tv.id.clone()))?;
    let (stream, name, state) = timeout(limits::HANDSHAKE_TIME, async {
        let mut stream = open(addr, config).await?;
        let hello = Hello::Hello {
            version: PROTOCOL_VERSION,
            phone: tv.phone.clone(),
            token: tv.token.clone(),
        };
        wire::write_message(&mut stream, &hello).await?;
        match wire::read_message(&mut stream, limits::FRAME_TO_PHONE).await? {
            Answer::Welcome { version, tv, state } if version == PROTOCOL_VERSION => {
                Ok((stream, tv, state))
            }
            Answer::Welcome { .. } => Err(Error::Refused(wire::Refusal::Version)),
            other => Err(unexpected(&other)),
        }
    })
    .await??;
    let local = stream.get_ref().0.local_addr()?;
    let mirror = Arc::new(Mutex::new(Mirror { name, state }));
    let (requests, to_send) = mpsc::channel(32);
    let (updates, received) = mpsc::unbounded_channel();
    let task = tokio::spawn(run(stream, to_send, mirror.clone(), updates));
    let connection = Connection {
        requests,
        mirror,
        local,
        task: task.abort_handle(),
    };
    Ok((connection, received))
}

/// A connection to a TV.
#[derive(Debug)]
pub struct Connection {
    requests: mpsc::Sender<Request>,
    mirror: Arc<Mutex<Mirror>>,
    /// The phone's end of the connection: where the TV reaches the phone.
    local: SocketAddr,
    task: tokio::task::AbortHandle,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Connection {
    /// Send a request; it fails at once if it breaks the limits or too many wait.
    pub fn send(&self, request: Request) -> Result<()> {
        request.check().map_err(Error::Invalid)?;
        self.requests.try_send(request).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => {
                Error::Invalid("too many requests at once".into())
            }
            mpsc::error::TrySendError::Closed(_) => Error::Closed,
        })
    }

    /// The TV's state as last reported.
    pub fn state(&self) -> State {
        self.mirror.lock().state.clone()
    }

    pub fn tv_name(&self) -> String {
        self.mirror.lock().name.clone()
    }

    pub fn is_open(&self) -> bool {
        !self.requests.is_closed()
    }

    /// The phone's address as the TV sees it, e.g. for the relay.
    pub fn local_addr(&self) -> SocketAddr {
        self.local
    }
}

/// The TV's state on the phone.
#[derive(Debug)]
struct Mirror {
    name: String,
    state: State,
}

impl Mirror {
    fn apply(&mut self, message: Message) -> Option<Update> {
        match message {
            Message::Event { event, status } => {
                let queue = std::mem::take(&mut self.state.snapshot.queue);
                self.state.snapshot = status;
                self.state.snapshot.queue = queue;
                Some(Update::Event(event))
            }
            Message::State { state } => {
                self.state = state;
                Some(Update::State)
            }
            Message::Visualizer { state } => {
                self.state.visualizer = state.clone();
                Some(Update::Visualizer(state))
            }
            Message::Problem { message } => Some(Update::Problem(message)),
            Message::Pong | Message::Unknown => None,
        }
    }
}

async fn run(
    stream: TlsStream<TcpStream>,
    mut to_send: mpsc::Receiver<Request>,
    mirror: Arc<Mutex<Mirror>>,
    updates: mpsc::UnboundedSender<Update>,
) {
    let (mut rd, mut wr) = tokio::io::split(stream);
    let writer = async {
        let mut ping = tokio::time::interval(limits::PING_EVERY);
        ping.tick().await;
        loop {
            let request = tokio::select! {
                r = to_send.recv() => match r {
                    Some(r) => r,
                    None => return Ok(()),
                },
                _ = ping.tick() => Request::Ping,
            };
            wire::write_message(&mut wr, &request).await?;
        }
    };
    let reader = async {
        loop {
            let message: Message = timeout(
                limits::IDLE_TIME,
                wire::read_message(&mut rd, limits::FRAME_TO_PHONE),
            )
            .await??;
            let update = mirror.lock().apply(message);
            if let Some(u) = update {
                let _ = updates.send(u);
            }
        }
    };
    let result: Result<()> = tokio::select! {
        r = writer => r,
        r = reader => r,
    };
    to_send.close();
    let _ = updates.send(Update::Closed(result.err().map(|e| e.to_string())));
}
