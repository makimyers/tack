//! The Antigravity (`agy`) side of the guard: one `tack-guard` PreToolUse entry in
//! `~/.gemini/config/hooks.json`.
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{json, Map, Value};

use crate::claude::{read, write};
use crate::paths::Paths;

const HOOK_KEY: &str = "tack-guard";

pub fn install_hook(paths: &Paths) -> Result<bool> {
    let file = paths.agy_hooks();
    let command = hook_command(paths);
    let desired = entry(&command);
    let Some(mut hooks) = read(&file)? else {
        let hooks = json!({ HOOK_KEY: desired });
        write(&file, &hooks)?;
        return Ok(true);
    };
    let obj = hooks
        .as_object_mut()
        .with_context(|| format!("{} is not a JSON object", file.display()))?;
    if obj.get(HOOK_KEY) == Some(&desired) {
        return Ok(false);
    }
    backup(paths, &file)?;
    obj.insert(HOOK_KEY.to_string(), desired);
    write(&file, &hooks)?;
    Ok(true)
}

pub fn remove_hook(paths: &Paths) -> Result<bool> {
    let file = paths.agy_hooks();
    let Some(mut hooks) = read(&file)? else {
        return Ok(false);
    };
    let obj = hooks
        .as_object_mut()
        .with_context(|| format!("{} is not a JSON object", file.display()))?;
    if obj.remove(HOOK_KEY).is_none() {
        return Ok(false);
    }
    let original = read(&paths.backup_dir().join("agy-hooks.json"))
        .ok()
        .flatten();
    if obj.is_empty() && original.is_none() {
        fs::remove_file(&file).with_context(|| format!("removing {}", file.display()))?;
        return Ok(true);
    }
    write(&file, &hooks)?;
    Ok(true)
}

pub fn hook_installed(paths: &Paths) -> bool {
    let desired = entry(&hook_command(paths));
    matches!(
        read(&paths.agy_hooks()),
        Ok(Some(Value::Object(map))) if map.get(HOOK_KEY) == Some(&desired)
    )
}

pub fn hook_command(paths: &Paths) -> String {
    let bin = paths.tack_bin().to_string_lossy().into_owned();
    let plain = bin
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+@".contains(c));
    let bin = if plain {
        bin
    } else {
        format!("'{}'", bin.replace('\'', r"'\''"))
    };
    // Antigravity expects JSON on stdout; fail closed if the tack binary cannot run.
    format!(
        r#"{bin} guard --harness agy || printf '{{"decision":"deny","reason":"Blocked by tack guard: guard failed to run"}}\n'"#
    )
}

fn entry(command: &str) -> Value {
    json!({
        "PreToolUse": [
            {
                "matcher": "*",
                "hooks": [
                    {
                        "type": "command",
                        "command": command
                    }
                ]
            }
        ]
    })
}

fn backup(paths: &Paths, file: &Path) -> Result<()> {
    let dest = paths.backup_dir().join("agy-hooks.json");
    if dest.exists() {
        return Ok(());
    }
    fs::create_dir_all(paths.backup_dir())
        .with_context(|| format!("creating {}", paths.backup_dir().display()))?;
    fs::copy(file, &dest).with_context(|| format!("backing up {}", file.display()))?;
    Ok(())
}

#[allow(dead_code)]
fn _keep_map_import(_: &Map<String, Value>) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::from_home(dir.path());
        (dir, paths)
    }

    fn hooks(paths: &Paths) -> Value {
        read(&paths.agy_hooks()).unwrap().unwrap()
    }

    #[test]
    fn fresh_install_creates_hooks_and_removal_deletes_it() {
        let (_d, paths) = setup();
        assert!(!hook_installed(&paths));
        assert!(install_hook(&paths).unwrap());
        assert!(hook_installed(&paths));
        assert!(!install_hook(&paths).unwrap());
        assert!(remove_hook(&paths).unwrap());
        assert!(!paths.agy_hooks().exists());
        assert!(!remove_hook(&paths).unwrap());
    }

    #[test]
    fn existing_hooks_keep_other_entries() {
        let (_d, paths) = setup();
        let original = r#"{"other-hook":{"PostToolUse":[]}}"#;
        fs::create_dir_all(paths.agy_hooks().parent().unwrap()).unwrap();
        fs::write(paths.agy_hooks(), original).unwrap();

        assert!(install_hook(&paths).unwrap());
        let h = hooks(&paths);
        assert!(h.get("other-hook").is_some());
        assert!(h.get(HOOK_KEY).is_some());
        assert!(hook_installed(&paths));

        assert!(remove_hook(&paths).unwrap());
        assert_eq!(hooks(&paths), json!({"other-hook": {"PostToolUse": []}}));
    }

    #[test]
    fn hook_fails_closed_when_tack_cannot_run() {
        let (_d, paths) = setup();
        let out = std::process::Command::new("sh")
            .args(["-c", &hook_command(&paths)])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0));
        let parsed: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(parsed["decision"], "deny");
    }
}
