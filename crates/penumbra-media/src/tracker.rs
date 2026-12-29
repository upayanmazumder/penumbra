//! The MPRIS player tracker.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::time::Duration;

use futures_util::StreamExt;
use penumbra_core::{PlaybackStatus, PlayerCommand, Track};
use tokio::sync::{mpsc, oneshot};
use zbus::fdo::DBusProxy;
use zbus::message::Type as MessageType;
use zbus::{Connection, MatchRule, Message, MessageStream, OwnedVariant};

use crate::MPRIS_PREFIX;
use crate::error::MediaError;
use crate::metadata::{parse_status, parse_track};
use crate::rules::{CompiledRules, PlayerRules};
use crate::select::{Candidate, choose};

const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";
const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";
const DBUS_NAME: &str = "org.freedesktop.DBus";
const CALL_TIMEOUT: Duration = Duration::from_secs(3);
const EVENT_QUEUE: usize = 32;
/// Some players miss `PropertiesChanged` on a track change. The tracker rereads the
/// playing player at this interval.
const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// A change of the active player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaEvent {
    /// The track of the active player. `None` means that no player is active or that the
    /// active player has no track.
    Active(Option<Track>),
    /// The playback status of the active player. It is `Stopped` without an active player.
    Status(PlaybackStatus),
}

type Request = (PlayerCommand, oneshot::Sender<Result<(), MediaError>>);

/// Sends commands to the active player.
#[derive(Debug, Clone)]
pub struct MediaHandle {
    requests: mpsc::Sender<Request>,
}

impl MediaHandle {
    /// Sends a command to the active player.
    ///
    /// Returns [`MediaError::NoPlayer`] when no player exists that the rules allow.
    pub async fn command(&self, command: PlayerCommand) -> Result<(), MediaError> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send((command, reply))
            .await
            .map_err(|_| MediaError::Closed)?;
        answer.await.map_err(|_| MediaError::Closed)?
    }
}

/// Starts tracking the MPRIS players on `conn`.
///
/// The returned receiver gets the events of the active player. The task stops when the receiver
/// is dropped or the connection closes. The first events describe the state at startup.
pub async fn spawn(
    conn: Connection,
    rules: PlayerRules,
) -> Result<(MediaHandle, mpsc::Receiver<MediaEvent>), MediaError> {
    let rules = CompiledRules::new(&rules)?;
    let owners = MessageStream::for_match_rule(
        MatchRule::builder()
            .msg_type(MessageType::Signal)
            .sender(DBUS_NAME)
            .interface(DBUS_NAME)
            .member("NameOwnerChanged")
            .arg0ns("org.mpris.MediaPlayer2")
            .build()?,
        &conn,
        None,
    )
    .await?;
    let changes = MessageStream::for_match_rule(
        MatchRule::builder()
            .msg_type(MessageType::Signal)
            .interface(PROPERTIES_IFACE)
            .member("PropertiesChanged")
            .path(MPRIS_PATH)
            .arg(0, PLAYER_IFACE)
            .build()?,
        &conn,
        None,
    )
    .await?;

    let (events, receiver) = mpsc::channel(EVENT_QUEUE);
    let (requests, commands) = mpsc::channel(8);
    let mut tracker = Tracker::new(conn, rules, events);
    tracker.discover().await?;
    tracker.publish().await;
    tokio::spawn(tracker.run(owners, changes, commands));
    Ok((MediaHandle { requests }, receiver))
}

#[derive(Debug)]
struct Player {
    owner: String,
    status: PlaybackStatus,
    track: Option<Track>,
    rank: Option<usize>,
    started: u64,
}

struct Tracker {
    conn: Connection,
    rules: CompiledRules,
    events: mpsc::Sender<MediaEvent>,
    /// Players that the rules allow, by bus name.
    players: BTreeMap<String, Player>,
    counter: u64,
    active: Option<String>,
    sent_track: Option<Track>,
    sent_status: PlaybackStatus,
    closed: bool,
}

