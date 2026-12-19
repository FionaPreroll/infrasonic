// SPDX-License-Identifier: GPL-3.0-only
//! The phone's side: pair with a TV, connect to it, send requests, mirror its state.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::Arc;

use infrasonic_engine::{Event, Snapshot, Track};
use parking_lot::Mutex;
use rustls::pki_types::ServerName;
use serde::{Deserialize, Serialize};
use tokio::net::TcpStream;
use tokio::sync::{Notify, mpsc};
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::pairing::{Code, PhoneSide};
use crate::wire::{self, Answer, Hello, Message, Request, Secret, State, Wire as _};
use crate::{EqualizerState, Error, Result, VERSIONS, VisualizerState, limits, tls};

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

/// The TV's state as the phone's app sees it: in the engine's types, converted from the
/// protocol's ([`wire::State`]) and within the limits a TV's own state keeps.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TvState {
    pub snapshot: Snapshot,
    pub visualizer: VisualizerState,
    /// Name of the server the TV plays from, if it is connected to one.
    pub server: Option<String>,
    /// The TV's equalizer, once its app reported it (an older app never does).
    pub equalizer: Option<EqualizerState>,
}

impl TvState {
    /// The state the TV sent; what this phone does not know of it stays as in `self`.
    fn received(&self, state: State) -> Self {
        let mut new = Self {
            snapshot: state.snapshot.into_engine(&self.snapshot),
            visualizer: state.visualizer,
            server: state.server,
            equalizer: state.equalizer,
        };
        tame_state(&mut new);
        new
    }
}

/// What the TV reports, for the phone's app.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    /// An event of the TV's engine; [`Connection::state`] is already up to date.
    Event(Event),
    /// The queue or everything changed; read [`Connection::state`].
    State,
    Visualizer(VisualizerState),
    Equalizer(EqualizerState),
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

