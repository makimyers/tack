//! The `craft-gate` component and the `tack look` / `judge` / `blender` / `asset` helpers.
//!
//! A local model stops at the first version that runs. The gate keeps a run that changed files from
//! ending until the model has looked at the result and scored it: in pi an extension
//! (`assets/pi/tack-craft.ts`, up to four rounds), in Claude Code a Stop hook (`tack craft-gate`,
//! one round, and only for build requests, since every round costs Claude usage).
use std::fs;
use std::io::Read;
use std::path::Path;

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

use crate::claude;
use crate::paths::{Harness, Paths};

const EXTENSION: &str = include_str!("../assets/pi/tack-craft.ts");
const EXT_MARKER: &str = "// tack-craft: written by tack.";
const HELPER: &str = include_str!("../assets/craft/craft.mjs");
/// The creature builder `tack blender creature` runs (also shipped in the craft skill).
const CREATURE: &str = include_str!("../skills/craft/scripts/creature.py");
const HOOK_TAG: &str = "craft-gate --harness claude";

/// Turns the gate on or off for one agent; true when something changed.
pub fn set(paths: &Paths, h: Harness, on: bool) -> Result<bool> {
    match h {
        Harness::Pi => set_extension(&paths.pi_craft_extension(), on),
        Harness::Claude => set_stop_hook(paths, on),
        Harness::Agy => Ok(false),
    }
}

pub fn installed(paths: &Paths, h: Harness) -> bool {
    match h {
        Harness::Pi => fs::read_to_string(paths.pi_craft_extension()).is_ok_and(|t| t == EXTENSION),
        Harness::Claude => {
            matches!(claude::read(&paths.claude_settings()), Ok(Some(s)) if stop_commands(&s).any(|c| c == hook_command(paths)))
        }
        Harness::Agy => true,
    }
}

fn set_extension(file: &Path, on: bool) -> Result<bool> {
    match fs::read_to_string(file) {
        Ok(have) if on && have == EXTENSION => Ok(false),
        Ok(have) if !have.contains(EXT_MARKER) => {
            if on {
                bail!(
                    "{} exists (not tack's); move it away, then retry",
                    file.display()
                );
            }
            Ok(false)
        }
        Ok(_) if !on => {
            fs::remove_file(file).with_context(|| format!("removing {}", file.display()))?;
            Ok(true)
        }
        Err(_) if !on => Ok(false),
        _ => {
            claude::write_text(file, EXTENSION)?;
            Ok(true)
        }
    }
}

fn hook_command(paths: &Paths) -> String {
    let bin = paths.tack_bin().to_string_lossy().into_owned();
    let plain = bin
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+@".contains(c));
    let bin = if plain {
        bin
    } else {
        format!("'{}'", bin.replace('\'', r"'\''"))
    };
    // A missing or crashed binary must never trap Claude in a turn, so failures pass.
    format!("{bin} {HOOK_TAG} || true")
}

fn stop_commands(settings: &Value) -> impl Iterator<Item = &str> {
    settings
        .pointer("/hooks/Stop")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|g| g.get("hooks")?.as_array())
        .flatten()
        .filter_map(|h| h.get("command")?.as_str())
}

fn set_stop_hook(paths: &Paths, on: bool) -> Result<bool> {
    let file = paths.claude_settings();
    let mut settings = match claude::read(&file)? {
        Some(s) => s,
        None if on => json!({}),
        None => return Ok(false),
    };
    let want = hook_command(paths);
    if on && stop_commands(&settings).any(|c| c == want) {
        return Ok(false);
    }
    let obj = settings
        .as_object_mut()
        .with_context(|| format!("{} is not a JSON object", file.display()))?;
    let hooks = obj
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .with_context(|| format!("{}: `hooks` is not an object", file.display()))?;
    let groups = hooks
        .entry("Stop")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .with_context(|| format!("{}: `hooks.Stop` is not a list", file.display()))?;
    let mut removed = false;
    groups.retain_mut(|g| {
        let Some(list) = g.get_mut("hooks").and_then(Value::as_array_mut) else {
            return true;
        };
        let before = list.len();
        list.retain(|h| {
            !h.get("command")
                .and_then(Value::as_str)
                .is_some_and(|c| c.contains(HOOK_TAG))
        });
        removed |= list.len() != before;
        !list.is_empty()
    });
    if on {
        groups.push(json!({"hooks": [{"type": "command", "command": want, "timeout": 30}]}));
    } else {
        if groups.is_empty() {
            hooks.remove("Stop");
        }
        if hooks.is_empty() {
            obj.remove("hooks");
        }
        if !removed {
            return Ok(false);
        }
    }
    claude::write(&file, &settings)?;
    Ok(true)
}

