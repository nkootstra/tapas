use std::io;
use std::os::fd::RawFd;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, ExitStatus};
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

const FORWARDED_SIGNALS: [(libc::c_int, u32); 4] = [
    (libc::SIGINT, 1 << 0),
    (libc::SIGTERM, 1 << 1),
    (libc::SIGHUP, 1 << 2),
    (libc::SIGQUIT, 1 << 3),
];

static SIGNAL_FORWARDING_LOCK: Mutex<()> = Mutex::new(());
// Publish the kill(2) target in one operation: zero during startup, negative
// for a dedicated process group, positive for a foreground child.
static SIGNAL_TARGET: AtomicI32 = AtomicI32::new(0);
static ACTIVE_RELAYS: AtomicU32 = AtomicU32::new(0);
static PENDING_SIGNALS: AtomicU32 = AtomicU32::new(0);
/// Signals the kernel delivered on the terminal's behalf (sender PID zero).
static PENDING_KERNEL_SIGNALS: AtomicU32 = AtomicU32::new(0);

// A handler on another thread might already have loaded the old group.
// Order registration and retirement together so either we wait for its
// kill call, or it sees a cleared target and cannot use the old PID.
fn retire_target() -> i32 {
    let target = SIGNAL_TARGET.swap(0, Ordering::SeqCst);
    while ACTIVE_RELAYS.load(Ordering::SeqCst) != 0 {
        std::thread::yield_now();
    }
    target
}

extern "C" fn record_signal(
    signal: libc::c_int,
    info: *mut libc::siginfo_t,
    _context: *mut libc::c_void,
) {
    // A blocked output write can keep the drain loop from processing pending
    // signals indefinitely. Only dedicated groups need immediate forwarding.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        ACTIVE_RELAYS.fetch_add(1, Ordering::SeqCst);
        let target = SIGNAL_TARGET.load(Ordering::SeqCst);
        let delivered = if target < -1 {
            // SAFETY: kill is async-signal-safe. Preserve this thread's errno
            // and leave failures for the normal forwarding path to report.
            unsafe {
                #[cfg(target_os = "linux")]
                let errno = libc::__errno_location();
                #[cfg(target_os = "macos")]
                let errno = libc::__error();
                let saved = *errno;
                let result = libc::kill(target, signal);
                *errno = saved;
                result == 0
            }
        } else {
            false
        };
        ACTIVE_RELAYS.fetch_sub(1, Ordering::SeqCst);
        if delivered {
            return;
        }
    }

    // `si_pid` is a field on the BSDs and an accessor method on Linux.
    #[cfg(target_os = "linux")]
    let sender = if info.is_null() {
        0
    } else {
        unsafe { (*info).si_pid() }
    };
    #[cfg(not(target_os = "linux"))]
    let sender = if info.is_null() {
        0
    } else {
        unsafe { (*info).si_pid }
    };
    let kernel_generated = sender == 0;
    for &(candidate, bit) in &FORWARDED_SIGNALS {
        if signal == candidate {
            PENDING_SIGNALS.fetch_or(bit, Ordering::Relaxed);
            if kernel_generated {
                PENDING_KERNEL_SIGNALS.fetch_or(bit, Ordering::Relaxed);
            }
            break;
        }
    }
}

pub struct SignalForwarder {
    previous_actions: [libc::sigaction; FORWARDED_SIGNALS.len()],
    _exclusive: MutexGuard<'static, ()>,
}

