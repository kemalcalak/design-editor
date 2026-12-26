//! The MCP client behind "Servers the built-in agent can use" (#402).
//!
//! [`AgentMcpRuntime`] keeps one task per server the user turned on
//! (`supervisor`): it starts the program or opens the endpoint, lists the
//! tools and then answers calls one at a time. Nothing runs for a server
//! that is off. Every wait has a limit and every answer a size cap
//! (`limits`), so a server that hangs or returns junk costs its own task and
//! nothing else. A chat turn takes a [`AgentMcpTools`] snapshot of the ready
//! servers and calls them through [`ExternalToolExecutor`] from its worker
//! thread.
//!
//! Env and header values reach the process or the request and nothing else:
//! errors are typed without them, and nothing here logs.

mod error;
mod http;
mod limits;
mod protocol;
mod runtime;
mod sse;
mod stdio;
mod supervisor;
mod tools;

pub use error::McpClientError;
pub use runtime::AgentMcpRuntime;
pub use tools::{is_external_tool, AgentMcpTools, ExternalToolExecutor, EXTERNAL_TOOL_RESULT_OP};

#[cfg(test)]
mod http_tests;
#[cfg(test)]
mod runtime_tests;
#[cfg(test)]
mod test_server;
#[cfg(test)]
mod tools_tests;