/// `tack look`, `judge`, `blender` and `asset`: runs the embedded helper with Node.
pub fn helper(cmd: &str, args: &[String]) -> Result<i32> {
    let file = std::env::temp_dir().join(format!("tack-craft-{}.mjs", env!("CARGO_PKG_VERSION")));
    if fs::read_to_string(&file).ok().as_deref() != Some(HELPER) {
        fs::write(&file, HELPER).with_context(|| format!("writing {}", file.display()))?;
    }
    let creature =
        std::env::temp_dir().join(format!("tack-creature-{}.py", env!("CARGO_PKG_VERSION")));
    if fs::read_to_string(&creature).ok().as_deref() != Some(CREATURE) {
        fs::write(&creature, CREATURE)
            .with_context(|| format!("writing {}", creature.display()))?;
    }
    let status = std::process::Command::new("node")
        .env("TACK_CREATURE_PY", &creature)
        .arg(&file)
        .arg(cmd)
        .args(args)
        .status()
        .context("running node (tack look needs Node.js 22 or newer)")?;
    Ok(status.code().unwrap_or(1))
}

// ---------- the Claude Code Stop hook ----------

const MAKE: &[&str] = &[
    "make",
    "create",
    "build",
    "design",
    "generate",
    "draw",
    "render",
    "animate",
    "prototype",
    "realistic",
    "aaa",
    "polish",
    "polished",
    "beautiful",
    "stunning",
    "game",
    "website",
    "3d",
];
const VISUAL: &[&str] = &[
    "3d",
    "three.js",
    "threejs",
    "webgl",
    "scene",
    "render",
    "model",
    "animation",
    "animated",
    "game",
    "page",
    "site",
    "website",
    "ui",
    "css",
    "svg",
    "image",
    "logo",
    "icon",
    "design",
    "visual",
    "realistic",
    "aaa",
    "shader",
    "canvas",
    "chart",
    "sprite",
    "level",
    "character",
];
const LOOK_TOOLS: &[&str] = &[
    "html_render",
    "preview_snapshot",
    "device_screenshot",
    "editor_screenshot",
];

fn has_word(text: &str, words: &[&str]) -> bool {
    let lower = text.to_lowercase();
    lower
        .split(|c: char| !(c.is_alphanumeric() || c == '.'))
        .map(|w| w.trim_end_matches('.'))
        .any(|w| words.contains(&w))
}

#[derive(Default, Debug, PartialEq)]
struct Turn {
    prompt: String,
    wrote: bool,
    looked: bool,
    ran: bool,
    last_text: String,
}

fn is_image(p: &str) -> bool {
    let p = p.to_lowercase();
    [".png", ".jpg", ".jpeg", ".webp", ".gif"]
        .iter()
        .any(|e| p.ends_with(e))
}

/// Notes and scores (QUALITY.md, README.md) are not the work: writing them needs no new look.
fn is_note(p: &str) -> bool {
    let p = p.to_lowercase();
    p.ends_with(".md") || p.ends_with(".txt")
}

