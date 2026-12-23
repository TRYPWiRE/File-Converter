//! Work done off the window's thread: progress, cancel, and a clear message if something goes wrong.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Prog {
    done: AtomicU32,
    stop: AtomicBool,
    note: Mutex<String>,
}

impl Prog {
    pub fn set(&self, f: f32) {
        self.done.store(f.clamp(0.0, 1.0).to_bits(), Relaxed);
    }
    pub fn get(&self) -> f32 {
        f32::from_bits(self.done.load(Relaxed))
    }
    pub fn say(&self, s: impl Into<String>) {
        if let Ok(mut n) = self.note.lock() {
            *n = s.into();
        }
    }
    pub fn note(&self) -> String {
        self.note.lock().map(|n| n.clone()).unwrap_or_default()
    }
    pub fn cancel(&self) {
        self.stop.store(true, Relaxed);
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }
}

pub struct Job<T> {
    rx: Receiver<Result<T, String>>,
    pub prog: Arc<Prog>,
}

pub const CANCELLED: &str = "Cancelled";

fn guard<T>(p: &Prog, f: impl FnOnce(&Prog) -> Result<T, String>) -> Result<T, String> {
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(p)));
    if p.stopped() {
        return Err(CANCELLED.into());
    }
    r.unwrap_or_else(|_| Err("Something went wrong with this file. The details are in crash.log (Settings ▸ Open data folder).".into()))
}

/// How many heavy jobs run side by side.
fn lanes() -> usize {
    (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2).clamp(2, 6)
}

static GENTLE: AtomicBool = AtomicBool::new(false);
/// "Keep my PC responsive": one job at a time.
pub fn set_gentle(on: bool) {
    GENTLE.store(on, Relaxed);
}

static BUSY: (Mutex<usize>, std::sync::Condvar) = (Mutex::new(0), std::sync::Condvar::new());

struct Lane;
impl Lane {
    fn take(p: &Prog) -> Option<Lane> {
        let mut n = BUSY.0.lock().ok()?;
        while *n >= if GENTLE.load(Relaxed) { 1 } else { lanes() } {
            if p.stopped() {
                return None;
            }
            n = BUSY.1.wait_timeout(n, std::time::Duration::from_millis(150)).ok()?.0;
        }
        *n += 1;
        Some(Lane)
    }
}
impl Drop for Lane {
    fn drop(&mut self) {
        if let Ok(mut n) = BUSY.0.lock() {
            *n -= 1;
        }
        BUSY.1.notify_all();
    }
}

impl<T: Send + 'static> Job<T> {
    fn spawn(ctx: &egui::Context, queued: bool, f: impl FnOnce(&Prog) -> Result<T, String> + Send + 'static) -> Job<T> {
        let (tx, rx) = channel();
        let prog = Arc::new(Prog::default());
        let (p, c) = (prog.clone(), ctx.clone());
        let r = std::thread::Builder::new().name("praxel-job".into()).spawn(move || {
            let lane = if queued { Lane::take(&p) } else { None };
            let r = if queued && lane.is_none() { Err(CANCELLED.into()) } else { guard(&p, f) };
            drop(lane);
            let _ = tx.send(r);
            c.request_repaint();
        });
        drop(r);
        Job { rx, prog }
    }
    /// Start now.
    pub fn start(ctx: &egui::Context, f: impl FnOnce(&Prog) -> Result<T, String> + Send + 'static) -> Job<T> {
        Self::spawn(ctx, false, f)
    }
    /// Start when there's room (only a few heavy jobs run at once).
    pub fn queue(ctx: &egui::Context, f: impl FnOnce(&Prog) -> Result<T, String> + Send + 'static) -> Job<T> {
        Self::spawn(ctx, true, f)
    }
    pub fn poll(&self) -> Option<Result<T, String>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("The job stopped unexpectedly.".into())),
        }
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.prog.cancel();
    }
}

/// The media crate's progress and cancel hooks for a job.
#[macro_export]
macro_rules! media_ctx {
    ($p:expr) => {
        media::tools::Ctx { progress: &|f| $p.set(f), cancelled: &|| $p.stopped() }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn wait<T: Send + 'static>(j: &Job<T>) -> Result<T, String> {
        for _ in 0..400 {
            if let Some(r) = j.poll() {
                return r;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out");
    }

    #[test]
    fn results_panics_and_cancel() {
        let ctx = egui::Context::default();
        assert_eq!(wait(&Job::start(&ctx, |p| { p.set(0.5); Ok(p.get()) })).unwrap(), 0.5);
        assert!(wait(&Job::<()>::start(&ctx, |_| panic!("boom"))).unwrap_err().contains("went wrong"));
        let j = Job::start(&ctx, |p| { while !p.stopped() { std::thread::sleep(Duration::from_millis(5)); } Ok(1) });
        j.prog.cancel();
        assert_eq!(wait(&j).unwrap_err(), CANCELLED);
    }

    #[test]
    fn queue_never_runs_more_than_its_lanes() {
        let ctx = egui::Context::default();
        let now = Arc::new(AtomicU32::new(0));
        let top = Arc::new(AtomicU32::new(0));
        let jobs: Vec<_> = (0..12).map(|_| {
            let (n, t) = (now.clone(), top.clone());
            Job::queue(&ctx, move |_| {
                t.fetch_max(n.fetch_add(1, Relaxed) + 1, Relaxed);
                std::thread::sleep(Duration::from_millis(15));
                n.fetch_sub(1, Relaxed);
                Ok(())
            })
        }).collect();
        jobs.iter().for_each(|j| wait(j).unwrap());
        assert!(top.load(Relaxed) as usize <= lanes());
    }
}
