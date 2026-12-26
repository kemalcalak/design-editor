use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use de_editor_core::agent_mcp_servers::{AgentMcpFailure, AgentMcpServer, AgentMcpStatus};

use super::test_server::{server, TempDir};
use super::AgentMcpRuntime;

pub(super) fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < end, "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The runtime once `name` is no longer connecting.
pub(super) fn settled(servers: &[AgentMcpServer], name: &str) -> (AgentMcpRuntime, AgentMcpStatus) {
    let mut runtime = AgentMcpRuntime::new(|| {});
    runtime.reconcile(servers);
    let mut status = None;
    wait_for("the server", || {
        status = runtime.statuses().remove(name);
        !matches!(status, Some(AgentMcpStatus::Connecting))
    });
    (runtime, status.expect("a status"))
}

#[cfg(unix)]
fn alive(pid: &str) -> bool {
    std::process::Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[test]
fn a_server_that_is_off_or_unfinished_is_never_started() {
    let dir = TempDir::new();
    let pids = dir.0.join("pids");
    let mut off = server("off", "serves", Some(&pids));
    off.enabled = false;
    let mut unfinished = server("unfinished", "serves", Some(&pids));
    unfinished.transport = de_editor_core::agent_mcp_servers::AgentMcpPreset::GitHub
        .server()
        .transport;
    let mut runtime = AgentMcpRuntime::new(|| {});
    runtime.reconcile(&[off, unfinished]);
    std::thread::sleep(Duration::from_millis(300));
    assert!(runtime.statuses().is_empty());
    assert!(runtime.tools().is_empty());
    assert!(!pids.exists());
}

#[test]
fn a_server_is_ready_through_the_noise_it_prints() {
    let woken = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&woken);
    let mut runtime = AgentMcpRuntime::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    let started = Instant::now();
    runtime.reconcile(&[server("files", "serves", None)]);
    assert!(started.elapsed() < Duration::from_secs(1), "never waits");
    assert_eq!(runtime.statuses()["files"], AgentMcpStatus::Connecting);
    wait_for("the wake", || woken.load(Ordering::SeqCst) == 1);
    // The entry without a name is no tool.
    assert_eq!(
        runtime.statuses()["files"],
        AgentMcpStatus::Ready {
            tools: 2,
            left_out: 0
        }
    );
}

#[test]
fn a_server_that_fails_says_how_and_leaves_the_others_alone() {
    let missing = AgentMcpServer {
        transport: de_editor_core::agent_mcp_servers::AgentMcpTransport::Stdio {
            command: "no-such-program-402".into(),
            args: Vec::new(),
            env: Default::default(),
        },
        ..server("bad", "serves", None)
    };
    for (bad, failure) in [
        (
            missing,
            AgentMcpFailure::Start {
                command: "no-such-program-402".into(),
            },
        ),
        (server("bad", "exits", None), AgentMcpFailure::Stopped),
        (server("bad", "endless", None), AgentMcpFailure::Protocol),
    ] {
        let (runtime, status) = settled(&[bad, server("good", "serves", None)], "bad");
        assert_eq!(status, AgentMcpStatus::Failed(failure));
        wait_for("the good server", || {
            runtime.statuses()["good"]
                == AgentMcpStatus::Ready {
                    tools: 2,
                    left_out: 0,
                }
        });
    }
}

#[cfg(unix)]
#[test]
fn turning_a_server_off_stops_it_and_what_it_started() {
    let dir = TempDir::new();
    for (mode, quit) in [
        ("serves", false),
        ("hangs", false),
        ("serves", true),
        ("hangs", true),
    ] {
        let file = dir.0.join(format!("{mode}-{quit}"));
        let mut on = server("files", mode, Some(&file));
        let mut runtime = AgentMcpRuntime::new(|| {});
        runtime.reconcile(std::slice::from_ref(&on));
        let mut pids = String::new();
        wait_for("the process ids", || {
            pids = std::fs::read_to_string(&file).unwrap_or_default();
            pids.contains(' ')
        });
        let pids: Vec<&str> = pids.split(' ').collect();
        assert!(pids.iter().all(|pid| alive(pid)), "{mode}");
        let started = Instant::now();
        if quit {
            runtime.shutdown();
            assert!(started.elapsed() < Duration::from_secs(4), "{mode}");
        } else {
            on.enabled = false;
            runtime.reconcile(&[on]);
            assert!(started.elapsed() < Duration::from_millis(200), "{mode}");
            assert!(runtime.statuses().is_empty());
        }
        wait_for("the processes to end", || {
            !pids.iter().any(|pid| alive(pid))
        });
    }
}

#[test]
fn a_changed_server_starts_again_with_its_new_settings() {
    let dir = TempDir::new();
    let (first, second) = (dir.0.join("first"), dir.0.join("second"));
    let (mut runtime, _) = settled(&[server("files", "serves", Some(&first))], "files");
    runtime.reconcile(&[server("files", "serves", Some(&second))]);
    wait_for("the second start", || second.exists());
}

/// Once per turn, and only what failed.
#[test]
fn a_failed_server_is_tried_again_for_the_next_turn() {
    let dir = TempDir::new();
    let good = dir.0.join("good");
    let servers = [
        server("bad", "exits", None),
        server("good", "serves", Some(&good)),
    ];
    let (mut runtime, status) = settled(&servers, "bad");
    let failed = AgentMcpStatus::Failed(AgentMcpFailure::Stopped);
    assert_eq!(status, failed);
    wait_for("the good server", || {
        runtime.statuses()["good"] != AgentMcpStatus::Connecting
    });
    std::fs::remove_file(&good).unwrap();
    // The settings alone never start it again.
    runtime.reconcile(&servers);
    assert_eq!(runtime.statuses()["bad"], failed);
    runtime.retry_failed();
    assert_eq!(runtime.statuses()["bad"], AgentMcpStatus::Connecting);
    wait_for("the second failure", || runtime.statuses()["bad"] == failed);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(runtime.statuses()["bad"], failed, "not in a loop");
    assert!(!good.exists(), "a server that works is left alone");
}
