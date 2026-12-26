//! Ending the process once the app has shut down (#538).
//!
//! `exit`, and returning from `main`, run the C++ static destructors while
//! background threads are still at work: an MCP request or a Home preview
//! that measures text then uses Skia's break iterator cache as it is taken
//! apart, and quitting ends in a segmentation fault. Everything worth
//! keeping is saved by the event loop's `exiting` and by dropping the app,
//! so the rest is left to the system.

use std::io::Write;

use winit::error::EventLoopError;

use crate::DesktopApp;

/// Drop the app, say what went wrong if anything did, and end the process.
pub(crate) fn after_run(mut app: DesktopApp, ran: Result<(), EventLoopError>) -> ! {
    let fatal = app.error.take();
    if let Err(err) = &ran {
        eprintln!("design-editor: run_app exited with error: {err}");
    }
    if let Some(err) = &fatal {
        eprintln!("design-editor: fatal error during run: {err}");
    }
    drop(app);
    leave_process(i32::from(ran.is_err() || fatal.is_some()))
}

/// End the process now, without static destructors or `atexit` handlers.
pub(crate) fn leave_process(code: i32) -> ! {
    let _ = std::io::stdout().flush();
    // SAFETY: `_exit` takes any status, touches no memory of ours and does
    // not return.
    unsafe { libc::_exit(code) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHILD: &str = "DESIGN_EDITOR_TEST_LEAVE_PROCESS";

    extern "C" fn ran_at_exit() {
        // SAFETY: as in `leave_process`.
        unsafe { libc::_exit(7) }
    }

    /// Runs in a process of its own: what `exit` would run, on top of which
    /// static destructors hang too, turns the exit code into 7.
    #[test]
    fn leaving_runs_nothing_that_was_left_for_exit() {
        if std::env::var_os(CHILD).is_some() {
            // SAFETY: the handler is a plain function that lives forever.
            assert_eq!(unsafe { libc::atexit(ran_at_exit) }, 0);
            leave_process(3);
        }
        let status = std::process::Command::new(std::env::current_exe().expect("this test"))
            .args([
                "leave_process::tests::leaving_runs_nothing_that_was_left_for_exit",
                "--exact",
            ])
            .env(CHILD, "1")
            .stdout(std::process::Stdio::null())
            .status()
            .expect("the test runs itself");
        assert_eq!(status.code(), Some(3));
    }
}