impl SignalForwarder {
    fn install() -> io::Result<Self> {
        let action = forwarding_action()?;
        let exclusive = SIGNAL_FORWARDING_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let previous_mask = block_forwarded_signals()?;
        SIGNAL_TARGET.store(0, Ordering::Release);
        PENDING_SIGNALS.store(0, Ordering::Release);
        PENDING_KERNEL_SIGNALS.store(0, Ordering::Release);

        // SAFETY: sigaction is a plain C data structure which is fully initialized by
        // sigaction before an entry is observed.
        let mut previous_actions =
            std::array::from_fn(|_| unsafe { std::mem::zeroed::<libc::sigaction>() });
        let mut installed = 0;
        for (index, &(signal, _)) in FORWARDED_SIGNALS.iter().enumerate() {
            // SAFETY: action and the output slot are valid for this call, and the
            // handler has the C signal-handler ABI.
            if unsafe { libc::sigaction(signal, &action, &mut previous_actions[index]) } == -1 {
                let error = io::Error::last_os_error();
                restore_actions(&previous_actions, installed);
                let _ = restore_signal_mask(&previous_mask);
                return Err(error);
            }
            installed += 1;
            // A signal the caller ignores (`nohup`, `trap '' HUP`) stays
            // ignored: exec keeps SIG_IGN but resets a handler to the
            // default, so handling it here would make the command killable
            // by a signal its caller meant to shield it from.
            if previous_actions[index].sa_sigaction == libc::SIG_IGN {
                // SAFETY: the slot holds the disposition sigaction just
                // returned for this signal.
                if unsafe {
                    libc::sigaction(signal, &previous_actions[index], std::ptr::null_mut())
                } == -1
                {
                    let error = io::Error::last_os_error();
                    restore_actions(&previous_actions, installed);
                    let _ = restore_signal_mask(&previous_mask);
                    return Err(error);
                }
            }
        }
        if let Err(error) = restore_signal_mask(&previous_mask) {
            restore_actions(&previous_actions, installed);
            return Err(error);
        }

        Ok(Self {
            previous_actions,
            _exclusive: exclusive,
        })
    }

    pub fn forward_pending(&self) -> io::Result<()> {
        let pending = PENDING_SIGNALS.swap(0, Ordering::AcqRel);
        let kernel = PENDING_KERNEL_SIGNALS.swap(0, Ordering::AcqRel);
        let target = SIGNAL_TARGET.load(Ordering::Acquire);
        if target == 0 {
            PENDING_SIGNALS.fetch_or(pending, Ordering::Release);
            PENDING_KERNEL_SIGNALS.fetch_or(kernel, Ordering::Release);
            return Ok(());
        }

        // A child that shares the foreground group already received any
        // terminal-delivered signal; forwarding it again would double-deliver.
        let effective = if target < 0 {
            pending
        } else {
            pending & !kernel
        };

        let mut first_error = None;
        for &(signal, bit) in &FORWARDED_SIGNALS {
            if effective & bit == 0 {
                continue;
            }
            // SAFETY: target is a child PID or the negative of its dedicated PGID.
            if unsafe { libc::kill(target, signal) } == -1 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(libc::ESRCH) && first_error.is_none() {
                    first_error = Some(error);
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

impl Drop for SignalForwarder {
    fn drop(&mut self) {
        let Ok(previous_mask) = block_forwarded_signals() else {
            return;
        };
        let _ = self.forward_pending();
        retire_target();
        PENDING_SIGNALS.store(0, Ordering::Release);
        PENDING_KERNEL_SIGNALS.store(0, Ordering::Release);
        restore_actions(&self.previous_actions, self.previous_actions.len());
        let _ = restore_signal_mask(&previous_mask);
    }
}

pub fn spawn_process_group(command: &mut Command) -> io::Result<(Child, SignalForwarder)> {
    let forwarder = SignalForwarder::install()?;
    command.process_group(0);
    let mut child = spawn_with_text_busy_retry(command).map_err(LaunchError::wrap)?;
    let process_group = match libc::pid_t::try_from(child.id()) {
        Ok(process_group) if process_group > 1 => process_group,
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("invalid child process group"));
        }
    };
    SIGNAL_TARGET.store(-process_group, Ordering::Release);
    if let Err(error) = forwarder.forward_pending() {
        retire_target();
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    Ok((child, forwarder))
}

/// Spawns a child that shares Tapas's foreground process group.
///
/// Used for inherited-terminal commands. The child keeps terminal access and
/// receives terminal signals directly; the forwarder only relays signals that
/// were sent to Tapas itself.
pub fn spawn_foreground_child(command: &mut Command) -> io::Result<(Child, SignalForwarder)> {
    let forwarder = SignalForwarder::install()?;
    let mut child = spawn_with_text_busy_retry(command).map_err(LaunchError::wrap)?;
    let pid = match libc::pid_t::try_from(child.id()) {
        Ok(pid) => pid,
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("child PID does not fit pid_t"));
        }
    };
    SIGNAL_TARGET.store(pid, Ordering::Release);
    if let Err(error) = forwarder.forward_pending() {
        retire_target();
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    Ok((child, forwarder))
}

/// The wrapped command could not be started (not found, not executable).
///
/// Carried inside an `io::Error` so callers can tell a failed launch, which a
/// shell reports as exit 127 or 126, from an I/O failure while running it.
#[derive(Debug)]
pub(crate) struct LaunchError(io::Error);

impl LaunchError {
    fn wrap(error: io::Error) -> io::Error {
        io::Error::new(error.kind(), Self(error))
    }

    /// The shell exit status for a failed launch: 127 when the program does
    /// not exist, 126 when it exists but cannot be executed.
    pub(crate) fn exit_code(error: &io::Error) -> Option<i32> {
        let launch = error.get_ref()?.downcast_ref::<Self>()?;
        Some(if launch.0.kind() == io::ErrorKind::NotFound {
            127
        } else {
            126
        })
    }
}

impl std::fmt::Display for LaunchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0.kind() {
            io::ErrorKind::NotFound => formatter.write_str("command not found"),
            io::ErrorKind::PermissionDenied => formatter.write_str("permission denied"),
            _ => write!(formatter, "cannot execute: {}", self.0),
        }
    }
}

