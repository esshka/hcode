//! A small JSON-RPC client for one language server.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// Error codes of the protocol.
const CONTENT_MODIFIED: i64 = -32801;
const SERVER_CANCELLED: i64 = -32802;

/// A language server.
pub struct Program {
    pub name: &'static str,
    pub args: Vec<String>,
    /// The name of the language in the protocol.
    pub language: &'static str,
    /// It reads the project only after the first open file.
    pub needs_file: bool,
}
pub struct Client {
    process: Child,
    input: ChildStdin,
    messages: Receiver<Value>,
    next_id: u64,
    is_ready: bool,
    language: &'static str,
    /// The open files, with the last text that the server got.
    open: HashMap<PathBuf, (u64, String)>,
    /// The last version of each file that `clangd` has in its index, by URI.
    checked: HashMap<String, u64>,
}

impl Client {
    /// Starts the server and waits until it knows the project.
    pub fn start(program: &Program, root: &Path, limit: Duration) -> Result<Client, String> {
        let name = program.name;
        let mut process = Command::new(name)
            .args(&program.args)
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot start {name}: {e}"))?;
        let input = process.stdin.take().ok_or("no stdin")?;
        let output = process.stdout.take().ok_or("no stdout")?;
        let (send, messages) = channel();
        std::thread::spawn(move || {
            let mut output = BufReader::new(output);
            while let Some(message) = read(&mut output) {
                if send.send(message).is_err() {
                    break;
                }
            }
        });
        let mut client = Client {
            process,
            input,
            messages,
            next_id: 0,
            is_ready: false,
            language: program.language,
            open: HashMap::new(),
            checked: HashMap::new(),
        };
        let end = Instant::now() + limit;
        let resources = json!(["create", "rename", "delete"]);
        let result = client.request_until(
            "initialize",
            json!({
                "processId": std::process::id(),
                "rootUri": to_uri(root),
                "capabilities": {
                    "general": {"positionEncodings": ["utf-8"]},
                    // The name in versions of `clangd` that are older than the standard one.
                    "offsetEncoding": ["utf-8"],
                    "window": {"workDoneProgress": program.needs_file},
                    "textDocument": {"publishDiagnostics": {"versionSupport": true}},
                    "workspace": {"workspaceEdit": {
                        "documentChanges": true,
                        "resourceOperations": resources,
                    }},
                    "experimental": {"serverStatusNotification": true},
                },
                "initializationOptions": {
                    "checkOnSave": false,
                    "files": {"watcher": "server"},
                },
            }),
            end,
        )?;
        let encodings = [
            &result["capabilities"]["positionEncoding"],
            &result["offsetEncoding"],
        ];
        if encodings.iter().all(|e| **e != "utf-8") {
            return Err(format!("{name} does not support UTF-8 positions"));
        }
        client.notify("initialized", json!({}))?;
        if !program.needs_file {
            client.wait_ready(end)?;
        }
        Ok(client)
    }

    fn send(&mut self, mut message: Value) -> Result<(), String> {
        message["jsonrpc"] = "2.0".into();
        let text = message.to_string();
        write!(self.input, "Content-Length: {}\r\n\r\n{text}", text.len())
            .and_then(|_| self.input.flush())
            .map_err(|e| format!("the language server stopped: {e}"))
    }

