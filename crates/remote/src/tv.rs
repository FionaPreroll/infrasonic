// SPDX-License-Identifier: GPL-3.0-only
//! The TV's side: the receiver that paired phones connect to.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::StreamExt as _;
use infrasonic_core::Session;
use infrasonic_engine::Event;
use infrasonic_subsonic::{Auth, Child, Client};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, broadcast, mpsc, oneshot, watch};
use tokio::time::timeout;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

use crate::identity::Identity;
use crate::pairing::{self, Code};
use crate::wire::{self, Answer, Hello, Message, Request, Secret, State, Wire as _};
use crate::{
    EqualizerCommand, EqualizerState, Error, Result, ServerHandover, VERSIONS, Versions,
    VisualizerCommand, VisualizerState, limits, tls,
};

/// What the receiver needs from the TV's app. Called on the receiver's tasks; keep it short.
pub trait Host: Send + Sync + 'static {
    /// The session that plays, if the TV is connected to a server.
    fn session(&self) -> Option<Arc<Session>>;
    fn visualizer(&self) -> VisualizerState;
    fn visualizer_command(&self, command: VisualizerCommand);
    /// A phone changes the equalizer; the app reports the result with
    /// [`Receiver::set_equalizer`].
    fn equalizer_command(&self, command: EqualizerCommand);
    /// Show the visualizer over the whole screen, or the player again.
    fn show_visualizer(&self, on: bool);
    /// A phone puts songs on the TV to play, new ones or its own queue handed over, so that the
    /// app can come to the front.
    fn phone_plays(&self);
    /// The phone `phone` hands the TV a server.
    fn use_server(&self, phone: &str, server: ServerHandover);
    /// The phone `phone` hands the TV its relay for the songs of its local library.
    fn use_library(&self, phone: &str, relay: Client);
    /// The relay of the phone `phone`'s local library, once it handed it.
    fn library(&self, phone: &str) -> Option<Client>;
    /// The receiver changed the pairing code (after wrong codes), or closed pairing (`None`:
    /// a phone paired, or too many wrong codes).
    fn pairing(&self, code: Option<Code>);
    /// A phone was paired, or one connected or went.
    fn phones_changed(&self);
}

/// A phone the TV knows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedPhone {
    pub id: String,
    pub name: String,
    /// SHA-256 of its token (hex); the token itself stays on the phone.
    token_sha256: String,
}

/// Listens for phones while it lives.
pub struct Receiver {
    shared: Arc<Shared>,
    port: u16,
    task: tokio::task::JoinHandle<()>,
}

impl std::fmt::Debug for Receiver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Receiver")
            .field("id", &self.shared.id)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        // The connections are tasks of this one and end with it.
        self.task.abort();
    }
}

struct Shared {
    host: Arc<dyn Host>,
    name: String,
    id: String,
    phones_file: PathBuf,
    phones: Mutex<Vec<PairedPhone>>,
    /// Counts changes of `phones`, so that connections of forgotten phones end.
    phones_changed: watch::Sender<u64>,
    pairing: Mutex<Pairing>,
    /// Ids of the phones connected now, once per connection.
    connected: Mutex<Vec<String>>,
    /// Frames for every connected phone.
    updates: broadcast::Sender<Arc<Frame>>,
    visualizer: Mutex<VisualizerState>,
    equalizer: Mutex<Option<EqualizerState>>,
    handshakes: Arc<Semaphore>,
    /// Connections that have not said who they are yet, by the address they come from.
    strangers: Mutex<HashMap<IpAddr, usize>>,
    /// The same connections in the order they came, each to be told when it has to make room
    /// for a newer one ([`Shared::make_room`]).
    queue: Mutex<VecDeque<oneshot::Sender<()>>>,
    /// One pairing at a time, in the order they came: a phone waits behind one that stalls
    /// instead of being turned away ([`limits::PAIRING_WAIT`]).
    pairing_turn: tokio::sync::Mutex<()>,
    /// The addresses pairing now or waiting for their turn.
    pairing_peers: Mutex<Vec<IpAddr>>,
    connections: Arc<Semaphore>,
}

