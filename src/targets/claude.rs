use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

use super::Target;
use crate::config::{CanonicalConfig, ServerDefinition};
use crate::fs_utils::atomic_write;

/// Claude Code (CLI) user-scope MCP servers.
///
/// Claude Code keeps these under the top-level `mcpServers` key of `~/.claude.json`
/// (or `$CLAUDE_CONFIG_DIR/.claude.json`). That same file holds Claude Code's own state
/// (account, projects, caches), so only the `mcpServers` key is ever replaced.
pub struct ClaudeTarget {
    path: PathBuf,
}

impl ClaudeTarget {
    pub fn new(path: Option<PathBuf>) -> Self {
        let p = path.unwrap_or_else(|| {
            std::env::var_os("CLAUDE_CONFIG_DIR")
                .map(|dir| PathBuf::from(dir).join(".claude.json"))
                .or_else(|| dirs::home_dir().map(|h| h.join(".claude.json")))
                .unwrap_or_else(|| PathBuf::from(".claude.json"))
        });
        Self { path: p }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Convert one canonical server into Claude Code's `mcpServers` entry shape.
    fn server_entry(server: &ServerDefinition) -> Value {
        let mut obj = Map::new();

        if let Some(url) = server.get_url() {
            let stype = server.server_type.as_deref().unwrap_or("http");
            obj.insert("type".to_string(), Value::String(stype.to_string()));
            obj.insert("url".to_string(), Value::String(url.to_string()));
            if let Some(headers) = server.get_headers() {
                obj.insert(
                    "headers".to_string(),
                    serde_json::to_value(headers).unwrap(),
                );
            }
        } else {
            obj.insert("type".to_string(), Value::String("stdio".to_string()));
            if let Some(ref cmd) = server.command {
                obj.insert("command".to_string(), Value::String(cmd.clone()));
            }
            if let Some(ref args) = server.args {
                obj.insert("args".to_string(), serde_json::to_value(args).unwrap());
            }
            if let Some(ref env) = server.env {
                obj.insert("env".to_string(), serde_json::to_value(env).unwrap());
            }
        }

        Value::Object(obj)
    }

    /// Build the full `~/.claude.json` document: everything outside `mcpServers` is kept as-is.
    /// Safe mode: only canonical servers are written; unmanaged Claude servers are preserved.
    pub fn build_doc(&self, config: &CanonicalConfig) -> Result<Value, String> {
        let mut root = if self.path.exists() {
            let text = fs::read_to_string(&self.path)
                .map_err(|e| format!("Failed to read {}: {}", self.path.display(), e))?;
            match serde_json::from_str::<Value>(&text)
                .map_err(|e| format!("Invalid JSON in {}: {}", self.path.display(), e))?
            {
                Value::Object(map) => map,
                _ => {
                    return Err(format!(
                        "Root of {} must be a JSON object",
                        self.path.display()
                    ));
                }
            }
        } else {
            Map::new()
        };

        let existing = match root.get("mcpServers") {
            None => Map::new(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => {
                return Err(format!(
                    "mcpServers in {} is not an object",
                    self.path.display()
                ));
            }
        };

        let mut servers_map = Map::new();

        // 1. Canonical servers. Claude Code has no per-server "disabled" flag in this file,
        //    so a server marked `enabled: false` is left out entirely.
        for (name, server) in &config.servers {
            if server.enabled == Some(false) {
                continue;
            }
            servers_map.insert(name.clone(), Self::server_entry(server));
        }

        // 2. Safe mode: keep any unmanaged servers already configured in Claude Code.
        for (name, raw_val) in existing {
            if !config.servers.contains_key(&name) {
                servers_map.insert(name, raw_val);
            }
        }

        root.insert("mcpServers".to_string(), Value::Object(servers_map));
        Ok(Value::Object(root))
    }
}

impl Target for ClaudeTarget {
    fn name(&self) -> &'static str {
        "claude"
    }

    fn sync(&self, config: &CanonicalConfig, dry_run: bool) -> Result<String, String> {
        let doc = self.build_doc(config)?;
        let formatted = serde_json::to_string_pretty(&doc)
            .map_err(|e| format!("Failed to serialize Claude config: {}", e))?;

        if dry_run {
            return Ok(format!("[claude] Would write {}", self.path.display()));
        }

        let updated = atomic_write(&self.path, &formatted)
            .map_err(|e| format!("Failed to write {}: {}", self.path.display(), e))?;

        if updated {
            Ok(format!("[claude] Updated {}", self.path.display()))
        } else {
            Ok(format!("[claude] Unchanged {}", self.path.display()))
        }
    }
}