/// Reads the transcript from the last prompt the person typed.
fn read_turn(transcript: &str) -> Turn {
    let mut t = Turn::default();
    for line in transcript.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let content = v.pointer("/message/content");
        match v.get("type").and_then(Value::as_str) {
            Some("user") if v.get("isMeta") != Some(&Value::Bool(true)) => {
                let text = match content {
                    Some(Value::String(s)) => Some(s.clone()),
                    Some(Value::Array(a)) => {
                        let texts: Vec<&str> = a
                            .iter()
                            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                            .filter_map(|b| b.get("text")?.as_str())
                            .collect();
                        (!texts.is_empty()).then(|| texts.join("\n"))
                    }
                    _ => None,
                };
                if let Some(text) = text {
                    let harness = text.trim_start().starts_with('<');
                    // A background task finishing starts a turn the owner did not ask for: the
                    // build request before it no longer applies. Other harness text (reminders)
                    // stays part of the current turn.
                    if text.contains("<task-notification>") {
                        t = Turn::default();
                    } else if !harness {
                        t = Turn {
                            prompt: text,
                            ..Turn::default()
                        };
                    }
                }
            }
            Some("assistant") => {
                let Some(Value::Array(blocks)) = content else {
                    continue;
                };
                let mut text = String::new();
                for b in blocks {
                    match b.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            text.push_str(b.get("text").and_then(Value::as_str).unwrap_or(""));
                            text.push('\n');
                        }
                        Some("tool_use") => {
                            let name = b.get("name").and_then(Value::as_str).unwrap_or("");
                            let input = b.get("input").cloned().unwrap_or(Value::Null);
                            let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or("");
                            match name {
                                "Write" | "Edit" | "MultiEdit" | "NotebookEdit"
                                    if is_note(s("file_path")) => {}
                                "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => {
                                    t.wrote = true;
                                    t.looked = false;
                                    t.ran = false;
                                }
                                "Read" if is_image(s("file_path")) => t.looked = true,
                                "Bash" => t.ran = true,
                                n if LOOK_TOOLS.iter().any(|l| n.ends_with(l)) => t.looked = true,
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
                if !text.trim().is_empty() {
                    t.last_text = text;
                }
            }
            _ => {}
        }
    }
    t
}

/// The reason to keep going, or None to let Claude stop.
fn verdict(t: &Turn) -> Option<String> {
    if !t.wrote || !has_word(&t.prompt, MAKE) {
        return None;
    }
    let visual = has_word(&t.prompt, VISUAL);
    let evidence = if visual { t.looked } else { t.looked || t.ran };
    let checked = t.last_text.lines().any(|l| {
        l.trim_start_matches(|c: char| !c.is_alphanumeric())
            .starts_with("Checked:")
    });
    if evidence && checked {
        return None;
    }
    let mut say = vec![
        "Quality gate (tack craft): this was a build request and the work is not proven yet."
            .to_string(),
    ];
    if !evidence {
        say.push(if visual {
            "Look at the real result since your last edit: `tack look <url-or-file> --shots 3 --every 1500` (add `--orbit` for 3D), then Read every screenshot.".into()
        } else {
            "Run the result (or its tests) on real input since your last edit, and read the output.".into()
        });
    }
    say.push("Score it 0-10 against what a top studio or expert would ship (the craft skill's QUALITY.md), fix anything below 8; for visual work also run `tack judge QUALITY.md <shots> --ref \"<subject>\"` for an independent verdict. Then reply with a line `Checked: <how you looked> — scores <check: n/10, ...>`. Do not call it done, realistic or AAA while a check is below 8.".into());
    Some(say.join(" "))
}