/// An address's place in [`Shared::pairing_peers`].
struct PairingFrom<'a>(&'a Shared, IpAddr);

impl Drop for PairingFrom<'_> {
    fn drop(&mut self) {
        self.0.pairing_peers.lock().retain(|p| *p != self.1);
    }
}

/// A connection's place in [`Shared::strangers`] until it said who it is.
struct Stranger(Arc<Shared>, IpAddr);

impl Stranger {
    /// `None` if the address has as many connections without a hello as it may.
    fn new(shared: &Arc<Shared>, ip: IpAddr) -> Option<Self> {
        let mut strangers = shared.strangers.lock();
        let n = strangers.entry(ip).or_default();
        if *n >= limits::HANDSHAKES_PER_PEER {
            return None;
        }
        *n += 1;
        Some(Self(shared.clone(), ip))
    }
}

impl Drop for Stranger {
    fn drop(&mut self) {
        let mut strangers = self.0.strangers.lock();
        if let Some(n) = strangers.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                strangers.remove(&self.1);
            }
        }
    }
}

/// A phone's place in [`Shared::connected`] while its connection lasts.
struct Connected<'a>(&'a Shared, String);

impl<'a> Connected<'a> {
    fn new(shared: &'a Shared, phone: &str) -> Self {
        shared.connected.lock().push(phone.to_string());
        shared.host.phones_changed();
        Self(shared, phone.to_string())
    }
}

impl Drop for Connected<'_> {
    fn drop(&mut self) {
        let mut connected = self.0.connected.lock();
        if let Some(i) = connected.iter().position(|p| *p == self.1) {
            connected.swap_remove(i);
        }
        drop(connected);
        self.0.host.phones_changed();
    }
}

#[derive(Default)]
struct Pairing {
    code: Option<Code>,
    wrong: u32,
    wrong_total: u32,
}