impl Tracker {
    fn new(conn: Connection, rules: CompiledRules, events: mpsc::Sender<MediaEvent>) -> Self {
        Self {
            conn,
            rules,
            events,
            players: BTreeMap::new(),
            counter: 0,
            active: None,
            sent_track: None,
            sent_status: PlaybackStatus::Stopped,
            closed: false,
        }
    }

    async fn run(
        mut self,
        mut owners: MessageStream,
        mut changes: MessageStream,
        mut commands: mpsc::Receiver<Request>,
    ) {
        let mut poll = tokio::time::interval(POLL_INTERVAL);
        poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        while !self.closed {
            tokio::select! {
                _ = poll.tick() => self.poll().await,
                message = owners.next() => match message {
                    Some(Ok(message)) => self.on_owner_changed(&message).await,
                    Some(Err(error)) => tracing::debug!(%error, "bad NameOwnerChanged message"),
                    None => break,
                },
                message = changes.next() => match message {
                    Some(Ok(message)) => self.on_properties_changed(&message).await,
                    Some(Err(error)) => tracing::debug!(%error, "bad PropertiesChanged message"),
                    None => break,
                },
                Some((command, reply)) = commands.recv() => {
                    // The caller may have stopped waiting. Nothing is lost then.
                    let _ = reply.send(self.command(command).await);
                }
                () = self.events.closed() => break,
            }
        }
    }

    /// Rereads the active player while it plays.
    async fn poll(&mut self) {
        let Some(name) = self.active.clone() else {
            return;
        };
        if self.players.get(&name).map(|player| player.status) != Some(PlaybackStatus::Playing) {
            return;
        }
        self.refresh(&name).await;
        self.publish().await;
    }

    /// Adds the players that exist now.
    async fn discover(&mut self) -> Result<(), MediaError> {
        let dbus = DBusProxy::new(&self.conn).await?;
        for name in dbus.list_names().await? {
            let name = name.as_str();
            if !name.starts_with(MPRIS_PREFIX) {
                continue;
            }
            match dbus.get_name_owner(name.try_into()?).await {
                Ok(owner) => self.add(name, owner.as_str()).await,
                Err(error) => tracing::debug!(%error, name, "player left during discovery"),
            }
        }
        Ok(())
    }

    async fn on_owner_changed(&mut self, message: &Message) {
        let Ok((name, old, new)) = message.body().deserialize::<(String, String, String)>() else {
            return;
        };
        if !name.starts_with(MPRIS_PREFIX) {
            return;
        }
        if !old.is_empty() {
            self.players.remove(&name);
        }
        if !new.is_empty() {
            self.add(&name, &new).await;
        }
        self.publish().await;
    }

    async fn on_properties_changed(&mut self, message: &Message) {
        let header = message.header();
        let Some(sender) = header.sender().map(|s| s.as_str().to_owned()) else {
            return;
        };
        let body = message.body();
        let Ok((_, changed, invalidated)) =
            body.deserialize::<(String, HashMap<String, OwnedVariant>, Vec<String>)>()
        else {
            return;
        };
        let names: Vec<String> = self
            .players
            .iter()
            .filter(|(_, player)| player.owner == sender)
            .map(|(name, _)| name.clone())
            .collect();
        let stale = invalidated
            .iter()
            .any(|p| p == "PlaybackStatus" || p == "Metadata");
        for name in names {
            if stale {
                self.refresh(&name).await;
            }
            if let Some(status) = changed.get("PlaybackStatus") {
                self.set_status(&name, parse_status(status));
            }
            if let Some(metadata) = changed.get("Metadata") {
                self.set_metadata(&name, metadata);
            }
        }
        self.publish().await;
    }

    /// Adds a player when the rules allow it.
    async fn add(&mut self, name: &str, owner: &str) {
        if self.rules.is_ignored(name) {
            return;
        }
        self.counter += 1;
        let player = Player {
            owner: owner.to_owned(),
            status: PlaybackStatus::Stopped,
            track: None,
            rank: self.rules.rank(name),
            started: self.counter,
        };
        self.players.insert(name.to_owned(), player);
        self.refresh(name).await;
    }

