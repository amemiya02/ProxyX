//! In-memory session store with bounded size and a single event stream.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use dashmap::DashMap;
use parking_lot::Mutex;
use tokio::sync::mpsc;

use crate::model::{Event, Session, Summary};

/// Captured body bytes kept in memory before the oldest sessions are evicted.
const BODY_BUDGET: u64 = 1024 * 1024 * 1024;

pub struct Store {
    sessions: DashMap<u64, Session>,
    order: Mutex<VecDeque<u64>>,
    next_id: AtomicU64,
    body_bytes: AtomicU64,
    recording: AtomicBool,
    max_sessions: AtomicU64,
    sink: Mutex<Option<mpsc::UnboundedSender<Event>>>,
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

impl Store {
    pub fn new() -> Self {
        Self {
            sessions: DashMap::with_capacity(4096),
            order: Mutex::new(VecDeque::with_capacity(4096)),
            next_id: AtomicU64::new(1),
            body_bytes: AtomicU64::new(0),
            recording: AtomicBool::new(true),
            max_sessions: AtomicU64::new(50_000),
            sink: Mutex::new(None),
        }
    }

    /// Start receiving events. A later call replaces the earlier subscriber.
    pub fn subscribe(&self) -> mpsc::UnboundedReceiver<Event> {
        let (tx, rx) = mpsc::unbounded_channel();
        *self.sink.lock() = Some(tx);
        rx
    }

    fn emit(&self, event: Event) {
        let mut sink = self.sink.lock();
        if let Some(tx) = sink.as_ref()
            && tx.send(event).is_err()
        {
            *sink = None;
        }
    }

    pub fn recording(&self) -> bool {
        self.recording.load(Ordering::Relaxed)
    }

    pub fn set_recording(&self, on: bool) {
        self.recording.store(on, Ordering::Relaxed);
    }

    pub fn set_max_sessions(&self, max: usize) {
        self.max_sessions.store(max.max(100) as u64, Ordering::Relaxed);
    }

    pub fn next_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    pub fn insert(&self, session: Session) {
        let id = session.summary.id;
        let summary = session.summary.clone();
        self.sessions.insert(id, session);
        let evicted = {
            let mut order = self.order.lock();
            order.push_back(id);
            let max = self.max_sessions.load(Ordering::Relaxed) as usize;
            let mut evicted = Vec::new();
            while order.len() > max || self.body_bytes.load(Ordering::Relaxed) > BODY_BUDGET {
                // Never evict the session being inserted.
                if order.len() <= 1 {
                    break;
                }
                let Some(old) = order.pop_front() else { break };
                if let Some((_, s)) = self.sessions.remove(&old) {
                    self.release(&s);
                }
                evicted.push(old);
            }
            evicted
        };
        if !evicted.is_empty() {
            self.emit(Event::Removed(evicted));
        }
        self.emit(Event::Upsert(summary));
    }

    fn release(&self, s: &Session) {
        let n = s.held() as u64;
        self.give_back(n);
    }

    /// Subtract from the byte count without going below zero: a concurrent
    /// update may race with removal.
    fn give_back(&self, n: u64) {
        let mut cur = self.body_bytes.load(Ordering::Relaxed);
        loop {
            match self.body_bytes.compare_exchange_weak(
                cur,
                cur.saturating_sub(n),
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => return,
                Err(now) => cur = now,
            }
        }
    }

    /// Mutate a session and publish its new summary.
    pub fn update(&self, id: u64, f: impl FnOnce(&mut Session)) {
        let summary = {
            let Some(mut entry) = self.sessions.get_mut(&id) else {
                return;
            };
            let before = entry.held();
            f(&mut entry);
            let after = entry.held();
            if after >= before {
                self.body_bytes.fetch_add((after - before) as u64, Ordering::Relaxed);
            } else {
                let n = (before - after) as u64;
                self.give_back(n);
            }
            entry.summary.clone()
        };
        self.emit(Event::Upsert(summary));
    }

    pub fn get<R>(&self, id: u64, f: impl FnOnce(&Session) -> R) -> Option<R> {
        self.sessions.get(&id).map(|s| f(&s))
    }

    pub fn summaries(&self) -> Vec<Summary> {
        let order = self.order.lock();
        order
            .iter()
            .filter_map(|id| self.sessions.get(id).map(|s| s.summary.clone()))
            .collect()
    }

    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    pub fn remove(&self, ids: &[u64]) {
        let mut order = self.order.lock();
        for id in ids {
            if let Some((_, s)) = self.sessions.remove(id) {
                self.release(&s);
            }
        }
        let gone: std::collections::HashSet<u64> = ids.iter().copied().collect();
        order.retain(|id| !gone.contains(id));
        drop(order);
        self.emit(Event::Removed(ids.to_vec()));
    }

    pub fn clear(&self) {
        let mut order = self.order.lock();
        self.sessions.clear();
        order.clear();
        self.body_bytes.store(0, Ordering::Relaxed);
        drop(order);
        self.emit(Event::Cleared);
    }
}
