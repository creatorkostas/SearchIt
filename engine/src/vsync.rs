//! Starts frames together with the screen, at whatever rate it runs.
use std::{
    sync::mpsc::{Sender, channel},
    thread::{self, sleep},
    time::{Duration, Instant},
};
use windows::Win32::Graphics::Dwm::DwmFlush;

type Start = Box<dyn Fn() + Send>;
pub struct Vsync(Sender<Start>);
impl Vsync {
    pub fn new() -> Self {
        let (ask, asked) = channel::<Start>();
        thread::spawn(move || {
            let mut last = Instant::now();
            // Nobody asks while nothing moves, so this thread then sleeps.
            while let Ok(first) = asked.recv() {
                let from = Instant::now();
                // SAFETY: This only waits until Windows shows its next frame.
                let shown = unsafe { DwmFlush() }.is_ok();
                // Without a screen that is on, it does not wait at all.
                let at_once = from.elapsed() < Duration::from_millis(1);
                if !shown || at_once && last.elapsed() < Duration::from_millis(2) {
                    sleep(Duration::from_millis(16));
                }
                last = Instant::now();
                first();
                asked.try_iter().for_each(|start| start());
            }
        });
        Vsync(ask)
    }
}
impl servo::RefreshDriver for Vsync {
    fn observe_next_frame(&self, start: Start) {
        let _ = self.0.send(start);
    }
}
