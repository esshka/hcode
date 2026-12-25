//! The plugin: its files agree with the program, and its hooks give what Claude Code reads.

use std::path::Path;
use std::process::Command;

use serde_json::Value;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/plugin");

fn json(name: &str) -> Value {
    let text = std::fs::read_to_string(Path::new(ROOT).join(name)).unwrap();
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn the_plugin_starts_this_program() {
    let plugin = json(".claude-plugin/plugin.json");
    assert_eq!(plugin["version"], env!("CARGO_PKG_VERSION"));
    let server = &plugin["mcpServers"]["hcode"];
    assert_eq!(
        (&server["command"], &server["args"][0]),
        (&"hcode".into(), &"mcp".into())
    );
    // Without it, the tools are hidden, and agents do not look for them.
    assert_eq!(server["alwaysLoad"], true);
    assert_eq!(
        json("../.claude-plugin/marketplace.json")["plugins"][0]["source"],
        "./plugin"
    );
}

#[test]
fn the_hooks_give_a_short_reminder() {
    let hooks = json("hooks/hooks.json");
    for event in ["SessionStart", "SubagentStart"] {
        let command = hooks["hooks"][event][0]["hooks"][0]["command"]
            .as_str()
            .unwrap();
        let out = Command::new("sh")
            .args(["-c", command])
            .env("CLAUDE_PLUGIN_ROOT", ROOT)
            .output()
            .unwrap();
        let out: Value = serde_json::from_slice(&out.stdout).unwrap();
        let out = &out["hookSpecificOutput"];
        assert_eq!(out["hookEventName"], event);
        // Each session pays for it.
        let text = out["additionalContext"].as_str().unwrap();
        assert!(text.len() <= 1300, "{} bytes", text.len());
        for name in ["context", "test", "peek", "again", "map"] {
            assert!(text.contains(name), "{name}");
        }
    }
}
