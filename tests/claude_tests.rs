use mcp_sync::Target;
use mcp_sync::config::parse_canonical_str;
use mcp_sync::targets::ClaudeTarget;
use serde_json::Value;

const CANONICAL: &str = r#"{
    "servers": {
        "local-tool": {
            "command": "npx",
            "args": ["-y", "some-mcp@latest"],
            "env": { "TOKEN": "abc" }
        },
        "remote-docs": {
            "url": "https://mcp.example.com/mcp",
            "headers": { "Authorization": "Bearer t" }
        },
        "legacy-sse": {
            "type": "sse",
            "url": "https://sse.example.com/sse"
        },
        "off-server": {
            "command": "node",
            "args": ["off.js"],
            "enabled": false
        }
    }
}"#;

fn existing_claude_json() -> String {
    r#"{
  "numStartups": 7,
  "oauthAccount": { "emailAddress": "someone@example.com" },
  "projects": { "/home/someone/proj": { "allowedTools": [] } },
  "mcpServers": {
    "unmanaged-http": { "type": "http", "url": "https://keep.example.com/mcp" },
    "off-server": { "type": "stdio", "command": "node", "args": ["old.js"] },
    "local-tool": { "type": "stdio", "command": "old-cmd" }
  }
}"#
    .to_string()
}

fn read_json(path: &std::path::Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn test_claude_writes_canonical_servers_in_claude_shape() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".claude.json");
    std::fs::write(&path, existing_claude_json()).unwrap();

    let config = parse_canonical_str(CANONICAL).unwrap();
    let target = ClaudeTarget::new(Some(path.clone()));
    target.sync(&config, false).unwrap();

    let doc = read_json(&path);
    let servers = doc["mcpServers"].as_object().unwrap();

    assert_eq!(servers["local-tool"]["type"], "stdio");
    assert_eq!(servers["local-tool"]["command"], "npx");
    assert_eq!(servers["local-tool"]["args"][1], "some-mcp@latest");
    assert_eq!(servers["local-tool"]["env"]["TOKEN"], "abc");

    assert_eq!(servers["remote-docs"]["type"], "http");
    assert_eq!(servers["remote-docs"]["url"], "https://mcp.example.com/mcp");
    assert_eq!(
        servers["remote-docs"]["headers"]["Authorization"],
        "Bearer t"
    );

    assert_eq!(servers["legacy-sse"]["type"], "sse");
}

#[test]
fn test_claude_preserves_unrelated_state_and_unmanaged_servers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".claude.json");
    std::fs::write(&path, existing_claude_json()).unwrap();

    let config = parse_canonical_str(CANONICAL).unwrap();
    ClaudeTarget::new(Some(path.clone()))
        .sync(&config, false)
        .unwrap();

    let doc = read_json(&path);
    assert_eq!(doc["numStartups"], 7);
    assert_eq!(doc["oauthAccount"]["emailAddress"], "someone@example.com");
    assert_eq!(
        doc["projects"]["/home/someone/proj"]["allowedTools"],
        serde_json::json!([])
    );

    let servers = doc["mcpServers"].as_object().unwrap();
    assert_eq!(
        servers["unmanaged-http"]["url"],
        "https://keep.example.com/mcp"
    );
}

#[test]
fn test_claude_disabled_canonical_server_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".claude.json");
    std::fs::write(&path, existing_claude_json()).unwrap();

    let config = parse_canonical_str(CANONICAL).unwrap();
    ClaudeTarget::new(Some(path.clone()))
        .sync(&config, false)
        .unwrap();

    let doc = read_json(&path);
    let servers = doc["mcpServers"].as_object().unwrap();
    assert!(!servers.contains_key("off-server"));
}

#[test]
fn test_claude_creates_missing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".claude.json");

    let config = parse_canonical_str(CANONICAL).unwrap();
    let msg = ClaudeTarget::new(Some(path.clone()))
        .sync(&config, false)
        .unwrap();

    assert!(msg.starts_with("[claude] Updated"));
    let doc = read_json(&path);
    assert!(doc["mcpServers"]["remote-docs"].is_object());
}

#[test]
fn test_claude_second_run_is_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".claude.json");
    std::fs::write(&path, existing_claude_json()).unwrap();

    let config = parse_canonical_str(CANONICAL).unwrap();
    let target = ClaudeTarget::new(Some(path.clone()));
    target.sync(&config, false).unwrap();
    let msg = target.sync(&config, false).unwrap();

    assert!(msg.starts_with("[claude] Unchanged"), "got: {msg}");
}

#[test]
fn test_claude_dry_run_does_not_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".claude.json");
    let original = existing_claude_json();
    std::fs::write(&path, &original).unwrap();

    let config = parse_canonical_str(CANONICAL).unwrap();
    let msg = ClaudeTarget::new(Some(path.clone()))
        .sync(&config, true)
        .unwrap();

    assert!(msg.starts_with("[claude] Would write"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
}

#[test]
fn test_claude_refuses_invalid_json_without_touching_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".claude.json");
    std::fs::write(&path, "{ not json").unwrap();

    let config = parse_canonical_str(CANONICAL).unwrap();
    let result = ClaudeTarget::new(Some(path.clone())).sync(&config, false);

    assert!(result.is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
}

#[cfg(unix)]
#[test]
fn test_claude_keeps_private_file_mode() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".claude.json");
    std::fs::write(&path, existing_claude_json()).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();

    let config = parse_canonical_str(CANONICAL).unwrap();
    ClaudeTarget::new(Some(path.clone()))
        .sync(&config, false)
        .unwrap();

    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}
