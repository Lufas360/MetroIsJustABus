//! Live push hub (research R7, LIV-011, SC-002). Each instance keeps the current vehicles and
//! active trips in memory, re-reads a row when PostgreSQL delivers a `live_changes`
//! notification (sent inside the changing transaction, so only on commit), and broadcasts the
//! change to its Server-Sent Events subscribers. A 1-second tick turns vehicles "position
//! unknown" when no telemetry arrives. Time is passed in (research R10).

use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use chrono::{DateTime, Utc};
use contracts::api::{LiveSnapshot, LiveTrip, TripEnded, VehicleSnapshot};
use serde::Deserialize;
use sqlx::{PgPool, postgres::PgListener};
use tokio::sync::broadcast;

use super::{rules::is_stale, store};

/// The notification channel written by [`store::notify`].
pub const CHANNEL: &str = "live_changes";
/// How often silent vehicles are checked; with NFR-12's 10 s freshness the unknown transition
/// arrives by 31 s after `recorded_at`, inside SC-002's 40 s.
pub const TICK: Duration = Duration::from_secs(1);
/// Broadcast buffer per instance; a subscriber further behind gets a new snapshot.
pub const BUFFER: usize = 1024;
/// Concurrent streams per instance (contracts/http-api.md): ten times NFR-12's 100 passengers.
pub const STREAM_LIMIT: usize = 1000;
/// Concurrent streams per client address, so one client cannot take every slot (research R7).
pub const PER_ADDRESS_LIMIT: usize = 50;

/// One message of the live stream (contracts/http-api.md, SSE events).
#[derive(Debug, Clone, PartialEq)]
pub enum LiveEvent {
    Snapshot(LiveSnapshot),
    Vehicle(VehicleSnapshot),
    Trip(LiveTrip),
    TripEnded(TripEnded),
}

impl LiveEvent {
    /// The SSE `event:` name.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Snapshot(_) => "snapshot",
            Self::Vehicle(_) => "vehicle",
            Self::Trip(_) => "trip",
            Self::TripEnded(_) => "trip_ended",
        }
    }

    /// The SSE `data:` object.
    pub fn data(&self) -> serde_json::Value {
        match self {
            Self::Snapshot(snapshot) => serde_json::to_value(snapshot),
            Self::Vehicle(vehicle) => serde_json::to_value(vehicle),
            Self::Trip(trip) => serde_json::to_value(trip),
            Self::TripEnded(ended) => serde_json::to_value(ended),
        }
        .expect("live types serialise")
    }
}

/// Why a subscription was refused (`503 live_unavailable`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    NotLoaded,
    Full,
    /// The client address already holds its maximum of open streams (`429`).
    TooManyFromAddress,
}

/// Open streams, in total and per client address.
#[derive(Default)]
struct Slots {
    total: usize,
    per_address: HashMap<String, usize>,
}

#[derive(Default)]
struct State {
    vehicles: BTreeMap<String, VehicleSnapshot>,
    trips: BTreeMap<String, LiveTrip>,
}

impl State {
    fn snapshot(&self) -> LiveSnapshot {
        LiveSnapshot {
            vehicles: self.vehicles.values().cloned().collect(),
            trips: self.trips.values().cloned().collect(),
        }
    }
}

struct Inner {
    state: Mutex<State>,
    sender: broadcast::Sender<LiveEvent>,
    loaded: AtomicBool,
    listening: AtomicBool,
    slots: Mutex<Slots>,
    stream_limit: usize,
    per_address_limit: usize,
}

/// Shared by the routes, the listener and the tick; cheap to clone.
#[derive(Clone)]
pub struct Hub(Arc<Inner>);

impl Default for Hub {
    fn default() -> Self {
        Self::new(STREAM_LIMIT, BUFFER)
    }
}

#[derive(Deserialize)]
struct Change {
    kind: String,
    id: String,
}

impl Hub {
    pub fn new(stream_limit: usize, buffer: usize) -> Self {
        let (sender, _) = broadcast::channel(buffer);
        Self(Arc::new(Inner {
            state: Mutex::default(),
            sender,
            loaded: AtomicBool::new(false),
            listening: AtomicBool::new(false),
            slots: Mutex::default(),
            stream_limit,
            per_address_limit: PER_ADDRESS_LIMIT,
        }))
    }

    /// The same hub with another per-address limit (tests).
    pub fn with_per_address_limit(self, limit: usize) -> Self {
        let inner =
            Arc::try_unwrap(self.0).unwrap_or_else(|_| panic!("set before sharing the hub"));
        Self(Arc::new(Inner {
            per_address_limit: limit,
            ..inner
        }))
    }

