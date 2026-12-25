//! The MCP server over stdio.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

use crate::bed::{Bed, has};
use crate::cli::HCODE;

struct Client {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Client {
    fn new(bed: &Bed) -> Client {
        let mut process = Command::new(HCODE)
            .arg("mcp")
            .current_dir(bed.dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = process.stdin.take().unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        Client {
            process,
            input,
            output,
        }
    }

    fn send(&mut self, message: Value) {
        writeln!(self.input, "{message}").unwrap();
    }

    /// Each line on stdout must be a protocol message.
    fn next(&mut self) -> Value {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let message: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line}"));
        assert_eq!(message["jsonrpc"], "2.0");
        message
    }

    fn start(&mut self) -> Value {
        self.send(
            json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"},
            }}),
        );
        let hello = self.next();
        self.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        hello
    }

    fn ask(&mut self, id: u64, tool: &str, arguments: Value) {
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": tool, "arguments": arguments}}));
    }

    fn call(&mut self, tool: &str, arguments: Value) -> (bool, String) {
        self.ask(1, tool, arguments);
        answer(&self.next())
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn answer(message: &Value) -> (bool, String) {
    let result = &message["result"];
    let text = result["content"][0]["text"].as_str();
    let text = text.unwrap_or_else(|| panic!("{message}"));
    (result["isError"] != true, text.to_string())
}

fn project() -> Bed {
    // An unused variable makes the compiler print a warning.
    Bed::cargo(&[(
        "src/lib.rs",
        "pub fn one() -> u8 {\n    let unused = 1;\n    1\n}\n\npub fn two() -> u8 {\n    one()\n}\n",
    )])
}

#[test]
fn a_session() {
    let bed = project();
    let old = bed.text("src/lib.rs");
    let mut client = Client::new(&bed);
    client.start();
    let (ok, out) = client.call("run", json!({"script": "again"}));
    assert!(!ok && !out.contains("is kept"), "{out}");
    let (ok, out) = client.call("run", json!({"script": "sym(\"one\") | rename(\"first\")"}));
    assert!(ok, "{out}");
    has(&out, &["src/lib.rs: 1 first, 7 two", "check: passed"]);
    let (ok, out) = client.call(
        "run",
        json!({"script": "sym(\"two\") | body | replace(\"gone()\")"}),
    );
    assert!(!ok && out.starts_with("REJECTED"), "{out}");
    has(&out, &["the script is kept"]);
    let (ok, out) = client.call("look", json!({"script": "sym(\"two\") | delete"}));
    assert!(!ok && out.contains("use `run`"), "{out}");
    has(&bed.text("src/lib.rs"), &["    first()\n"]);
    let (ok, out) = client.call("undo", json!({}));
    assert!(ok, "{out}");
    assert_eq!(bed.text("src/lib.rs"), old);
}

/// `rust-analyzer` starts with the first call, so it can read the files before or after a change.
#[test]
fn the_early_server_sees_the_first_change() {
    let bed = project();
    let mut client = Client::new(&bed);
    client.start();
    let more = "file(\"src/lib.rs\") | after(\"\\npub fn three() -> u8 {\\n    one()\\n}\\n\")";
    let (ok, out) = client.call("run", json!({"script": more, "check": "off"}));
    assert!(ok, "{out}");
    let (ok, out) = client.call("look", json!({"script": "sym(\"one\") | refs"}));
    assert!(ok, "{out}");
    has(&out, &["two", "three"]);
}

#[test]
fn the_definitions_are_small() {
    let bed = Bed::new(&[]);
    let mut client = Client::new(&bed);
    let hello = client.start();
    client.send(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
    let list = client.next();
    let tools = list["result"]["tools"].as_array().unwrap();
    let mut names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    names.sort_unstable();
    assert_eq!(names, ["look", "run", "undo"]);
    for t in tools {
        assert_eq!(t["annotations"]["readOnlyHint"], t["name"] == "look");
    }
    let instructions = hello["result"]["instructions"].as_str().unwrap();
    let size = list["result"]["tools"].to_string().len() + instructions.len();
    assert!(size <= 4000, "{size} bytes");
}

#[test]
fn calls_have_a_sequence_and_a_ping_does_not_wait() {
    let bed = project();
    let slow = "fn main() {\n    std::thread::sleep(std::time::Duration::from_secs(3));\n}\n";
    bed.write("build.rs", slow);
    let mut client = Client::new(&bed);
    client.start();
    client.ask(
        1,
        "run",
        json!({"script": "sym(\"two\") | body | replace(\"one() + 1\")"}),
    );
    client.ask(
        2,
        "run",
        json!({"script": "find(\"one() + 1\") | replace(\"one() + 2\")"}),
    );
    client.send(json!({"jsonrpc": "2.0", "id": 3, "method": "ping"}));
    let all = [client.next(), client.next(), client.next()];
    let ids: Vec<_> = all.iter().map(|m| m["id"].as_u64().unwrap()).collect();
    assert_eq!(ids, [3, 1, 2]);
    assert!(answer(&all[1]).0 && answer(&all[2]).0, "{all:?}");
    has(&bed.text("src/lib.rs"), &["one() + 2"]);
}
