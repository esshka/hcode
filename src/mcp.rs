use std::sync::Arc;

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};
use rmcp::transport::stdio;
use rmcp::{ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use tokio::sync::Mutex;

use crate::commit::Failure;
use crate::session::{LookParams, RunParams, Session};

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UndoParams {
    /// Number of scripts (default 1)
    n: Option<usize>,
}

pub const INSTRUCTIONS: &str = "\
This is your editor: read and change code with short scripts. Start with `context`, from a name or from a word of the task: \
`sym(\"name\") | context` or `find(\"word\", \"src/**\") | context`. For Rust and C++, it shows the code, what it uses, and its tests. Put the full task in one `run`, and end it with `test`: all changes stay, or none. \
Do not read a file again after a change, and do not run cargo check: `run` does it, for the tests too.";

const KEPT: &str =
    "(the script is kept: `run` again(\"old\", \"new\") corrects a part, and again repeats it)";
#[derive(Clone)]
struct Server {
    session: Arc<Mutex<Session>>,
}

impl Server {
    /// The lock gives the calls their sequence. The work is not on the protocol thread, so a
    /// long check does not stop a ping.
    async fn call(
        &self,
        work: impl FnOnce(&mut Session) -> Result<String, String> + Send + 'static,
    ) -> Result<String, String> {
        let mut session = self.session.clone().lock_owned().await;
        let done = tokio::task::spawn_blocking(move || {
            session.warm();
            work(&mut session)
        });
        done.await.map_err(|e| format!("FAILED: {e}"))?
    }
}

#[tool_router]
impl Server {
    #[tool(
        description = "Run a script that only reads. Language: see `run`",
        annotations(read_only_hint = true)
    )]
    async fn look(&self, Parameters(p): Parameters<LookParams>) -> Result<String, String> {
        self.call(move |s| s.look(&p)).await
    }

    #[tool(
        description = include_str!("../docs/tool.md"),
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn run(&self, Parameters(p): Parameters<RunParams>) -> Result<String, String> {
        self.call(move |s| {
            s.run(&p).map_err(|e| match e {
                Failure::Rejected(_) if s.has_kept() => format!("{e}\n{KEPT}"),
                _ => e.to_string(),
            })
        })
        .await
    }

    #[tool(
        description = "Take back the last scripts of `run`. Fails if others changed the files",
        annotations(read_only_hint = false, destructive_hint = true)
    )]
    async fn undo(&self, Parameters(p): Parameters<UndoParams>) -> Result<String, String> {
        self.call(move |s| s.undo(p.n.unwrap_or(1)).map_err(|e| e.to_string()))
            .await
    }
}

#[tool_handler]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::new(ServerCapabilities::builder().enable_tools().build());
        info.server_info = Implementation::new("hcode", env!("CARGO_PKG_VERSION"));
        info.instructions = Some(INSTRUCTIONS.into());
        info
    }
}

// One thread: the calls get the lock in the sequence of their arrival.
#[tokio::main(flavor = "current_thread")]
pub async fn serve(session: Session) -> Result<(), String> {
    let session = Arc::new(Mutex::new(session));
    let running = Server { session }.serve(stdio()).await;
    let running = running.map_err(|e| e.to_string())?;
    running.waiting().await.map_err(|e| e.to_string())?;
    Ok(())
}