impl Receiver {
    /// Listen on `addr` (port 0: any free one). `dir` keeps the TV's key and its phones.
    /// Must be called within a Tokio runtime.
    pub async fn start(
        addr: SocketAddr,
        dir: &Path,
        name: &str,
        host: Arc<dyn Host>,
    ) -> Result<Self> {
        let identity = Identity::load_or_create(&dir.join("tv.key"))?;
        let acceptor = TlsAcceptor::from(tls::server_config(&identity)?);
        let listener = TcpListener::bind(addr).await?;
        let port = listener.local_addr()?.port();
        let phones_file = dir.join("phones.json");
        let phones = crate::load_json(&phones_file).unwrap_or_default();
        let shared = Arc::new(Shared {
            host,
            name: name
                .chars()
                .filter(|c| !c.is_control())
                .take(limits::NAME)
                .collect(),
            id: identity.id().to_string(),
            phones_file,
            phones: Mutex::new(phones),
            phones_changed: watch::Sender::new(0),
            pairing: Mutex::new(Pairing::default()),
            connected: Mutex::default(),
            updates: broadcast::Sender::new(256),
            visualizer: Mutex::new(VisualizerState::default()),
            equalizer: Mutex::default(),
            handshakes: Arc::new(Semaphore::new(limits::HANDSHAKES)),
            strangers: Mutex::default(),
            queue: Mutex::default(),
            pairing_turn: tokio::sync::Mutex::new(()),
            pairing_peers: Mutex::default(),
            connections: Arc::new(Semaphore::new(limits::CONNECTIONS)),
        });
        let task = tokio::spawn(accept(listener, acceptor, shared.clone()));
        Ok(Self { shared, port, task })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The id of the TV's key, which paired phones know it by.
    pub fn id(&self) -> &str {
        &self.shared.id
    }

    /// A new tag to announce the TV with while pairing is closed ([`crate::discovery`]).
    pub fn tag(&self) -> Result<crate::Tag> {
        crate::Tag::new(&self.shared.id)
    }

    /// Let one phone pair with the code returned, to be shown on the TV.
    pub fn open_pairing(&self) -> Result<Code> {
        let code = Code::random()?;
        *self.shared.pairing.lock() = Pairing {
            code: Some(code.clone()),
            ..Pairing::default()
        };
        Ok(code)
    }

    pub fn close_pairing(&self) {
        self.shared.pairing.lock().code = None;
    }

    pub fn phones(&self) -> Vec<PairedPhone> {
        self.shared.phones.lock().clone()
    }

    /// Whether the phone `id` is connected now.
    pub fn is_connected(&self, id: &str) -> bool {
        self.shared.connected.lock().iter().any(|p| p == id)
    }

    /// Forget a phone; it is disconnected and has to pair again.
    pub fn forget(&self, phone: &str) -> Result<()> {
        self.shared.change_phones(|p| p.retain(|p| p.id != phone))
    }

    /// Tell the phones about an event of the TV's engine.
    pub fn engine_event(&self, event: &Event) {
        let s = &self.shared;
        if s.updates.receiver_count() == 0 {
            return;
        }
        let Some(event) = wire::Event::from_engine(event) else {
            return;
        };
        if event == wire::Event::QueueChanged {
            return s.broadcast(&Message::State { state: s.state() });
        }
        let since = event.since();
        let status = s.host.session().map(|s| s.snapshot()).unwrap_or_default();
        let message = Message::Event {
            event,
            status: wire::Snapshot::from_engine(&status, false),
        };
        s.broadcast_since(since, &message);
    }

    /// The equalizer as the TV's app has it now; the phones get it at once.
    pub fn set_equalizer(&self, state: EqualizerState) {
        let state = state.limited();
        let s = &self.shared;
        *s.equalizer.lock() = Some(state.clone());
        if s.updates.receiver_count() > 0 {
            s.broadcast(&Message::Equalizer { state });
        }
    }

    /// The TV started or ended a session: the phones get the whole state.
    pub fn resync(&self) {
        let s = &self.shared;
        if s.updates.receiver_count() > 0 {
            s.broadcast(&Message::State { state: s.state() });
        }
    }
}

async fn accept(listener: TcpListener, acceptor: TlsAcceptor, shared: Arc<Shared>) {
    let mut tick = tokio::time::interval(limits::VISUALIZER_EVERY);
    let mut connections = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            r = listener.accept() => match r {
                Ok((tcp, peer)) => {
                    // Phones are in the home network: not the mobile network, not a tailnet.
                    if !crate::relay::in_home_network(peer.ip()) {
                        continue;
                    }
                    // One device cannot take every place for strangers: the others stay for the
                    // phones.
                    let peer = peer.ip().to_canonical();
                    let Some(stranger) = Stranger::new(&shared, peer) else {
                        continue;
                    };
                    // Every place taken by connections that have not said who they are: the
                    // oldest makes room. A device that adds addresses of its own to take the
                    // places then pushes out only its own connections, while a phone, which
                    // says who it is at once, gets through.
                    let permit = match shared.handshakes.clone().try_acquire_owned() {
                        Ok(permit) => permit,
                        Err(_) if shared.make_room() => {
                            match timeout(limits::MAKE_ROOM_TIME, shared.handshakes.clone().acquire_owned()).await {
                                Ok(Ok(permit)) => permit,
                                _ => continue,
                            }
                        }
                        Err(_) => continue,
                    };
                    let (leave, evicted) = oneshot::channel();
                    {
                        let mut queue = shared.queue.lock();
                        queue.retain(|q| !q.is_closed());
                        queue.push_back(leave);
                    }
                    let _ = tcp.set_nodelay(true);
                    connections.spawn(connection(tcp, peer, acceptor.clone(), shared.clone(), stranger, permit, evicted));
                }
                Err(e) => {
                    tracing::warn!("TV receiver: {e}");
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
            },
            _ = tick.tick() => shared.check_visualizer(),
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
        }
    }
}

/// An encoded message for the phones that speak at least protocol version `since`.
#[derive(Debug)]
struct Frame {
    bytes: Vec<u8>,
    since: u32,
}

