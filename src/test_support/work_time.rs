//! What a piece of work costs, whatever else the machine does meanwhile.

use std::time::Duration;

/// The time that the processor gives to this thread while it runs `work`. The tests of a program run beside each other,
/// so the time on the clock also counts what the others take.
pub fn work_time<T>(work: impl FnOnce() -> T) -> (T, Duration) {
    let before = time_of_this_thread();
    let done = work();
    (done, time_of_this_thread() - before)
}

/// The processor time that this thread has had. Where the system has no such measure, the time on the clock: no stage of
/// the CI runs these tests there.
fn time_of_this_thread() -> Duration {
    #[cfg(unix)]
    {
        let mut now = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // source: POSIX.1-2017, clock_getres, "CLOCK_THREAD_CPUTIME_ID".
        // SAFETY: `now` is a valid timespec that this thread owns, and the call writes nothing else.
        let status = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut now) };
        assert_eq!(status, 0, "the time of this thread");
        Duration::new(now.tv_sec as u64, now.tv_nsec as u32)
    }
    #[cfg(not(unix))]
    {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed()
    }
}