    pub fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        self.send(json!({"method": method, "params": params}))
    }

    /// One message that is not an answer to a request of this client.
    fn handle(&mut self, message: &Value) -> Result<(), String> {
        let params = &message["params"];
        match message["method"].as_str() {
            Some("experimental/serverStatus") => self.is_ready = params["quiescent"] == true,
            Some("$/progress") if params["token"] == "backgroundIndexProgress" => {
                self.is_ready = params["value"]["kind"] == "end";
            }
            Some("textDocument/publishDiagnostics") => {
                if let (Some(uri), Some(version)) =
                    (params["uri"].as_str(), params["version"].as_u64())
                {
                    self.checked.insert(uri.to_string(), version);
                }
            }
            _ => {}
        }
        if let (Some(id), Some(method)) = (message.get("id"), message["method"].as_str()) {
            let count = message["params"]["items"].as_array().map_or(0, Vec::len);
            let result = match method {
                "workspace/configuration" => json!(vec![Value::Null; count]),
                _ => Value::Null,
            };
            self.send(json!({"id": id, "result": result}))?;
        }
        Ok(())
    }

    fn receive(&mut self, end: Instant) -> Result<Value, String> {
        let left = end.saturating_duration_since(Instant::now());
        self.messages.recv_timeout(left).map_err(|e| match e {
            RecvTimeoutError::Timeout => "the language server is not ready in time".to_string(),
            RecvTimeoutError::Disconnected => "the language server stopped".to_string(),
        })
    }

    fn wait_ready(&mut self, end: Instant) -> Result<(), String> {
        while let Ok(message) = self.messages.try_recv() {
            self.handle(&message)?;
        }
        while !self.is_ready {
            let message = self.receive(end)?;
            self.handle(&message)?;
        }
        Ok(())
    }

    fn request_until(
        &mut self,
        method: &str,
        params: Value,
        end: Instant,
    ) -> Result<Value, String> {
        loop {
            let mut answer = self.ask(method, &params, end)?;
            let error = &answer["error"];
            // The server got a change during the request: it wants the same request again.
            let again = [CONTENT_MODIFIED, SERVER_CANCELLED];
            if error["code"].as_i64().is_some_and(|c| again.contains(&c)) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
                self.wait_ready(end)?;
                continue;
            }
            return match error["message"].as_str() {
                Some(e) => Err(e.to_string()),
                None => Ok(answer["result"].take()),
            };
        }
    }

    fn ask(&mut self, method: &str, params: &Value, end: Instant) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({"id": id, "method": method, "params": params}))?;
        loop {
            let message = self.receive(end)?;
            if message.get("method").is_none() && message["id"] == id {
                return Ok(message);
            }
            self.handle(&message)?;
        }
    }

    pub fn request(
        &mut self,
        method: &str,
        params: Value,
        limit: Duration,
    ) -> Result<Value, String> {
        let end = Instant::now() + limit;
        self.wait_ready(end)?;
        self.request_until(method, params, end)
    }

    /// Gives the server this text. The file can be different on the disk, or not exist there.
    pub fn open(&mut self, path: &Path, text: &str) -> Result<(), String> {
        let uri = to_uri(path);
        let known = self
            .open
            .get(path)
            .map(|(version, old)| (*version, old == text));
        let version = match known {
            Some((_, true)) => return Ok(()),
            Some((version, false)) => version + 1,
            None => 1,
        };
        match known {
            None => self.notify(
                "textDocument/didOpen",
                json!({"textDocument": {
                    "uri": uri, "languageId": self.language, "version": version, "text": text,
                }}),
            )?,
            Some(_) => self.notify(
                "textDocument/didChange",
                json!({
                    "textDocument": {"uri": uri, "version": version},
                    "contentChanges": [{"text": text}],
                }),
            )?,
        }
        self.open
            .insert(path.to_path_buf(), (version, text.to_string()));
        Ok(())
    }

    pub fn close(&mut self, path: &Path) -> Result<(), String> {
        if self.open.remove(path).is_none() {
            return Ok(());
        }
        let uri = to_uri(path);
        self.checked.remove(&uri);
        self.notify(
            "textDocument/didClose",
            json!({"textDocument": {"uri": uri}}),
        )
    }

    /// Waits until the index of `clangd` has the last text of each open file.
    pub fn wait_checked(&mut self, limit: Duration) -> Result<(), String> {
        let end = Instant::now() + limit;
        let open = self.open.iter();
        let wanted: Vec<(String, u64)> = open.map(|(p, (v, _))| (to_uri(p), *v)).collect();
        for (uri, version) in wanted {
            while self.checked.get(&uri).is_none_or(|v| *v < version) {
                let message = self.receive(end)?;
                self.handle(&message)?;
            }
        }
        Ok(())
    }

    pub fn is_open(&self, path: &Path) -> bool {
        self.open.contains_key(path)
    }

    pub fn open_files(&self) -> Vec<PathBuf> {
        self.open.keys().cloned().collect()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn read(from: &mut impl BufRead) -> Option<Value> {
    let mut size = 0;
    loop {
        let mut line = String::new();
        if from.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            size = value.trim().parse().ok()?;
        }
    }
    let mut bytes = vec![0; size];
    from.read_exact(&mut bytes).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn to_uri(path: &Path) -> String {
    let mut out = "file://".to_string();
    #[cfg(windows)]
    let path = &{
        // `\\?\C:\a` is `/C:/a` in a URI.
        let text = path.to_string_lossy().replace('\\', "/");
        PathBuf::from(format!("/{}", text.trim_start_matches("//?/")))
    };
    for b in path.as_os_str().as_encoded_bytes() {
        match b {
            b'/' | b'-' | b'_' | b'.' | b'~' => out.push(*b as char),
            b':' if cfg!(windows) => out.push(':'),
            b if b.is_ascii_alphanumeric() => out.push(*b as char),
            b => out += &format!("%{b:02X}"),
        }
    }
    out
}

pub fn from_uri(uri: &str) -> Option<PathBuf> {
    let text = uri.strip_prefix("file://")?.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < text.len() {
        if text[at] == b'%' {
            let hex = std::str::from_utf8(text.get(at + 1..at + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(text[at]);
            at += 1;
        }
    }
    let text = String::from_utf8(out).ok()?;
    #[cfg(windows)]
    let text = {
        // The form of `canonicalize`: the server can send the drive in lower case.
        let (drive, rest) = text.strip_prefix('/')?.split_once(':')?;
        let rest = rest.replace('/', "\\");
        format!(r"\\?\{}:{rest}", drive.to_ascii_uppercase())
    };
    Some(PathBuf::from(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(not(windows))]
    fn uris_go_both_ways() {
        let path = Path::new("/a b/é#1/x-y_z.rs");
        let uri = to_uri(path);
        assert_eq!(uri, "file:///a%20b/%C3%A9%231/x-y_z.rs");
        assert_eq!(from_uri(&uri).unwrap(), path);
    }

    #[test]
    #[cfg(windows)]
    fn uris_go_both_ways() {
        let path = Path::new(r"\\?\C:\a b\é#1\x-y_z.rs");
        let uri = to_uri(path);
        assert_eq!(uri, "file:///C:/a%20b/%C3%A9%231/x-y_z.rs");
        assert_eq!(from_uri(&uri).unwrap(), path);
        // The other forms that a server sends.
        for uri in [
            "file:///c:/a%20b/%C3%A9%231/x-y_z.rs",
            "file:///c%3A/a%20b/%C3%A9%231/x-y_z.rs",
        ] {
            assert_eq!(from_uri(uri).unwrap(), path);
        }
        assert_eq!(to_uri(Path::new(r"C:\a")), "file:///C:/a");
    }

    fn program(name: &'static str) -> Program {
        Program {
            name,
            args: Vec::new(),
            language: "rust",
            needs_file: false,
        }
    }
    #[test]
    fn a_missing_program_is_an_error() {
        let limit = Duration::from_secs(1);
        let e = Client::start(&program("no-such-server"), Path::new("/"), limit)
            .err()
            .unwrap();
        assert!(e.contains("cannot start no-such-server"), "{e}");
    }

    #[test]
    fn a_program_that_stops_is_an_error() {
        let limit = Duration::from_secs(20);
        let e = Client::start(&program("true"), Path::new("/"), limit)
            .err()
            .unwrap();
        assert!(e.contains("stopped"), "{e}");
    }
}