/// One connection, from TLS to its end.
async fn connection(
    tcp: TcpStream,
    peer: IpAddr,
    acceptor: TlsAcceptor,
    shared: Arc<Shared>,
    stranger: Stranger,
    handshake: OwnedSemaphorePermit,
    evicted: oneshot::Receiver<()>,
) {
    let known = tokio::select! {
        known = timeout(limits::HANDSHAKE_TIME, shared.handshake(tcp, peer, acceptor)) => known,
        _ = evicted => Ok(Err(Error::Closed)),
    };
    drop(stranger);
    drop(handshake);
    let result = match known {
        Ok(Ok(Some(known))) => shared.serve(known).await,
        Ok(Ok(None)) => Ok(()),
        Ok(Err(e)) => Err(e),
        Err(_) => Err(Error::Timeout),
    };
    if let Err(e) = result {
        tracing::debug!("TV receiver: a phone's connection ended: {e}");
    }
}

type Stream = TlsStream<TcpStream>;

async fn refuse(stream: &mut Stream, reason: wire::Refusal) -> Result<()> {
    wire::write_message(stream, &Answer::Refused { reason }).await
}

/// A known phone that said hello: its connection, its id, the version both speak and its place
/// among the connected phones.
struct Known {
    stream: Stream,
    phone: String,
    version: u32,
    _slot: OwnedSemaphorePermit,
}

impl Shared {
    /// TLS and the first message: a known phone, or a pairing (`None` afterwards).
    async fn handshake(
        &self,
        tcp: TcpStream,
        peer: IpAddr,
        acceptor: TlsAcceptor,
    ) -> Result<Option<Known>> {
        let mut stream = acceptor.accept(tcp).await?;
        let hello: Hello = wire::read_message(&mut stream, limits::FRAME_BEFORE_AUTH).await?;
        // The newest version both speak; a hello of version 1 has no `newest`.
        let agree = |version: u32, newest: Option<u32>| {
            VERSIONS.agree(Versions {
                oldest: version,
                newest: newest.unwrap_or(version),
            })
        };
        match hello {
            Hello::Hello {
                version,
                newest,
                phone,
                token,
            } => {
                let Some(version) = agree(version, newest) else {
                    return refuse(&mut stream, wire::Refusal::Version)
                        .await
                        .map(|()| None);
                };
                if !self.knows(&phone, &token) {
                    refuse(&mut stream, wire::Refusal::UnknownPhone).await?;
                    return Ok(None);
                }
                let Ok(slot) = self.connections.clone().try_acquire_owned() else {
                    refuse(&mut stream, wire::Refusal::Busy).await?;
                    return Ok(None);
                };
                Ok(Some(Known {
                    stream,
                    phone,
                    version,
                    _slot: slot,
                }))
            }
            Hello::Pair {
                version,
                newest,
                name,
                spake,
            } => {
                if agree(version, newest).is_none() {
                    return refuse(&mut stream, wire::Refusal::Version)
                        .await
                        .map(|()| None);
                }
                self.pair(&mut stream, peer, name, &spake).await?;
                Ok(None)
            }
            Hello::Confirm { .. } => Err(Error::Protocol("a confirmation before pairing".into())),
        }
    }

    fn knows(&self, phone: &str, token: &Secret) -> bool {
        let Ok(token) = hex::decode(&token.0) else {
            return false;
        };
        let hash = hex::encode(crate::sha256(&token));
        self.phones
            .lock()
            .iter()
            .any(|p| p.id == phone && crate::same(p.token_sha256.as_bytes(), hash.as_bytes()))
    }

    async fn pair(
        &self,
        stream: &mut Stream,
        peer: IpAddr,
        name: String,
        spake: &str,
    ) -> Result<()> {
        if self.pairing.lock().code.is_none() {
            return refuse(stream, wire::Refusal::PairingClosed).await;
        }
        // Pairings take turns, first come first served; one that stalls holds the turn for
        // [`limits::PAIRING_CONFIRM_TIME`] at most. A device that is pairing already does not
        // queue a second time, so a stranger is at most once ahead of a phone.
        let Some(_pairing) = self.pairing_from(peer) else {
            return refuse(stream, wire::Refusal::Busy).await;
        };
        let Ok(_turn) = timeout(limits::PAIRING_WAIT, self.pairing_turn.lock()).await else {
            return refuse(stream, wire::Refusal::Busy).await;
        };
        let Some(code) = self.pairing.lock().code.clone() else {
            return refuse(stream, wire::Refusal::PairingClosed).await;
        };
        self.pair_with(stream, name, spake, &code).await
    }