    fn slots(&self) -> MutexGuard<'_, Slots> {
        self.0
            .slots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn is_loaded(&self) -> bool {
        self.0.loaded.load(Ordering::SeqCst)
    }

    /// True while the listener holds a connection that LISTENs on [`CHANNEL`].
    pub fn is_listening(&self) -> bool {
        self.0.listening.load(Ordering::SeqCst)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Sends while the state lock is held, so a subscription taken under the same lock sees
    /// either the old state and this event, or the new state and not this event.
    fn send(&self, _state: &MutexGuard<'_, State>, event: LiveEvent) {
        // No receiver is not an error: nobody is watching.
        let _ = self.0.sender.send(event);
    }

    /// Replaces the whole state from the database and sends a `snapshot` (start, and after a
    /// listener reconnect, when notifications may have been missed).
    pub async fn reload(&self, db: &PgPool, now: DateTime<Utc>) -> Result<(), sqlx::Error> {
        self.reload_with(db, now, || async {}).await
    }

    /// [`Hub::reload`], running `between` after the vehicles are read and before the trips are.
    /// Tests use it to commit a concurrent change at that point.
    #[doc(hidden)]
    pub async fn reload_with<F, Fut>(
        &self,
        db: &PgPool,
        now: DateTime<Utc>,
        between: F,
    ) -> Result<(), sqlx::Error>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = ()>,
    {
        // One read transaction, as the network reads do: both halves of the snapshot see the
        // same committed state (André's review of #66, 2026-11-30).
        let mut tx = db.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let vehicles = store::list_vehicles(&mut tx, now).await?;
        between().await;
        let trips = store::list_live_trips(&mut tx).await?;
        tx.commit().await?;
        let mut state = self.state();
        state.vehicles = vehicles
            .into_iter()
            .map(|v| (v.vehicle_id.clone(), v))
            .collect();
        state.trips = trips
            .into_iter()
            .map(|t| (t.dated_trip_id.clone(), t))
            .collect();
        let snapshot = LiveEvent::Snapshot(state.snapshot());
        self.send(&state, snapshot);
        self.0.loaded.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// Applies one `live_changes` payload by re-reading the changed row.
    pub async fn apply(
        &self,
        db: &PgPool,
        payload: &str,
        now: DateTime<Utc>,
    ) -> Result<(), sqlx::Error> {
        let Ok(change) = serde_json::from_str::<Change>(payload) else {
            tracing::warn!(payload, "ignoring a malformed live_changes notification");
            return Ok(());
        };
        let mut conn = db.acquire().await?;
        match change.kind.as_str() {
            "vehicle" => {
                let vehicle = store::vehicle_snapshot(&mut conn, &change.id, now).await?;
                let mut state = self.state();
                if let Some(vehicle) = vehicle
                    && state.vehicles.get(&change.id) != Some(&vehicle)
                {
                    state.vehicles.insert(change.id, vehicle.clone());
                    self.send(&state, LiveEvent::Vehicle(vehicle));
                }
            }
            "trip" => {
                let trip = store::live_trip_state(&mut conn, &change.id).await?;
                let on_trip = store::vehicles_on_trip(&mut conn, &change.id, now).await?;
                let mut state = self.state();
                let changed = match trip {
                    Some((trip, true, _)) if state.trips.get(&change.id) != Some(&trip) => {
                        state.trips.insert(change.id, trip.clone());
                        self.send(&state, LiveEvent::Trip(trip));
                        true
                    }
                    Some((_, false, Some(ended_reason)))
                        if state.trips.remove(&change.id).is_some() =>
                    {
                        let ended = TripEnded {
                            dated_trip_id: change.id,
                            ended_reason,
                        };
                        self.send(&state, LiveEvent::TripEnded(ended));
                        true
                    }
                    _ => false,
                };
                // A delay change, an activation or an end is sent again for every vehicle on
                // that trip, even if nothing else about it changed (contracts/http-api.md).
                if changed {
                    for vehicle in on_trip {
                        state
                            .vehicles
                            .insert(vehicle.vehicle_id.clone(), vehicle.clone());
                        self.send(&state, LiveEvent::Vehicle(vehicle));
                    }
                }
            }
            other => tracing::warn!(kind = other, "ignoring an unknown live_changes kind"),
        }
        Ok(())
    }

    /// Marks vehicles whose position became more than 30 s old and sends each once.
    pub fn tick(&self, now: DateTime<Utc>) {
        let mut state = self.state();
        let turned: Vec<VehicleSnapshot> = state
            .vehicles
            .values_mut()
            .filter(|v| !v.stale && is_stale(v.recorded_at, now))
            .map(|v| {
                v.stale = true;
                v.clone()
            })
            .collect();
        for vehicle in turned {
            self.send(&state, LiveEvent::Vehicle(vehicle));
        }
    }

    /// A new stream for `address`: its first event is the current snapshot. Refused when the
    /// state is not loaded, when the address holds its maximum of streams (logged with the
    /// address), or when the instance is full.
    pub fn subscribe(&self, address: &str) -> Result<Subscription, Refused> {
        if !self.is_loaded() {
            return Err(Refused::NotLoaded);
        }
        {
            let mut slots = self.slots();
            let held = slots.per_address.get(address).copied().unwrap_or(0);
            if held >= self.0.per_address_limit {
                tracing::warn!(
                    address,
                    open = held,
                    "live stream refused: too many from this address"
                );
                return Err(Refused::TooManyFromAddress);
            }
            if slots.total >= self.0.stream_limit {
                return Err(Refused::Full);
            }
            slots.total += 1;
            *slots.per_address.entry(address.to_owned()).or_default() += 1;
        }
        let (receiver, snapshot) = self.receiver_and_snapshot();
        Ok(Subscription {
            hub: self.clone(),
            address: address.to_owned(),
            receiver,
            pending: Some(LiveEvent::Snapshot(snapshot)),
        })
    }

    fn receiver_and_snapshot(&self) -> (broadcast::Receiver<LiveEvent>, LiveSnapshot) {
        let state = self.state();
        (self.0.sender.subscribe(), state.snapshot())
    }

    /// Listens forever: reconnects, reloads and resends a snapshot whenever the connection was
    /// lost or the database failed. Never panics; errors are logged and retried.
    pub async fn run(self, db: PgPool) {
        loop {
            let mut listener = match PgListener::connect_with(&db).await {
                Ok(listener) => listener,
                Err(error) => {
                    tracing::warn!(%error, "live listener cannot connect; retrying");
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    continue;
                }
            };
            if let Err(error) = listener.listen(CHANNEL).await {
                tracing::warn!(%error, "live listener cannot LISTEN; retrying");
                tokio::time::sleep(Duration::from_secs(3)).await;
                continue;
            }
            self.0.listening.store(true, Ordering::SeqCst);
            self.reload_until_done(&db).await;
            loop {
                match listener.try_recv().await {
                    Ok(Some(notification)) => {
                        if let Err(error) =
                            self.apply(&db, notification.payload(), Utc::now()).await
                        {
                            tracing::warn!(%error, "live change not applied; reloading");
                            self.reload_until_done(&db).await;
                        }
                    }
                    // The connection was lost and re-established: changes may have been missed.
                    Ok(None) => self.reload_until_done(&db).await,
                    Err(error) => {
                        tracing::warn!(%error, "live listener failed; reconnecting");
                        break;
                    }
                }
            }
            self.0.listening.store(false, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    async fn reload_until_done(&self, db: &PgPool) {
        while let Err(error) = self.reload(db, Utc::now()).await {
            tracing::warn!(%error, "live state cannot be loaded; retrying");
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    }

    /// Runs [`Hub::tick`] every [`TICK`] forever, on the last loaded state.
    pub async fn run_ticks(self) {
        let mut interval = tokio::time::interval(TICK);
        loop {
            interval.tick().await;
            self.tick(Utc::now());
        }
    }
}

/// One stream's view of the hub. Releases its slot when dropped.
pub struct Subscription {
    hub: Hub,
    address: String,
    receiver: broadcast::Receiver<LiveEvent>,
    pending: Option<LiveEvent>,
}

impl Subscription {
    /// The next event: the snapshot first; after falling behind, a new snapshot instead of the
    /// missed events. `None` only if the hub is gone.
    pub async fn next(&mut self) -> Option<LiveEvent> {
        if let Some(event) = self.pending.take() {
            return Some(event);
        }
        match self.receiver.recv().await {
            Ok(event) => Some(event),
            Err(broadcast::error::RecvError::Lagged(_)) => {
                let (receiver, snapshot) = self.hub.receiver_and_snapshot();
                self.receiver = receiver;
                Some(LiveEvent::Snapshot(snapshot))
            }
            Err(broadcast::error::RecvError::Closed) => None,
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let mut slots = self.hub.slots();
        slots.total = slots.total.saturating_sub(1);
        if let Some(held) = slots.per_address.get_mut(&self.address) {
            *held -= 1;
            if *held == 0 {
                slots.per_address.remove(&self.address);
            }
        }
    }
}