/// `tack craft-gate --harness claude`: Claude Code's Stop hook. Never fails closed.
pub fn gate_claude() -> i32 {
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        return 0;
    }
    let Ok(v) = serde_json::from_str::<Value>(&input) else {
        return 0;
    };
    if v.get("stop_hook_active").and_then(Value::as_bool) == Some(true) {
        return 0;
    }
    let Some(path) = v.get("transcript_path").and_then(Value::as_str) else {
        return 0;
    };
    let Ok(transcript) = fs::read_to_string(path) else {
        return 0;
    };
    let mut turn = read_turn(&transcript);
    if let Some(last) = v.get("last_assistant_message").and_then(Value::as_str) {
        turn.last_text = last.to_string();
    }
    if let Some(reason) = verdict(&turn) {
        println!("{}", json!({"decision": "block", "reason": reason}));
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(v: Value) -> String {
        v.to_string() + "\n"
    }
    fn user(text: &str) -> String {
        line(json!({"type": "user", "message": {"role": "user", "content": text}}))
    }
    fn tool(name: &str, input: Value) -> String {
        line(
            json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": name, "input": input}]}}),
        )
    }
    fn say(text: &str) -> String {
        line(json!({"type": "assistant", "message": {"content": [{"type": "text", "text": text}]}}))
    }

    #[test]
    fn a_build_that_was_never_looked_at_is_sent_back() {
        let t = read_turn(
            &(user("create a realistic 3d horse in threejs")
                + &tool("Write", json!({"file_path": "/p/main.js"}))
                + &say("Done: horse built")),
        );
        assert!(t.wrote && !t.looked);
        assert!(verdict(&t).unwrap().contains("tack look"));
    }

    #[test]
    fn a_looked_at_and_scored_build_may_stop() {
        let t = read_turn(
            &(user("create a realistic 3d horse")
                + &tool("Write", json!({"file_path": "/p/main.js"}))
                + &tool("Bash", json!({"command": "tack look /p"}))
                + &tool("Read", json!({"file_path": "/p/shots/shot-1.png"}))
                + &say("Horse ready.\nChecked: 3 shots — scores anatomy: 8/10\nDone: x\nNext: y")),
        );
        assert_eq!(verdict(&t), None);
    }

    #[test]
    fn an_edit_after_the_look_needs_a_new_look() {
        let t = read_turn(
            &(user("build a landing page")
                + &tool("Read", json!({"file_path": "/p/shot.png"}))
                + &tool("Edit", json!({"file_path": "/p/index.html"}))
                + &say("Checked: looked")),
        );
        assert!(verdict(&t).is_some());
    }

    #[test]
    fn writing_the_scores_needs_no_new_look() {
        let t = read_turn(
            &(user("create a realistic 3d horse")
                + &tool("Write", json!({"file_path": "/p/main.js"}))
                + &tool("Read", json!({"file_path": "/p/shots/shot-1.png"}))
                + &tool("Edit", json!({"file_path": "/p/QUALITY.md"}))
                + &say("Checked: looked — scores anatomy 8/10")),
        );
        assert_eq!(verdict(&t), None);
    }

    #[test]
    fn questions_and_plain_fixes_pass() {
        let t = read_turn(
            &(user("why does the test fail?") + &tool("Edit", json!({"file_path": "/p/a.rs"}))),
        );
        assert_eq!(verdict(&t), None);
        let t = read_turn(&(user("create a horse") + &say("which kind?")));
        assert_eq!(verdict(&t), None);
    }

    #[test]
    fn tool_results_and_reminders_do_not_reset_the_turn() {
        let t = read_turn(
            &(user("make a game")
                + &tool("Write", json!({"file_path": "/p/g.js"}))
                + &line(
                    json!({"type": "user", "message": {"content": [{"type": "tool_result", "content": "ok"}]}}),
                )
                + &user("<system-reminder>x</system-reminder>")),
        );
        assert_eq!(t.prompt, "make a game");
        assert!(t.wrote);
    }

    #[test]
    fn a_background_task_turn_is_not_the_build_request() {
        let t = read_turn(
            &(user("create a realistic 3d horse")
                + &tool("Write", json!({"file_path": "/p/main.js"}))
                + &say("Working on it.")
                + &user("<task-notification><task-id>x</task-id></task-notification>")
                + &say("Still running.")),
        );
        assert_eq!(verdict(&t), None);
    }

    #[test]
    fn stop_hook_is_added_once_and_removed_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::from_home(dir.path());
        fs::create_dir_all(paths.claude_settings().parent().unwrap()).unwrap();
        fs::write(paths.claude_settings(), r#"{"model": "opus"}"#).unwrap();
        assert!(set(&paths, Harness::Claude, true).unwrap());
        assert!(!set(&paths, Harness::Claude, true).unwrap());
        assert!(installed(&paths, Harness::Claude));
        assert!(set(&paths, Harness::Claude, false).unwrap());
        let after: Value =
            serde_json::from_str(&fs::read_to_string(paths.claude_settings()).unwrap()).unwrap();
        assert_eq!(after, json!({"model": "opus"}));
    }

    #[test]
    fn pi_extension_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::from_home(dir.path());
        assert!(set(&paths, Harness::Pi, true).unwrap());
        assert!(installed(&paths, Harness::Pi));
        assert!(!set(&paths, Harness::Pi, true).unwrap());
        assert!(set(&paths, Harness::Pi, false).unwrap());
        assert!(!paths.pi_craft_extension().exists());
    }
}