/// Pair with the TV at `addr` with the code it shows. With `expected`, the id of the TV's key
/// from its pairing link, no other TV is accepted.
pub async fn pair(
    addr: SocketAddr,
    code: &Code,
    phone_name: &str,
    expected: Option<&str>,
) -> Result<PairedTv> {
    timeout(limits::HANDSHAKE_TIME, async {
        let (config, key) = tls::client_config(expected.map(str::to_string))?;
        let mut stream = open(addr, config).await?;
        let (side, message) = PhoneSide::start(code);
        let hello = Hello::Pair {
            version: VERSIONS.oldest,
            newest: Some(VERSIONS.newest),
            name: infrasonic_text::line(phone_name, limits::NAME),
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
) -> Result<(Connection, mpsc::Receiver<Update>)> {
    let (config, _) = tls::client_config(Some(tv.id.clone()))?;
    let (stream, name, state) = timeout(limits::HANDSHAKE_TIME, async {
        let mut stream = open(addr, config).await?;
        let hello = Hello::Hello {
            version: VERSIONS.oldest,
            newest: Some(VERSIONS.newest),
            phone: tv.phone.clone(),
            token: tv.token.clone(),
        };
        wire::write_message(&mut stream, &hello).await?;
        match wire::read_message(&mut stream, limits::FRAME_TO_PHONE).await? {
            Answer::Welcome { version, tv, state } if VERSIONS.contains(version) => {
                Ok((stream, tv, TvState::default().received(state)))
            }
            Answer::Welcome { .. } => Err(Error::Refused(wire::Refusal::Version)),
            other => Err(unexpected(&other)),
        }
    })
    .await??;
    let local = stream.get_ref().0.local_addr()?;
    let peer = stream.get_ref().0.peer_addr()?;
    let mirror = Arc::new(Mutex::new(Mirror {
        name,
        state,
        later: VecDeque::new(),
        loading: false,
    }));
    let more = Arc::new(Notify::new());
    let (requests, to_send) = mpsc::channel(32);
    let (updates, received) = mpsc::channel(limits::UPDATES);
    let task = tokio::spawn(run(stream, to_send, mirror.clone(), more.clone(), updates));
    let connection = Connection {
        requests,
        mirror,
        more,
        local,
        peer,
        task: task.abort_handle(),
        closing: false,
    };
    Ok((connection, received))
}

/// A connection to a TV.
#[derive(Debug)]
pub struct Connection {
    requests: mpsc::Sender<Request>,
    mirror: Arc<Mutex<Mirror>>,
    /// Wakes the writer when a song request may go out of [`Mirror::later`].
    more: Arc<Notify>,
    /// The phone's end of the connection: where the TV reaches the phone.
    local: SocketAddr,
    /// The TV's end, which proved the TV's pinned key.
    peer: SocketAddr,
    task: tokio::task::AbortHandle,
    /// [`Connection::close`]: the requests still waiting go out first.
    closing: bool,
}

impl Drop for Connection {
    fn drop(&mut self) {
        if !self.closing {
            self.task.abort();
        }
    }
}

impl Connection {
    /// End the connection once the requests sent so far are out (dropping it ends it at once).
    pub fn close(mut self) {
        self.closing = true;
    }

    /// Send a request; it fails at once if it breaks the limits or too many wait. A new queue
    /// drops the pieces of an earlier one still waiting; songs added while pieces wait go after
    /// them. A server handed over goes as a TV accepts it ([`wire::ServerHandover::limited`]).
    pub fn send(&self, mut request: Request) -> Result<()> {
        if let Request::UseServer { server } = request {
            request = Request::UseServer {
                server: server.limited(),
            };
        }
        request.check().map_err(Error::Invalid)?;
        let mut mirror = self.mirror.lock();
        match &request {
            Request::Play { .. } | Request::SetQueue { .. } => mirror.later.clear(),
            Request::Enqueue { .. } | Request::EnqueueNext { .. } if !mirror.later.is_empty() => {
                mirror.later.push_back(request);
                return Ok(());
            }
            _ => {}
        }
        let loads = loads_songs(&request);
        self.requests.try_send(request).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => {
                Error::Invalid("too many requests at once".into())
            }
            mpsc::error::TrySendError::Closed(_) => Error::Closed,
        })?;
        // Under the lock: the TV's answer cannot come before.
        mirror.loading |= loads;
        Ok(())
    }

    /// Hand this queue to the TV, at `position` seconds of song `index`, and play it if `play`;
    /// the number of songs the TV gets (see [`pieces`]).
    pub fn hand_over(
        &self,
        ids: &[String],
        index: usize,
        position: f64,
        play: bool,
    ) -> Result<usize> {
        let (now, later, count) = hand_over(ids, index, position, play);
        self.send_pieces(now, later)?;
        Ok(count)
    }

    /// Play this list from song `index`; the number of songs the TV gets (see [`pieces`]).
    pub fn play(&self, ids: &[String], index: usize) -> Result<usize> {
        let (now, later, count) = play(ids, index);
        self.send_pieces(now, later)?;
        Ok(count)
    }

    /// Add songs at the end of the TV's queue, or after its current song if `next`, as many as
    /// the queue takes ([`limits::QUEUE`]); their number.
    pub fn enqueue(&self, ids: &[String], next: bool) -> Result<usize> {
        let room = limits::QUEUE.saturating_sub(self.state().snapshot.queue.len());
        let ids = &ids[..ids.len().min(room)];
        let mut pieces: Vec<Request> = ids
            .chunks(limits::IDS)
            .map(|c| match next {
                true => Request::EnqueueNext { ids: c.to_vec() },
                false => Request::Enqueue { ids: c.to_vec() },
            })
            .collect();
        // Each piece goes right after the current song: the last one first.
        if next {
            pieces.reverse();
        }
        let mut pieces = pieces.into_iter();
        if let Some(first) = pieces.next() {
            self.send(first)?;
        }
        self.mirror.lock().later.extend(pieces);
        self.more.notify_one();
        Ok(ids.len())
    }

    fn send_pieces(&self, now: Vec<Request>, later: Vec<Request>) -> Result<()> {
        for request in now {
            self.send(request)?;
        }
        self.mirror.lock().later.extend(later);
        self.more.notify_one();
        Ok(())
    }

    /// The TV's state as last reported.
    pub fn state(&self) -> TvState {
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

    /// The TV's address: the relay answers it ([`crate::Relay::admit`]).
    pub fn peer_addr(&self) -> SocketAddr {
        self.peer
    }
}

/// Songs before the current one that the TV gets of a long list.
const BEFORE: usize = 100;
/// Songs after the current one in the first piece: the TV looks every song up before it plays
/// a piece, so the first one is short.
const FIRST_AFTER: usize = 100;

/// The pieces of a list for the TV, with song `index` in the first one: up to [`BEFORE`]
/// songs before it, and as many after it as fit into [`limits::QUEUE`]. The first piece
/// ends [`FIRST_AFTER`] songs after the current one, the others carry up to
/// [`limits::IDS`]. Also the current song's place in the first piece.
fn pieces(ids: &[String], index: usize) -> (Vec<&[String]>, usize) {
    let index = index.min(ids.len().saturating_sub(1));
    let from = index.saturating_sub(BEFORE);
    let to = ids.len().min(from + limits::QUEUE);
    let first_end = to.min(index + 1 + FIRST_AFTER);
    let mut out = vec![&ids[from..first_end]];
    out.extend(ids[first_end..to].chunks(limits::IDS));
    out.retain(|p| !p.is_empty());
    (out, index - from)
}

/// The requests that hand a queue to the TV, to send now and later (one by one, each once the
/// TV loaded the one before), and the number of songs.
fn hand_over(
    ids: &[String],
    index: usize,
    position: f64,
    play: bool,
) -> (Vec<Request>, Vec<Request>, usize) {
    let (pieces, start) = pieces(ids, index);
    let Some((first, rest)) = pieces.split_first() else {
        let clear = Request::Command {
            command: wire::Command::Clear,
        };
        return (vec![clear], Vec::new(), 0);
    };
    let mut now = vec![Request::SetQueue {
        ids: first.to_vec(),
        start: start as u32,
        position,
    }];
    if play {
        now.push(Request::Command {
            command: wire::Command::Play,
        });
    }
    let count = pieces.iter().map(|p| p.len()).sum();
    (now, enqueue_pieces(rest), count)
}

/// The same to play a list from its song `index`.
fn play(ids: &[String], index: usize) -> (Vec<Request>, Vec<Request>, usize) {
    let (pieces, start) = pieces(ids, index);
    let Some((first, rest)) = pieces.split_first() else {
        return (Vec::new(), Vec::new(), 0);
    };
    let now = vec![Request::Play {
        ids: first.to_vec(),
        start: start as u32,
    }];
    let count = pieces.iter().map(|p| p.len()).sum();
    (now, enqueue_pieces(rest), count)
}

fn enqueue_pieces(pieces: &[&[String]]) -> Vec<Request> {
    pieces
        .iter()
        .map(|p| Request::Enqueue { ids: p.to_vec() })
        .collect()
}

/// The TV's state on the phone, and the song requests that wait for the TV.
#[derive(Debug)]
struct Mirror {
    name: String,
    state: TvState,
    /// Pieces of a long list: each goes out once the TV loaded the one before, so that the
    /// phone's other requests (pause, next) do not wait behind all of them.
    later: VecDeque<Request>,
    /// A song request went out and the TV has not answered it yet.
    loading: bool,
}

impl Mirror {
    /// The next piece, if the TV is ready for it.
    fn next_piece(&mut self) -> Option<Request> {
        if self.loading {
            return None;
        }
        let piece = self.later.pop_front();
        self.loading = piece.is_some();
        piece
    }
}

fn loads_songs(request: &Request) -> bool {
    matches!(
        request,
        Request::Play { .. }
            | Request::SetQueue { .. }
            | Request::Enqueue { .. }
            | Request::EnqueueNext { .. }
    )
}

impl Mirror {
    fn apply(&mut self, message: Message) -> Option<Update> {
        match message {
            Message::Event { event, status } => {
                let mut status = status.into_engine(&self.state.snapshot);
                tame_snapshot(&mut status);
                let queue = std::mem::take(&mut self.state.snapshot.queue);
                self.state.snapshot = status;
                self.state.snapshot.queue = queue;
                tame_index(&mut self.state.snapshot);
                // One of a newer TV: its status counts, the app hears of it with the next one.
                let mut event = event.into_engine()?;
                match &mut event {
                    Event::TrackChanged(Some(entry)) => tame_track(&mut entry.track),
                    Event::Unplayable { track, .. } => tame_track(track),
                    Event::Error(message) => shown(message, limits::FIELD),
                    // No text of their own: a new event with text has to be tamed here.
                    Event::ResumePoint { .. }
                    | Event::TrackChanged(None)
                    | Event::StateChanged(_)
                    | Event::QueueChanged
                    | Event::Position { .. }
                    | Event::VolumeChanged(_)
                    | Event::RepeatChanged(_)
                    | Event::QueueEnded => {}
                }
                Some(Update::Event(event))
            }
            Message::State { state } => {
                self.state = self.state.received(state);
                self.loading = false;
                Some(Update::State)
            }
            Message::Visualizer { mut state } => {
                tame_visualizer(&mut state);
                self.state.visualizer = state.clone();
                Some(Update::Visualizer(state))
            }
            Message::Equalizer { state } => {
                self.state.equalizer = Some(state.clone());
                Some(Update::Equalizer(state))
            }
            Message::Problem { mut message } => {
                shown(&mut message, limits::FIELD);
                self.loading = false;
                Some(Update::Problem(message))
            }
            Message::Pong | Message::Unknown => None,
        }
    }
}

// What a TV reports is shown and played on the phone: a TV that lies (one the user paired by
// mistake, or a stranger's) must not make the phone hold more than a TV's own limits allow.

fn tame_state(state: &mut TvState) {
    tame_snapshot(&mut state.snapshot);
    tame_index(&mut state.snapshot);
    tame_visualizer(&mut state.visualizer);
    if let Some(server) = &mut state.server {
        shown(server, limits::NAME);
    }
}

/// The queue to [`limits::QUEUE`] songs and every song's texts and ids to their limits, the
/// texts as they may be shown.
fn tame_snapshot(snapshot: &mut Snapshot) {
    if let Some(current) = &mut snapshot.current {
        tame_track(&mut current.track);
    }
    // Just read from the TV, so the queue is not shared yet and this copies nothing.
    let queue = Arc::make_mut(&mut snapshot.queue);
    queue.truncate(limits::QUEUE);
    for e in queue {
        tame_track(&mut e.track);
    }
}

/// No current song past the end of the queue.
fn tame_index(snapshot: &mut Snapshot) {
    if snapshot
        .current_index
        .is_some_and(|i| i >= snapshot.queue.len())
    {
        snapshot.current_index = None;
    }
}

fn tame_track(t: &mut Track) {
    cut_bytes(&mut t.id, limits::ID_LEN);
    for text in [&mut t.title, &mut t.artist, &mut t.album] {
        shown(text, limits::FIELD);
    }
    for id in [&mut t.cover_art, &mut t.album_id, &mut t.artist_id]
        .into_iter()
        .flatten()
    {
        cut_bytes(id, limits::ID_LEN);
    }
    for text in [&mut t.suffix, &mut t.content_type, &mut t.genre]
        .into_iter()
        .flatten()
    {
        shown(text, limits::NAME);
    }
}

fn tame_visualizer(state: &mut VisualizerState) {
    if let Some(preset) = &mut state.preset {
        cut_bytes(preset, limits::ID_LEN);
    }
}

/// `s` as it may be shown ([`infrasonic_text::line`]), at most `max` characters long.
fn shown(s: &mut String, max: usize) {
    *s = infrasonic_text::line(s, max);
}

fn cut_bytes(s: &mut String, max: usize) {
    if s.len() > max {
        let at = (0..=max)
            .rev()
            .find(|i| s.is_char_boundary(*i))
            .unwrap_or(0);
        s.truncate(at);
    }
}

async fn run(
    stream: TlsStream<TcpStream>,
    mut to_send: mpsc::Receiver<Request>,
    mirror: Arc<Mutex<Mirror>>,
    more: Arc<Notify>,
    updates: mpsc::Sender<Update>,
) {
    let (mut rd, mut wr) = tokio::io::split(stream);
    let writer = async {
        let mut ping = tokio::time::interval(limits::PING_EVERY);
        ping.tick().await;
        loop {
            // What the phone asks goes before the pieces still waiting.
            let waiting = to_send.try_recv().ok();
            let request = match waiting.or_else(|| mirror.lock().next_piece()) {
                Some(r) => r,
                None => tokio::select! {
                    r = to_send.recv() => match r {
                        Some(r) => r,
                        None => return Ok(()),
                    },
                    _ = ping.tick() => Request::Ping,
                    _ = more.notified() => continue,
                },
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
                if matches!(u, Update::State | Update::Problem(_)) {
                    more.notify_one();
                }
                // While the app has not caught up, the phone reads nothing more from the TV.
                if updates.send(u).await.is_err() {
                    return Ok(());
                }
            }
        }
    };
    let result: Result<()> = tokio::select! {
        r = writer => r,
        r = reader => r,
    };
    to_send.close();
    let _ = updates
        .send(Update::Closed(result.err().map(|e| e.to_string())))
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: usize) -> Vec<String> {
        (0..n).map(|i| i.to_string()).collect()
    }

    /// (first id, number of ids, start) of each request that carries songs, and if it plays.
    fn shape(requests: &[Request]) -> (Vec<(String, usize, Option<u32>)>, bool) {
        let mut songs = Vec::new();
        let mut play = false;
        for r in requests {
            r.check().expect("within the limits");
            match r {
                Request::SetQueue { ids, start, .. } => {
                    songs.push((ids[0].clone(), ids.len(), Some(*start)))
                }
                Request::Play { ids, start } => {
                    play = true;
                    songs.push((ids[0].clone(), ids.len(), Some(*start)))
                }
                Request::Enqueue { ids } => songs.push((ids[0].clone(), ids.len(), None)),
                Request::Command {
                    command: wire::Command::Play,
                } => play = true,
                other => panic!("{other:?}"),
            }
        }
        (songs, play)
    }

    fn all(r: (Vec<Request>, Vec<Request>, usize)) -> (Vec<Request>, usize) {
        let (mut now, later, count) = r;
        assert!(now.iter().all(|r| !matches!(r, Request::Enqueue { .. })));
        assert!(later.iter().all(|r| matches!(r, Request::Enqueue { .. })));
        now.extend(later);
        (now, count)
    }

    #[test]
    fn a_short_queue_goes_whole() {
        let (r, count) = all(hand_over(&ids(3), 1, 42.0, true));
        assert_eq!(
            r[0],
            Request::SetQueue {
                ids: ids(3),
                start: 1,
                position: 42.0
            }
        );
        assert_eq!(shape(&r), (vec![("0".into(), 3, Some(1))], true));
        assert_eq!(count, 3);
        assert!(!shape(&all(hand_over(&ids(3), 1, 0.0, false)).0).1);
    }

    #[test]
    fn a_long_list_starts_small_and_follows_in_pieces() {
        // Fiona's 8033 songs, the 1201st tapped: 100 before it and all after it.
        let (r, count) = all(play(&ids(8033), 1200));
        let (songs, play) = shape(&r);
        assert!(play);
        assert_eq!(songs[0], ("1100".into(), 201, Some(100)));
        assert_eq!(songs[1], ("1301".into(), 1000, None));
        assert_eq!(songs.last(), Some(&("7301".into(), 732, None)));
        assert_eq!(songs.len(), 8);
        assert_eq!(count, 8033 - 1100);
        assert_eq!(songs.iter().map(|s| s.1).sum::<usize>(), count);
        // Near the start, nothing is lost before the song.
        let (songs, _) = shape(&all(hand_over(&ids(2500), 10, 0.0, false)).0);
        assert_eq!(songs[0], ("0".into(), 111, Some(10)));
        assert_eq!(songs.iter().map(|s| s.1).sum::<usize>(), 2500);
    }

    #[test]
    fn a_list_longer_than_the_tvs_queue_loses_songs_at_its_end() {
        let (r, count) = all(play(&ids(20_000), 500));
        assert_eq!(count, limits::QUEUE);
        let (songs, _) = shape(&r);
        assert_eq!(songs[0].0, "400");
        assert_eq!(songs.iter().map(|s| s.1).sum::<usize>(), limits::QUEUE);
        // A song past the end counts as the last one.
        let (songs, _) = shape(&all(play(&ids(5), 9)).0);
        assert_eq!(songs, vec![("0".into(), 5, Some(4))]);
    }

    #[test]
    fn an_empty_queue_clears_the_tv() {
        assert_eq!(
            hand_over(&[], 0, 0.0, true),
            (
                vec![Request::Command {
                    command: wire::Command::Clear
                }],
                Vec::new(),
                0
            )
        );
        assert_eq!(play(&[], 0), (Vec::new(), Vec::new(), 0));
    }

    #[test]
    fn a_piece_waits_until_the_tv_answered_the_one_before() {
        let mut mirror = Mirror {
            name: String::new(),
            state: TvState::default(),
            later: VecDeque::from([
                Request::Enqueue { ids: ids(1) },
                Request::Enqueue { ids: ids(2) },
            ]),
            loading: true,
        };
        assert_eq!(mirror.next_piece(), None);
        mirror.apply(Message::Problem {
            message: "1 of 1 songs could not be loaded".into(),
        });
        assert_eq!(mirror.next_piece(), Some(Request::Enqueue { ids: ids(1) }));
        assert_eq!(mirror.next_piece(), None);
        mirror.apply(Message::State {
            state: State::default(),
        });
        assert_eq!(mirror.next_piece(), Some(Request::Enqueue { ids: ids(2) }));
    }
}
