//! Timer support (`setTimeout` / `setInterval` / `requestAnimationFrame`)

use std::collections::VecDeque;

use boa_engine::JsValue;
use boa_engine::object::JsObject;
use web_time::{Duration, Instant};

pub(crate) struct Timer {
    pub id: u64,
    pub deadline: Instant,
    /// `Some` for `setInterval` timers, which reschedule themselves.
    pub interval: Option<Duration>,
    pub callback: JsObject,
    pub args: Vec<JsValue>,
    /// Whether it is a `requestAnimationFrame` callback; its one argument is the time of its frame.
    pub frame: bool,
}

#[derive(Default)]
pub(crate) struct TimerQueue {
    next_id: u64,
    timers: Vec<Timer>,
    /// The ones that are due and being run ([`set_due`](Self::set_due)), soonest first: a callback
    /// can still cancel those after it.
    due: VecDeque<Timer>,
    /// How many callbacks were taken out to run, since the page opened.
    calls: u64,
}

impl TimerQueue {
    pub fn add(
        &mut self,
        now: Instant,
        delay: Duration,
        interval: Option<Duration>,
        callback: JsObject,
        args: Vec<JsValue>,
    ) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.timers.push(Timer {
            id,
            deadline: now + delay,
            interval,
            callback,
            args,
            frame: false,
        });
        id
    }

    /// Adds a `requestAnimationFrame` callback, called with the time of its frame.
    pub fn add_frame(
        &mut self,
        now: Instant,
        delay: Duration,
        callback: JsObject,
        timestamp: JsValue,
    ) -> u64 {
        let id = self.add(now, delay, None, callback, vec![timestamp]);
        if let Some(timer) = self.timers.last_mut() {
            timer.frame = true;
        }
        id
    }

    /// Makes `now` the time of the next animation frame: its callbacks are due, with this `timestamp`.
    pub fn frame_at(&mut self, now: Instant, timestamp: &JsValue) {
        for timer in self.timers.iter_mut().filter(|timer| timer.frame) {
            timer.deadline = now;
            timer.args = vec![timestamp.clone()];
        }
    }

    pub fn remove(&mut self, id: u64) {
        self.timers.retain(|timer| timer.id != id);
        self.due.retain(|timer| timer.id != id);
    }

    /// The deadline of the timer which is due soonest (if any)
    pub fn next_deadline(&self) -> Option<Instant> {
        self.timers.iter().map(|timer| timer.deadline).min()
    }

    /// How many callbacks were taken out to run, since the page opened.
    pub fn calls(&self) -> u64 {
        self.calls
    }

    /// Sets the timers that are due at `now` apart to be run one by one ([`next_due`](Self::next_due)),
    /// soonest first, those of one deadline in the order they were set.
    pub fn set_due(&mut self, now: Instant) {
        let (mut due, later): (Vec<Timer>, Vec<Timer>) = std::mem::take(&mut self.timers)
            .into_iter()
            .partition(|timer| timer.deadline <= now);
        due.sort_by_key(|timer| timer.deadline);
        self.timers = later;
        self.due = due.into();
    }

    /// The next timer to run; an interval timer is rescheduled from `now`.
    pub fn next_due(&mut self, now: Instant) -> Option<Timer> {
        let timer = self.due.pop_front()?;
        self.calls += 1;
        if let Some(interval) = timer.interval {
            self.timers.push(Timer {
                id: timer.id,
                deadline: now + interval.max(Duration::from_millis(1)),
                interval: timer.interval,
                callback: timer.callback.clone(),
                args: timer.args.clone(),
                frame: false,
            });
        }
        Some(timer)
    }

    /// The due timers that were not run stay due, before any set meanwhile.
    pub fn keep_due(&mut self) {
        if !self.due.is_empty() {
            let mut timers: Vec<Timer> = self.due.drain(..).collect();
            timers.append(&mut self.timers);
            self.timers = timers;
        }
    }
}