    /// Tell the oldest connection that has not said who it is to end; false if there is none.
    fn make_room(&self) -> bool {
        let mut queue = self.queue.lock();
        while let Some(oldest) = queue.pop_front() {
            if oldest.send(()).is_ok() {
                return true;
            }
        }
        false
    }

    /// Note that `peer` is pairing, unless it is already.
    fn pairing_from(&self, peer: IpAddr) -> Option<PairingFrom<'_>> {
        let mut pairing = self.pairing_peers.lock();
        if pairing.contains(&peer) {
            return None;
        }
        pairing.push(peer);
        Some(PairingFrom(self, peer))
    }

    async fn pair_with(
        &self,
        stream: &mut Stream,
        name: String,
        spake: &str,
        code: &Code,
    ) -> Result<()> {
        let phone_message = hex::decode(spake).map_err(|e| Error::Protocol(e.to_string()))?;
        let (answer, proof) = pairing::tv_side(code, &phone_message)?;
        let challenge = Answer::Challenge {
            spake: hex::encode(answer),
        };
        wire::write_message(stream, &challenge).await?;
        let confirm = wire::read_message(stream, limits::FRAME_BEFORE_AUTH);
        let Hello::Confirm { mac } = timeout(limits::PAIRING_CONFIRM_TIME, confirm).await?? else {
            return Err(Error::Protocol("no confirmation".into()));
        };
        let exporter = tls::exporter(stream.get_ref().1)?;
        let mac = hex::decode(mac).map_err(|e| Error::Protocol(e.to_string()))?;
        if !proof.phone_is(&exporter, &mac) {
            self.wrong_code();
            return refuse(stream, wire::Refusal::WrongCode).await;
        }
        if self.phones.lock().len() >= limits::PHONES {
            return refuse(stream, wire::Refusal::TooManyPhones).await;
        }
        let id = hex::encode(crate::random::<16>()?);
        let token: [u8; 32] = crate::random()?;
        self.change_phones(|p| {
            p.push(PairedPhone {
                id: id.clone(),
                name: name.clone(),
                token_sha256: hex::encode(crate::sha256(&token)),
            })
        })?;
        self.pairing.lock().code = None;
        self.host.pairing(None);
        self.host.phones_changed();
        tracing::info!("TV receiver: paired with {name}");
        let paired = Answer::Paired {
            mac: hex::encode(proof.tv_mac(&exporter)),
            phone: id,
            token: Secret(hex::encode(token)),
            tv: self.name.clone(),
        };
        wire::write_message(stream, &paired).await
    }

    /// Count a wrong code: a new code after a few, no pairing after more.
    fn wrong_code(&self) {
        let changed = {
            let mut p = self.pairing.lock();
            p.wrong += 1;
            p.wrong_total += 1;
            if p.wrong_total >= limits::WRONG_CODES {
                p.code = None;
                Some(None)
            } else if p.wrong >= limits::WRONG_CODES_PER_CODE {
                p.wrong = 0;
                p.code = Code::random().ok();
                Some(p.code.clone())
            } else {
                None
            }
        };
        tracing::warn!("TV receiver: a phone tried a wrong pairing code");
        if let Some(code) = changed {
            self.host.pairing(code);
        }
    }

    fn change_phones(&self, f: impl FnOnce(&mut Vec<PairedPhone>)) -> Result<()> {
        let mut phones = self.phones.lock();
        f(&mut phones);
        crate::save_json(&self.phones_file, &*phones)?;
        drop(phones);
        self.phones_changed.send_modify(|n| *n += 1);
        Ok(())
    }

    fn state(&self) -> State {
        let session = self.host.session();
        State {
            snapshot: session.as_ref().map_or_else(wire::Snapshot::default, |s| {
                wire::Snapshot::from_engine(&s.snapshot(), true)
            }),
            visualizer: self.host.visualizer(),
            server: session.map(|s| s.profile_name().to_string()),
            equalizer: self.equalizer.lock().clone(),
        }
    }

    fn broadcast(&self, message: &Message) {
        self.broadcast_since(VERSIONS.oldest, message);
    }

    /// Send to the phones that speak at least version `since`.
    fn broadcast_since(&self, since: u32, message: &Message) {
        match message.encode() {
            Ok(bytes) => {
                let _ = self.updates.send(Arc::new(Frame { bytes, since }));
            }
            Err(e) => tracing::warn!("TV receiver: {e}"),
        }
    }

    fn check_visualizer(&self) {
        if self.updates.receiver_count() == 0 {
            return;
        }
        let now = self.host.visualizer();
        let mut last = self.visualizer.lock();
        if *last != now {
            *last = now.clone();
            drop(last);
            self.broadcast(&Message::Visualizer { state: now });
        }
    }

    /// A known phone, until it goes, is forgotten or breaks a rule.
    async fn serve(&self, known: Known) -> Result<()> {
        let Known {
            stream,
            phone,
            version,
            _slot,
        } = known;
        let phone = phone.as_str();
        let _connected = Connected::new(self, phone);
        let mut updates = self.updates.subscribe();
        let mut phones = self.phones_changed.subscribe();
        let (mut rd, mut wr) = tokio::io::split(stream);
        let welcome = Answer::Welcome {
            version,
            tv: self.name.clone(),
            state: self.state(),
        };
        wire::write_message(&mut wr, &welcome).await?;
        let (replies, mut to_write) = mpsc::channel::<Message>(16);
        let writer = async {
            loop {
                tokio::select! {
                    m = to_write.recv() => match m {
                        Some(m) => wire::write_message(&mut wr, &m).await?,
                        None => return Ok(()),
                    },
                    u = updates.recv() => match u {
                        // Not for the version this phone speaks.
                        Ok(frame) if frame.since > version => {}
                        Ok(frame) => wire::write(&mut wr, &frame.bytes).await?,
                        // Behind: start over from the whole state.
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            let state = Message::State { state: self.state() };
                            wire::write_message(&mut wr, &state).await?;
                        }
                        Err(broadcast::error::RecvError::Closed) => return Ok(()),
                    },
                }
            }
        };
        let reader = async {
            loop {
                let request: Request = timeout(
                    limits::IDLE_TIME,
                    wire::read_message(&mut rd, limits::FRAME_TO_TV),
                )
                .await??;
                if let Some(reply) = self.handle(phone, request).await {
                    replies.send(reply).await.map_err(|_| Error::Closed)?;
                }
            }
        };
        let forgotten = async {
            while phones.changed().await.is_ok() {
                if !self.phones.lock().iter().any(|p| p.id == phone) {
                    break;
                }
            }
        };
        tokio::select! {
            r = writer => r,
            r = reader => r,
            _ = forgotten => Ok(()),
        }
    }

    /// Do what a phone asks; the answer, if there is one besides the change itself.
    async fn handle(&self, phone: &str, request: Request) -> Option<Message> {
        let problem = |message: &str| {
            Some(Message::Problem {
                message: message.to_string(),
            })
        };
        match request {
            Request::Ping => Some(Message::Pong),
            Request::Command { command } => match self.host.session() {
                Some(s) => match command.into_engine() {
                    Some(command) => {
                        s.send(command);
                        None
                    }
                    // A repeat mode of a newer app.
                    None => problem(OLDER),
                },
                None => problem(NO_SERVER),
            },
            Request::Play { ids, start } => {
                self.host.phone_plays();
                self.load(
                    phone,
                    ids,
                    Load::Set {
                        start,
                        position: 0.0,
                        play: true,
                    },
                )
                .await
            }
            Request::SetQueue {
                ids,
                start,
                position,
            } => {
                self.host.phone_plays();
                self.load(
                    phone,
                    ids,
                    Load::Set {
                        start,
                        position,
                        play: false,
                    },
                )
                .await
            }
            Request::Enqueue { ids } => self.load(phone, ids, Load::Append).await,
            Request::EnqueueNext { ids } => self.load(phone, ids, Load::Next).await,
            Request::Visualizer { command } => {
                self.host.visualizer_command(command);
                None
            }
            Request::Equalizer { command } => {
                self.host.equalizer_command(command);
                None
            }
            Request::ShowVisualizer { on } => {
                self.host.show_visualizer(on);
                None
            }
            Request::UseServer { server } => {
                self.host.use_server(phone, server);
                None
            }
            Request::UseLibrary { library } => {
                let relay = Client::builder(&library.url, Auth::ApiKey { key: library.key.0 })
                    .trust_own_certificate(Some(&library.certificate))
                    // The phone's library: its ids are the phone's local ones.
                    .player_ids(true)
                    .build();
                match relay {
                    Ok(relay) => {
                        self.host.use_library(phone, relay);
                        None
                    }
                    Err(e) => problem(&format!("the phone's library: {e}")),
                }
            }
            Request::Unsupported => problem(OLDER),
        }
    }

    /// Ask the server for the songs and put them in the queue; songs of the phone's local
    /// library its relay.
    async fn load(&self, phone: &str, ids: Vec<String>, how: Load) -> Option<Message> {
        let problem = |message: String| Some(Message::Problem { message });
        let Some(session) = self.host.session() else {
            return problem(NO_SERVER.into());
        };
        if matches!(how, Load::Append | Load::Next)
            && session.snapshot().queue.len() + ids.len() > limits::QUEUE
        {
            return problem(format!("the queue holds at most {} songs", limits::QUEUE));
        }
        let client = session.client().clone();
        let library = self.host.library(phone);
        let lookups = ids.iter().cloned().map(|id| {
            let client = client.clone();
            let library = library.clone();
            async move {
                // Handed back and forth, a song of the phone's library may name the phone.
                let id = infrasonic_core::phone_item(&id).map_or(id.as_str(), |(id, _)| id);
                let on_phone = infrasonic_core::is_local(id);
                let from = if on_phone { library? } else { client };
                let mut song = from
                    .get_song(id)
                    .await
                    .inspect_err(|e| tracing::debug!("TV receiver: song {id}: {e}"))
                    .ok()?;
                if on_phone {
                    from_phone(&mut song, phone);
                }
                Some(infrasonic_core::track_from_child(&song))
            }
        });
        let found: Vec<Option<infrasonic_engine::Track>> = futures::stream::iter(lookups)
            .buffered(limits::PARALLEL_LOOKUPS)
            .collect()
            .await;
        let missing = found.iter().filter(|t| t.is_none()).count();
        let tracks: Vec<_> = found.iter().flatten().cloned().collect();
        if !tracks.is_empty() {
            session.send(match how {
                Load::Set {
                    start,
                    position,
                    play,
                } => {
                    // The same song as on the phone, or the next one found.
                    let before = found.iter().take(start as usize).flatten().count();
                    infrasonic_engine::Command::SetQueue {
                        start: before.min(tracks.len() - 1),
                        tracks,
                        position: position.max(0.0),
                        play,
                    }
                }
                Load::Append => infrasonic_engine::Command::Append(tracks),
                Load::Next => infrasonic_engine::Command::InsertNext(tracks),
            });
        }
        (missing > 0).then(|| Message::Problem {
            message: format!("{missing} of {} songs could not be loaded", ids.len()),
        })
    }
}

const NO_SERVER: &str = "the TV is not connected to a server";
/// A request of a newer phone this TV cannot do.
const OLDER: &str = "the TV's app is older than the phone's; update it";

/// The ids of a song of the phone `phone`'s local library as the TV knows them, which name the
/// phone ([`infrasonic_core::on_phone`]): its file, cover and lyrics come from that phone.
fn from_phone(song: &mut Child, phone: &str) {
    let ids = [
        Some(&mut song.id),
        song.cover_art.as_mut(),
        song.album_id.as_mut(),
        song.artist_id.as_mut(),
        song.parent.as_mut(),
    ];
    for id in ids.into_iter().flatten() {
        if infrasonic_core::is_local_item(id) {
            *id = infrasonic_core::on_phone(id, phone);
        }
    }
}

enum Load {
    Set {
        start: u32,
        position: f64,
        play: bool,
    },
    Append,
    Next,
}