impl std::error::Error for LaunchError {}

pub(crate) fn spawn_with_text_busy_retry(command: &mut Command) -> io::Result<Child> {
    const RETRIES: usize = 5;
    const RETRY_DELAY: Duration = Duration::from_millis(10);

    for attempt in 0..=RETRIES {
        match command.spawn() {
            Err(error) if error.raw_os_error() == Some(libc::ETXTBSY) && attempt < RETRIES => {
                std::thread::sleep(RETRY_DELAY);
            }
            result => return result,
        }
    }
    unreachable!("the bounded spawn loop always returns")
}

/// Kills the child's process group and reaps the direct child.
///
/// Used on output/drain errors so descendants that inherited the pipes do not
/// survive after Tapas returns an error. The child leads its own group (set at
/// spawn), so a negative PID targets only that group, never the caller's.
pub fn kill_process_group_and_reap(child: &mut Child) {
    let target = retire_target();
    if target < -1 {
        // SAFETY: negative target identifies the child's dedicated process group.
        let _ = unsafe { libc::kill(target, libc::SIGKILL) };
    }
    let _ = child.wait();
}

/// Keep the leader waitable until all output has drained. Reaping here could
/// allow PID reuse while a blocked writer still owns the signal target.
pub(super) fn exit_observed(child: &Child) -> io::Result<bool> {
    // SAFETY: waitid writes to a valid siginfo_t. Start with a zero signal
    // number so WNOHANG can also leave the structure unchanged.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    let options = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
    // SAFETY: P_PID restricts observation to the owned child.
    if unsafe { libc::waitid(libc::P_PID, child.id() as libc::id_t, &mut info, options) } == -1 {
        let error = io::Error::last_os_error();
        if error.kind() == io::ErrorKind::Interrupted {
            return Ok(false);
        }
        if error.raw_os_error() == Some(libc::ECHILD) {
            retire_target();
        }
        return Err(error);
    }
    Ok(info.si_signo != 0)
}

pub fn wait_for_child(child: &mut Child, forwarder: &SignalForwarder) -> io::Result<ExitStatus> {
    // A child's pipes reach EOF moments before its exit can be reaped, so the
    // first checks come after 1 ms and back off to the usual poll interval.
    let mut timeout_ms = 1;
    loop {
        forwarder.forward_pending()?;
        if exit_observed(child)? {
            retire_target();
            return child.wait();
        }
        poll_fds(None, None, timeout_ms)?;
        timeout_ms = (timeout_ms * 2).min(POLL_INTERVAL_MS);
    }
}

