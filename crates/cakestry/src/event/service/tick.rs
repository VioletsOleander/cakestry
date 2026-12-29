use std::thread;
use std::time::Duration;

use crossbeam_channel::{RecvTimeoutError, Sender, TrySendError, unbounded};

use crate::event::TickEvent;

enum Signal {
    Enqueue,
    Dequeue,
}

pub struct TickEventService {
    signal_tx: Sender<Signal>,
}

impl TickEventService {
    pub fn new(tick_tx: Sender<TickEvent>) -> Self {
        let (signal_tx, signal_rx) = unbounded();
        let interval = Duration::from_millis(100); // 0.1s

        thread::spawn(move || {
            let mut num_active: usize = 0;
            let mut count: usize = 0;

            loop {
                if num_active == 0 {
                    match signal_rx.recv() {
                        Ok(Signal::Enqueue) => {
                            num_active = 1;
                            count = 0;

                            if !send_tick(&tick_tx, count) {
                                break;
                            }
                        }
                        Ok(Signal::Dequeue) => {}
                        Err(_) => {
                            tracing::debug!("tick signal channel closed, tick thread exit");
                            break;
                        }
                    }
                } else {
                    match signal_rx.recv_timeout(interval) {
                        Ok(Signal::Enqueue) => num_active += 1,
                        Ok(Signal::Dequeue) => num_active = num_active.saturating_sub(1),
                        Err(RecvTimeoutError::Timeout) => {
                            count = count.wrapping_add(1);

                            if !send_tick(&tick_tx, count) {
                                break;
                            }
                        }
                        Err(RecvTimeoutError::Disconnected) => {
                            tracing::debug!("tick signal channel closed, tick thread exit");
                            break;
                        }
                    }
                }
            }
        });

        Self { signal_tx }
    }

    pub fn enqueue(&self) {
        if self.signal_tx.send(Signal::Enqueue).is_err() {
            tracing::debug!("tick signal channel closed, dropping enqueue");
        }
    }

    pub fn dequeue(&self) {
        if self.signal_tx.send(Signal::Dequeue).is_err() {
            tracing::debug!("tick signal channel closed, dropping dequeue");
        }
    }
}

/// Send a tick event without blocking.
///
/// Return `false` if the receiver has disconnected.
fn send_tick(tick_tx: &Sender<TickEvent>, count: usize) -> bool {
    match tick_tx.try_send(TickEvent::new(count)) {
        // Drop the tick if the channel is full (main loop is busy); skipping a spinner frame is
        // harmless and avoids blocking the tick thread.
        Ok(()) | Err(TrySendError::Full(_)) => true,
        Err(TrySendError::Disconnected(_)) => {
            tracing::debug!("tick event channel closed, tick thread exit");
            false
        }
    }
}