    /// Reads the status and the metadata of a player.
    async fn refresh(&mut self, name: &str) {
        let reply = timed(self.conn.call_method(
            Some(name),
            MPRIS_PATH,
            Some(PROPERTIES_IFACE),
            "GetAll",
            &(PLAYER_IFACE,),
        ))
        .await;
        let properties = match reply.and_then(|message| {
            Ok(message
                .body()
                .deserialize::<HashMap<String, OwnedVariant>>()?)
        }) {
            Ok(properties) => properties,
            Err(error) => {
                tracing::debug!(%error, name, "cannot read player properties");
                return;
            }
        };
        if let Some(status) = properties.get("PlaybackStatus") {
            self.set_status(name, parse_status(status));
        }
        if let Some(metadata) = properties.get("Metadata") {
            self.set_metadata(name, metadata);
        }
    }

    fn set_metadata(&mut self, name: &str, value: &OwnedVariant) {
        let Some(player) = self.players.get_mut(name) else {
            return;
        };
        let metadata = value
            .try_clone()
            .and_then(HashMap::<String, OwnedVariant>::try_from);
        match metadata {
            Ok(metadata) => player.track = parse_track(name, &metadata),
            Err(error) => tracing::debug!(%error, name, "bad player metadata"),
        }
    }

    fn set_status(&mut self, name: &str, status: PlaybackStatus) {
        let Some(player) = self.players.get_mut(name) else {
            return;
        };
        if status == PlaybackStatus::Playing && player.status != PlaybackStatus::Playing {
            self.counter += 1;
            player.started = self.counter;
        }
        player.status = status;
    }

    /// Picks the active player and sends the events that changed.
    async fn publish(&mut self) {
        let candidates: Vec<Candidate<'_>> = self
            .players
            .iter()
            .map(|(name, player)| Candidate {
                name,
                status: player.status,
                rank: player.rank,
                has_art: player.track.as_ref().is_some_and(|t| t.art_url.is_some()),
                started: player.started,
            })
            .collect();
        let active = choose(&candidates, self.active.as_deref()).map(str::to_owned);
        let (track, status) = match active.as_ref().and_then(|name| self.players.get(name)) {
            Some(player) => (player.track.clone(), player.status),
            None => (None, PlaybackStatus::Stopped),
        };
        self.active = active;
        if track != self.sent_track {
            self.sent_track.clone_from(&track);
            self.send(MediaEvent::Active(track)).await;
        }
        if status != self.sent_status {
            self.sent_status = status;
            self.send(MediaEvent::Status(status)).await;
        }
    }

    async fn send(&mut self, event: MediaEvent) {
        if self.events.send(event).await.is_err() {
            self.closed = true;
        }
    }

    async fn command(&self, command: PlayerCommand) -> Result<(), MediaError> {
        let name = self.active.as_deref().ok_or(MediaError::NoPlayer)?;
        let call = |method: &'static str| {
            self.conn
                .call_method(Some(name), MPRIS_PATH, Some(PLAYER_IFACE), method, &())
        };
        match command {
            PlayerCommand::PlayPause => timed(call("PlayPause")).await?,
            PlayerCommand::Next => timed(call("Next")).await?,
            PlayerCommand::Previous => timed(call("Previous")).await?,
            PlayerCommand::Seek(offset) => {
                timed(self.conn.call_method(
                    Some(name),
                    MPRIS_PATH,
                    Some(PLAYER_IFACE),
                    "Seek",
                    &(offset,),
                ))
                .await?
            }
        };
        Ok(())
    }
}

/// Runs a D-Bus call with [`CALL_TIMEOUT`].
async fn timed<T>(call: impl Future<Output = zbus::Result<T>>) -> Result<T, MediaError> {
    match tokio::time::timeout(CALL_TIMEOUT, call).await {
        Ok(result) => Ok(result?),
        Err(_) => Err(MediaError::Timeout),
    }
}
