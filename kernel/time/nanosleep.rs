//! A sleep: the process gives the machine up until a moment has come.
//!
//! Linux 7.3.10 answers `nanosleep` in `kernel/time/hrtimer.c:2507`
//! (`SYSCALL_DEFINE2(nanosleep, ...)`): the request is a `struct timespec` of
//! seconds and nanoseconds, a negative second or a nanosecond count of a second
//! or more is refused, and the call returns zero when the time is up. Its
//! relative-clock sibling, `clock_nanosleep`, is
//! `kernel/time/posix-stubs.c:94`.
//!
//! The file keeps its own name rather than taking one of Linux's: this is the
//! sleep call, not a timer subsystem, and calling it `hrtimer.rs` would claim
//! an arrangement this kernel does not have.

/// Sleeps for the length of time a `struct timespec` names.
///
/// The clock counts hundredths of a second and a sleep is never shorter than
/// what was asked for, so the nanoseconds round up to the next tick. A length
/// that does not exist - a negative second, or a nanosecond count that is not
/// under a second - is `Err`, which the system-call layer answers with EINVAL.
/// The process is asleep in between, and every other process that can run does.
pub fn sleep(
    seconds: i64,
    nanoseconds: i64,
    context: &mut crate::arch::Context,
) -> Result<u64, ()> {
    if seconds < 0 || !(0..1_000_000_000).contains(&nanoseconds) {
        return Err(());
    }
    let ticks = (seconds as u64)
        .saturating_mul(100)
        .saturating_add((nanoseconds as u64).div_ceil(10_000_000));
    if ticks == 0 {
        return Ok(0);
    }
    let until = crate::arch::timer::ticks().saturating_add(ticks);
    crate::kernel::sched::sleep(context, until)
}
