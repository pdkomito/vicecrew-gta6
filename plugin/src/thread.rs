//! Threads for what may take long: no frame of the game waits for Windows or for the internet.
//!
//! A thread holds the module its code is in, so that VISE does not unload it halfway through.

use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{channel, Sender};

pub type Job = Box<dyn FnOnce() + Send>;

#[link(name = "kernel32")]
extern "system" {
    fn CreateThread(security: *const c_void, stack: usize, start: extern "system" fn(*mut c_void) -> u32, with: *mut c_void, flags: u32, id: *mut u32) -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn GetModuleHandleExW(flags: u32, name: *const c_void, module: *mut *mut c_void) -> i32;
    fn FreeLibraryAndExitThread(module: *mut c_void, code: u32) -> !;
}

/// The module this code is in, held so that it is not unloaded while a thread runs in it.
fn hold() -> Option<*mut c_void> {
    const FROM_ADDRESS: u32 = 4;
    let mut module = null_mut();
    let held = unsafe { GetModuleHandleExW(FROM_ADDRESS, work as *const c_void, &mut module) } != 0;
    (held && !module.is_null()).then_some(module)
}

/// Does this job on a thread of its own. False if Windows did not give one.
pub fn start(job: Job) -> bool {
    let Some(module) = hold() else { return false };
    let with = Box::into_raw(Box::new((job, module)));
    unsafe {
        let thread = CreateThread(null(), 0, work, with.cast(), 0, null_mut());
        if thread.is_null() {
            drop(Box::from_raw(with));
            // The module stays held: harmless, and nothing else can let go of it from here.
            return false;
        }
        CloseHandle(thread);
    }
    true
}

/// It leaves by the door that also lets go of the module: returning would run code that may no longer be there.
extern "system" fn work(with: *mut c_void) -> u32 {
    let (job, module) = *unsafe { Box::from_raw(with.cast::<(Job, *mut c_void)>()) };
    // What the job had in hand is dropped here, even if it fails.
    let _ = catch_unwind(AssertUnwindSafe(job));
    unsafe { FreeLibraryAndExitThread(module, 0) }
}

/// A thread that waits for jobs and does them in order. It leaves when this is dropped.
pub struct Worker(Sender<Job>);

impl Worker {
    pub fn new() -> Option<Self> {
        let (outbox, inbox) = channel::<Job>();
        let all = move || {
            for job in inbox {
                let _ = catch_unwind(AssertUnwindSafe(job));
            }
        };
        start(Box::new(all)).then_some(Worker(outbox))
    }
    /// False if the thread is gone.
    pub fn give(&self, job: Job) -> bool {
        self.0.send(job).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn jobs_are_done_in_order_and_a_failure_stops_only_itself() {
        let worker = Worker::new().unwrap();
        let (outbox, inbox) = channel();
        let held = Arc::new(());
        for n in 0..4 {
            let (outbox, held) = (outbox.clone(), held.clone());
            assert!(worker.give(Box::new(move || {
                let _held = held;
                assert!(n != 1, "this one fails on purpose");
                outbox.send(n).unwrap();
            })));
        }
        let done: Vec<i32> = (0..3).map(|_| inbox.recv_timeout(Duration::from_secs(5)).unwrap()).collect();
        assert_eq!(done, [0, 2, 3]);
        // What the jobs had in hand is dropped, the one that failed included.
        drop(worker);
        for _ in 0..200 {
            if Arc::strong_count(&held) == 1 {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("something is still held");
    }
}
