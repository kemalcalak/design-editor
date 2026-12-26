//! Which servers run: the ones the settings have on, each with the config it
//! was started with.

use std::collections::BTreeMap;
use std::sync::Arc;

use de_editor_core::agent_mcp_servers::{AgentMcpServer, AgentMcpStatus, AgentMcpTransport};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

use super::limits;
use super::supervisor::{run, Call, Shared, Wake};
use super::tools::{AgentMcpTools, ReadyServer};
use crate::chat_runtime::{block_on_anywhere, shared_runtime};

struct Running {
    transport: AgentMcpTransport,
    shared: Arc<Shared>,
    calls: mpsc::Sender<Call>,
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl Running {
    fn start(transport: AgentMcpTransport, wake: Wake) -> Self {
        let shared = Shared::new(wake);
        let (calls, call_rx) = mpsc::channel(limits::QUEUE);
        let (stop, stop_rx) = watch::channel(false);
        let task = shared_runtime().spawn(run(
            transport.clone(),
            Arc::clone(&shared),
            call_rx,
            stop_rx,
        ));
        Self {
            transport,
            shared,
            calls,
            stop,
            task,
        }
    }

    /// Ask the task to close its server; the handle tells when it has.
    fn stop(self) -> JoinHandle<()> {
        let _ = self.stop.send(true);
        self.task
    }
}

/// The servers running now. The owner reconciles it with the settings and
/// drops it (or calls [`shutdown`](Self::shutdown)) on quit.
pub struct AgentMcpRuntime {
    running: BTreeMap<String, Running>,
    stopping: Vec<JoinHandle<()>>,
    wake: Wake,
}

impl AgentMcpRuntime {
    /// `wake` is called from a worker thread when a status changed.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            running: BTreeMap::new(),
            stopping: Vec::new(),
            wake: Arc::new(wake),
        }
    }

    /// Start what is on and not running, stop what is off, gone or changed.
    /// Returns at once.
    pub fn reconcile(&mut self, servers: &[AgentMcpServer]) {
        let wanted = |name: &str| {
            servers
                .iter()
                .find(|server| server.name == name && server.enabled && !server.needs_setup())
        };
        let over: Vec<String> = self
            .running
            .iter()
            .filter(|(name, running)| {
                wanted(name).is_none_or(|server| server.transport != running.transport)
            })
            .map(|(name, _)| name.clone())
            .collect();
        for name in over {
            if let Some(running) = self.running.remove(&name) {
                self.stopping.push(running.stop());
            }
        }
        self.stopping.retain(|task| !task.is_finished());
        for server in servers {
            if wanted(&server.name).is_some() && !self.running.contains_key(&server.name) {
                self.running.insert(
                    server.name.clone(),
                    Running::start(server.transport.clone(), Arc::clone(&self.wake)),
                );
            }
        }
    }

    /// Start the servers that failed again, as a turn begins. Called once per
    /// turn, so one that keeps failing costs one start each. Returns at once,
    /// and the turn has already taken its tools then: the first to get the
    /// new ones are a sub-agent it starts later, or the next turn.
    pub fn retry_failed(&mut self) {
        let failed: Vec<String> = self
            .running
            .iter()
            .filter(|(_, running)| {
                matches!(running.shared.state().status, AgentMcpStatus::Failed(_))
            })
            .map(|(name, _)| name.clone())
            .collect();
        for name in failed {
            if let Some(running) = self.running.remove(&name) {
                let transport = running.transport.clone();
                self.stopping.push(running.stop());
                let again = Running::start(transport, Arc::clone(&self.wake));
                self.running.insert(name, again);
            }
        }
    }

    /// How each server is. `left_out` counts the tools a turn goes without,
    /// those past the turn's own limit included.
    pub fn statuses(&self) -> BTreeMap<String, AgentMcpStatus> {
        let mut room = limits::TOOLS_PER_TURN;
        self.running
            .iter()
            .map(|(name, running)| {
                let status = match running.shared.state().status {
                    AgentMcpStatus::Ready { tools, left_out } => {
                        let offered = tools.min(room);
                        room -= offered;
                        AgentMcpStatus::Ready {
                            tools: offered,
                            left_out: left_out + tools - offered,
                        }
                    }
                    other => other,
                };
                (name.clone(), status)
            })
            .collect()
    }

    /// The tools of every ready server, for one turn.
    pub fn tools(&self) -> AgentMcpTools {
        AgentMcpTools::new(self.running.iter().map(|(name, running)| ReadyServer {
            name: name.clone(),
            tools: running.shared.state().tools,
            calls: running.calls.clone(),
        }))
    }

    /// Close every server and wait, not longer than a moment; what is left
    /// then is killed.
    pub fn shutdown(&mut self) {
        let mut tasks = std::mem::take(&mut self.stopping);
        tasks.extend(
            std::mem::take(&mut self.running)
                .into_values()
                .map(Running::stop),
        );
        if tasks.is_empty() {
            return;
        }
        block_on_anywhere(async {
            let closing = async {
                for task in &mut tasks {
                    let _ = task.await;
                }
            };
            if tokio::time::timeout(limits::SHUTDOWN, closing)
                .await
                .is_err()
            {
                for task in tasks.iter_mut().filter(|task| !task.is_finished()) {
                    // Dropping the connection kills its process group.
                    task.abort();
                    let _ = task.await;
                }
            }
        });
    }
}

impl Drop for AgentMcpRuntime {
    fn drop(&mut self) {
        self.shutdown();
    }
}
