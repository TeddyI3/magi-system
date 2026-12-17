//! The keyboard, read in a thread of its own. When the terminal disappears Crossterm
//! never comes back from reading it (it loops on the end of the file): if the event loop
//! read the keys itself, magi would not see the closing signal and would stay alive
//! forever, busy doing nothing.

use ratatui::crossterm::event::{self, Event};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

const SLICE: Duration = Duration::from_millis(50);

pub struct Keyboard {
    events: Receiver<Event>,
    /// Somebody else is reading the terminal.
    paused: Arc<AtomicBool>,
    /// The thread saw `paused` and is not reading.
    idle: Arc<AtomicBool>,
}

impl Keyboard {
    pub fn start() -> Keyboard {
        let (tx, events) = channel();
        let (paused, idle) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (stop, still) = (paused.clone(), idle.clone());
        std::thread::spawn(move || {
            loop {
                if stop.load(Ordering::SeqCst) {
                    still.store(true, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
                match event::poll(SLICE).and_then(|ready| if ready { event::read().map(Some) } else { Ok(None) }) {
                    Ok(None) => {}
                    Ok(Some(e)) => {
                        if tx.send(e).is_err() {
                            return;
                        }
                    }
                    Err(_) => return,
                }
            }
        });
        Keyboard { events, paused, idle }
    }

    /// The next event, if one arrives within `wait`. The error says that the terminal is gone.
    pub fn next(&self, wait: Duration) -> Result<Option<Event>, RecvTimeoutError> {
        match self.events.recv_timeout(wait) {
            Ok(e) => Ok(Some(e)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(gone) => Err(gone),
        }
    }

    /// Does `job` while nobody here touches the keys: they belong to another program.
    pub fn lend<T>(&self, job: impl FnOnce() -> T) -> T {
        self.paused.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(1);
        while !self.idle.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        let out = job();
        self.idle.store(false, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
        out
    }
}