fn forwarding_action() -> io::Result<libc::sigaction> {
    // SAFETY: all-zero is a valid starting representation for sigaction, whose
    // handler, flags, and mask are assigned below before use.
    let mut action = unsafe { std::mem::zeroed::<libc::sigaction>() };
    action.sa_sigaction = record_signal as *const () as libc::sighandler_t;
    action.sa_flags = libc::SA_SIGINFO;
    // SAFETY: sa_mask is a valid sigset_t owned by action.
    if unsafe { libc::sigemptyset(&mut action.sa_mask) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(action)
}

fn block_forwarded_signals() -> io::Result<libc::sigset_t> {
    // SAFETY: sigset_t is initialized by sigemptyset before it is read.
    let mut signals = unsafe { std::mem::zeroed::<libc::sigset_t>() };
    // SAFETY: signals points to a valid sigset_t.
    if unsafe { libc::sigemptyset(&mut signals) } == -1 {
        return Err(io::Error::last_os_error());
    }
    for &(signal, _) in &FORWARDED_SIGNALS {
        // SAFETY: signals remains valid and signal is one of the platform constants.
        if unsafe { libc::sigaddset(&mut signals, signal) } == -1 {
            return Err(io::Error::last_os_error());
        }
    }

    // SAFETY: both signal-set pointers are valid for the duration of the call.
    let mut previous = unsafe { std::mem::zeroed::<libc::sigset_t>() };
    // SAFETY: signals and previous point to initialized storage.
    let result = unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &signals, &mut previous) };
    if result == 0 {
        Ok(previous)
    } else {
        Err(io::Error::from_raw_os_error(result))
    }
}

fn restore_signal_mask(previous: &libc::sigset_t) -> io::Result<()> {
    // SAFETY: previous points to a signal mask returned by pthread_sigmask.
    let result =
        unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, previous, std::ptr::null_mut()) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result))
    }
}

fn restore_actions(
    previous_actions: &[libc::sigaction; FORWARDED_SIGNALS.len()],
    installed: usize,
) {
    for (index, &(signal, _)) in FORWARDED_SIGNALS.iter().take(installed).enumerate() {
        // SAFETY: each saved action was initialized by a successful sigaction call.
        let _ = unsafe { libc::sigaction(signal, &previous_actions[index], std::ptr::null_mut()) };
    }
}

pub fn outputs_are_tty() -> bool {
    // SAFETY: isatty only inspects the process's standard output descriptors.
    unsafe { libc::isatty(libc::STDOUT_FILENO) == 1 && libc::isatty(libc::STDERR_FILENO) == 1 }
}

pub fn stdout_is_tty() -> bool {
    // SAFETY: isatty only inspects the process's standard-output descriptor.
    unsafe { libc::isatty(libc::STDOUT_FILENO) == 1 }
}

pub fn set_nonblocking(fd: RawFd) -> io::Result<()> {
    // SAFETY: fcntl is called with a valid pipe descriptor and integer commands.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the descriptor remains owned by ChildStdout/ChildStderr; this only
    // adds the nonblocking status flag.
    if unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// How long one poll waits for child output before re-checking signals and exit.
const POLL_INTERVAL_MS: libc::c_int = 25;

pub fn poll_readable(stdout_fd: Option<RawFd>, stderr_fd: Option<RawFd>) -> io::Result<()> {
    poll_fds(stdout_fd, stderr_fd, POLL_INTERVAL_MS)
}

fn poll_fds(
    stdout_fd: Option<RawFd>,
    stderr_fd: Option<RawFd>,
    timeout_ms: libc::c_int,
) -> io::Result<()> {
    let mut descriptors = [
        libc::pollfd {
            fd: stdout_fd.unwrap_or(-1),
            events: libc::POLLIN | libc::POLLHUP | libc::POLLERR,
            revents: 0,
        },
        libc::pollfd {
            fd: stderr_fd.unwrap_or(-1),
            events: libc::POLLIN | libc::POLLHUP | libc::POLLERR,
            revents: 0,
        },
    ];
    loop {
        // SAFETY: descriptors points to two initialized pollfd values for the
        // duration of this call.
        let result =
            unsafe { libc::poll(descriptors.as_mut_ptr(), descriptors.len() as _, timeout_ms) };
        if result >= 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

pub fn exit_code(status: ExitStatus) -> i32 {
    status
        .code()
        .or_else(|| {
            status
                .signal()
                .or_else(|| status.stopped_signal())
                .map(|signal| 128 + signal)
        })
        .unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observing_exit_keeps_the_group_leader_waitable_until_cleanup() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "exit 23"]).process_group(0);
        let mut child = command.spawn().unwrap();
        let start = std::time::Instant::now();
        while !exit_observed(&child).unwrap() {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::yield_now();
        }
        let pid = child.id() as libc::pid_t;
        // SAFETY: signal zero checks PID existence without sending a signal.
        assert_eq!(unsafe { libc::kill(pid, 0) }, 0);
        assert_eq!(child.wait().unwrap().code(), Some(23));
    }
}
