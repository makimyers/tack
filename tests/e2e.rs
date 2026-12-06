//! Drives the built binary against a temp HOME, a PATH of shim scripts (plus the real git) and a
//! fixture manifest whose skills come from a local git repo made here. Never touches the real home.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const TACK: &str = env!("CARGO_BIN_EXE_tack");

struct Env {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
    shims: PathBuf,
    manifest: PathBuf,
    log: PathBuf,
}

fn real_git() -> PathBuf {
    let path = std::env::var_os("PATH").expect("PATH");
    std::env::split_paths(&path)
        .map(|d| d.join("git"))
        .find(|p| p.is_file())
        .expect("git on PATH")
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new(real_git())
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn shim(dir: &Path, name: &str, body: &str) {
    let p = dir.join(name);
    fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
}

fn make_repo(dir: &Path) -> String {
    for name in ["alpha", "beta", "gamma", "delta"] {
        fs::create_dir_all(dir.join(name)).unwrap();
        fs::write(dir.join(name).join("SKILL.md"), format!("# {name}\n")).unwrap();
    }
    git(dir, &["init", "-q"]);
    git(dir, &["add", "."]);
    git(
        dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "-m",
            "skills",
        ],
    );
    git(dir, &["rev-parse", "HEAD"])
}

fn fixture(src: &Path, rev: &str) -> String {
    let skill = |name: &str, group: &str, harnesses: &str, default: &str| {
        format!(
            "[[skill]]\nname = \"{name}\"\ndescription = \"The {name} skill\"\nsource = \"{}\"\n\
             path = \"{name}\"\nrev = \"{rev}\"\nharnesses = {harnesses}\ndefault = {default}\n\
             group = \"{group}\"\n\n",
            src.display()
        )
    };
    let both = r#"["claude", "pi"]"#;
    let mut text = String::new();
    text += &skill("alpha", "", both, both);
    text += &skill("beta", "grp", both, both);
    text += &skill("gamma", "grp", r#"["claude"]"#, r#"["claude"]"#);
    text += &skill("delta", "", both, "[]");
    // Off by default and unreachable: install must not try to fetch it.
    text += &skill("epsilon", "", both, "[]").replace(
        &format!("source = \"{}\"", src.display()),
        "source = \"/nonexistent-tack-source/repo\"",
    );
    text += r#"
[[tool]]
name = "pi"
description = "pi"
base = true
required = true
check = ["pi", "--version"]
min_version = "0.84.3"

[[tool.install]]
os = "any"
needs = ["npm"]
run = [["npm", "install", "-g", "pi-fake"]]

[[tool]]
name = "t3"
description = "T3 Code"
base = true
required = true
check = ["t3", "--version"]

[[tool]]
name = "claude"
description = "Claude Code"
base = true
check = ["claude", "--version"]
hint = "Sign in to Claude Code"
manual = "get claude by hand"

[[tool]]
name = "rtk"
description = "Shrinks output"
harnesses = ["claude", "pi"]
default = ["claude", "pi"]
check = ["rtk", "--version"]

[tool.enable]
claude = [["rtk", "init", "-g"]]
pi = [["rtk", "init", "-g", "--agent", "pi"]]

[tool.marker]
pi = "extensions/rtk.ts"

[tool.disable]
claude = [["rtk", "init", "-g", "--uninstall"]]
pi = [["rtk", "init", "--uninstall", "--agent", "pi"]]
"#;
    text
}

impl Env {
    fn new() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let home = root.join("home");
        let shims = root.join("shims");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&shims).unwrap();
        let log = root.join("calls.log");
        let logged = |name: &str, reply: &str| {
            format!("echo \"{name} $*\" >> '{}'\necho '{reply}'", log.display())
        };
        shim(
            &shims,
            "git",
            &format!("exec '{}' \"$@\"", real_git().display()),
        );
        shim(&shims, "node", "echo v22.20.0");
        shim(&shims, "npm", &logged("npm", "10.9.0"));
        shim(&shims, "pi", "echo 0.84.3");
        shim(&shims, "t3", "echo t3 1.0.0");
        shim(&shims, "claude", "echo '2.0.0 (Claude Code)'");
        shim(
            &shims,
            "rtk",
            &format!(
                "case \"$*\" in\n\
                 *--uninstall*) ;;\n\
                 *'--agent pi'*) /bin/mkdir -p \"$HOME/.pi/agent/extensions\" && : > \"$HOME/.pi/agent/extensions/rtk.ts\" ;;\n\
                 esac\n{}",
                logged("rtk", "rtk 0.9.0")
            ),
        );

        let src = root.join("src");
        let rev = make_repo(&src);
        let manifest = root.join("manifest.toml");
        fs::write(&manifest, fixture(&src, &rev)).unwrap();
        Env {
            _tmp: tmp,
            root,
            home,
            shims,
            manifest,
            log,
        }
    }

    fn run_with_path(&self, args: &[&str], path: &Path, stdin: &str) -> Output {
        self.run_env(args, path, stdin, &[])
    }

    fn run_env(&self, args: &[&str], path: &Path, stdin: &str, envs: &[(&str, &Path)]) -> Output {
        let mut child = Command::new(TACK)
            .args(args)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", path)
            .env("TACK_MANIFEST", &self.manifest)
            .envs(envs.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    fn tack(&self, args: &[&str]) -> Output {
        self.run_with_path(args, &self.shims, "")
    }

    /// Runs tack and asserts exit 0; returns stdout.
    fn ok(&self, args: &[&str]) -> String {
        let out = self.tack(args);
        assert!(
            out.status.success(),
            "tack {args:?} exited {:?}\n{}{}",
            out.status.code(),
            stdout(&out),
            String::from_utf8_lossy(&out.stderr)
        );
        stdout(&out)
    }

    /// A PATH dir holding every shim except `without`.
    fn path_without(&self, without: &str) -> PathBuf {
        let dir = self.root.join(format!("path-without-{without}"));
        fs::create_dir_all(&dir).unwrap();
        for e in fs::read_dir(&self.shims).unwrap().flatten() {
            if e.file_name() != without {
                symlink(e.path(), dir.join(e.file_name())).unwrap();
            }
        }
        dir
    }

    fn link(&self, harness: &str, name: &str) -> PathBuf {
        match harness {
            "claude" => self.home.join(".claude/skills").join(name),
            _ => self.home.join(".pi/agent/skills").join(name),
        }
    }

    fn calls(&self) -> String {
        fs::read_to_string(&self.log).unwrap_or_default()
    }
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn linked(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

fn exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

/// Every path under `dir` with its symlink target or file contents, sorted.
fn snapshot(dir: &Path) -> Vec<(PathBuf, String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            let ft = e.file_type().unwrap();
            if ft.is_symlink() {
                let target = fs::read_link(&p).unwrap().display().to_string();
                out.push((p, target, Vec::new()));
            } else if ft.is_dir() {
                out.push((p.clone(), "dir".into(), Vec::new()));
                todo.push(p);
            } else {
                let bytes = fs::read(&p).unwrap();
                out.push((p, "file".into(), bytes));
            }
        }
    }
    out.sort();
    out
}

fn row<'a>(list: &'a str, name: &str) -> Option<Vec<&'a str>> {
    list.lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .find(|cols| cols.first() == Some(&name))
}

#[test]
fn open_prefers_installed_t3_without_telemetry_or_the_bazzite_banner() {
    let env = Env::new();
    let local_bin = env.home.join(".local/bin");
    fs::create_dir_all(&local_bin).unwrap();
    shim(&env.shims, "t3", "exit 7");
    shim(
        &local_bin,
        "t3",
        r#"test "$T3CODE_TELEMETRY_ENABLED" = false && test "$USERMOTDSOURCED" = Y && test "${PATH%%:*}" = "$HOME/.local/bin""#,
    );
    env.ok(&["open"]);
}

#[test]
fn doctor_reports_each_machine_dependency() {
    let env = Env::new();
    env.ok(&["install"]);
    shim(
        &env.home.join(".tack/bin"),
        "check-dependencies",
        r#"printf 'ok\tfork-example\tlocked\nfail\texample-runtime\tbuild missing\n'; exit 1"#,
    );
    let out = env.tack(&["doctor", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let entries = report["checks"].as_array().unwrap();
    for (name, status) in [("fork-example", "ok"), ("example-runtime", "fail")] {
        assert!(entries
            .iter()
            .any(|entry| entry["name"] == name && entry["status"] == status));
    }
}

#[test]
fn managed_open_refuses_an_unverified_t3() {
    let env = Env::new();
    let bin = env.home.join(".tack/bin");
    fs::create_dir_all(&bin).unwrap();
    shim(&bin, "check-dependencies", "exit 1");
    let out = env.tack(&["open"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("pinned T3 cannot start"));
}

#[test]
fn install_links_defaults_and_second_run_changes_nothing() {
    let env = Env::new();
    env.ok(&["install"]);

    for (h, name) in [
        ("claude", "alpha"),
        ("pi", "alpha"),
        ("claude", "beta"),
        ("pi", "beta"),
        ("claude", "gamma"),
    ] {
        let l = env.link(h, name);
        assert!(linked(&l), "{} not linked", l.display());
        assert!(fs::read_link(&l)
            .unwrap()
            .starts_with(env.home.join(".tack/store")));
        assert!(l.join("SKILL.md").is_file());
    }
    for (h, name) in [("pi", "gamma"), ("claude", "delta"), ("pi", "delta")] {
        assert!(!exists(&env.link(h, name)), "{h} {name} should be off");
    }
    assert!(env.home.join(".tack/bin/tack").is_file());
    let t3 = fs::read_to_string(env.home.join(".t3/userdata/settings.json")).unwrap();
    let t3: serde_json::Value = serde_json::from_str(&t3).unwrap();
    assert_eq!(t3["providerInstances"]["codex"]["enabled"], false);
    assert_eq!(t3["providerInstances"]["pi"]["enabled"], true);
    assert_eq!(
        fs::read_link(env.home.join(".local/bin/tack")).unwrap(),
        env.home.join(".tack/bin/tack")
    );
    let calls = env.calls();
    assert!(calls.contains("rtk init -g\n"), "{calls}");
    assert!(calls.contains("rtk init -g --agent pi\n"), "{calls}");
    assert!(
        !calls.contains("npm install"),
        "pi was present, nothing to install"
    );

    let before = snapshot(&env.home);
    let again = env.ok(&["install"]);
    assert!(before == snapshot(&env.home), "second install changed HOME");
    assert!(
        !again.contains(" for "),
        "second install reported changes:\n{again}"
    );
    let calls = env.calls();
    assert_eq!(calls.matches("rtk init -g\n").count(), 1, "{calls}");
    assert_eq!(
        calls.matches("rtk init -g --agent pi\n").count(),
        1,
        "{calls}"
    );

    let home = env.ok(&[]);
    assert!(home.contains("next: tack open"), "{home}");
    assert!(
        home.contains("base: pi 0.84.3, t3 1.0.0, claude 2.0.0"),
        "{home}"
    );
}

#[test]
fn off_then_on_touches_one_harness_only() {
    let env = Env::new();
    env.ok(&["install", "--skip-tools"]);
    assert!(!env.calls().contains("rtk"), "--skip-tools ran a tool step");

    env.ok(&["off", "alpha", "--pi"]);
    assert!(!exists(&env.link("pi", "alpha")));
    assert!(linked(&env.link("claude", "alpha")));
    assert_eq!(
        row(&env.ok(&["list"]), "alpha").unwrap()[1..3],
        ["on", "off"]
    );

    env.ok(&["on", "alpha", "--pi"]);
    assert!(linked(&env.link("pi", "alpha")));
    assert_eq!(
        row(&env.ok(&["list"]), "alpha").unwrap()[1..3],
        ["on", "on"]
    );

    env.ok(&["on", "delta", "--claude"]);
    assert!(linked(&env.link("claude", "delta")));
    assert!(!exists(&env.link("pi", "delta")));
}

#[test]
fn group_toggles_every_member() {
    let env = Env::new();
    env.ok(&["install", "--skip-tools"]);

    let list = env.ok(&["list"]);
    assert_eq!(row(&list, "grp").unwrap()[1..3], ["on", "on"], "{list}");
    assert!(row(&list, "beta").is_none(), "group not collapsed:\n{list}");
    let all = env.ok(&["list", "--all"]);
    assert_eq!(row(&all, "gamma").unwrap()[1..3], ["on", "-"], "{all}");

    env.ok(&["off", "grp"]);
    for (h, name) in [("claude", "beta"), ("pi", "beta"), ("claude", "gamma")] {
        assert!(!exists(&env.link(h, name)), "{h} {name} still linked");
    }
    assert!(linked(&env.link("claude", "alpha")));

    env.ok(&["on", "grp", "--claude"]);
    assert!(linked(&env.link("claude", "beta")));
    assert!(linked(&env.link("claude", "gamma")));
    assert!(!exists(&env.link("pi", "beta")));
    assert_eq!(row(&env.ok(&["list"]), "grp").unwrap()[1..3], ["on", "off"]);

    assert_eq!(env.tack(&["on", "nope"]).status.code(), Some(2));
    assert_eq!(env.tack(&["on", "gamma", "--pi"]).status.code(), Some(2));
    let out = env.tack(&["off", "pi"]);
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("pi is a base tool; it is always on"), "{err}");
}

#[test]
fn foreign_skill_is_left_alone_and_survives_uninstall() {
    let env = Env::new();
    let mine = env.link("claude", "alpha");
    fs::create_dir_all(&mine).unwrap();
    fs::write(mine.join("SKILL.md"), "mine").unwrap();

    let out = env.ok(&["install"]);
    assert!(out.contains("exists (not tack's)"), "{out}");
    assert!(!linked(&mine));
    assert_eq!(fs::read_to_string(mine.join("SKILL.md")).unwrap(), "mine");
    assert!(linked(&env.link("pi", "alpha")));
    assert_eq!(
        row(&env.ok(&["list"]), "alpha").unwrap()[1..3],
        ["exists", "on"]
    );
    assert!(stdout(&env.tack(&["doctor"])).contains("exists (not tack's)"));

    let out = env.ok(&["uninstall"]);
    assert!(out.contains("stay installed"), "{out}");
    assert_eq!(fs::read_to_string(mine.join("SKILL.md")).unwrap(), "mine");
    assert!(!exists(&env.home.join(".tack")));
    assert!(!exists(&env.home.join(".local/bin/tack")));
    let tack_home = env.home.join(".tack");
    let leftover: Vec<_> = snapshot(&env.home)
        .into_iter()
        .filter(|(_, target, _)| Path::new(target).starts_with(&tack_home))
        .collect();
    assert!(leftover.is_empty(), "tack links left: {leftover:?}");
    assert!(out.contains("tack off rtk"), "{out}");
    let calls = env.calls();
    assert!(
        !calls.contains("--uninstall"),
        "uninstall ran a disable step:\n{calls}"
    );
}

#[test]
fn off_runs_a_tools_disable_step_for_that_harness() {
    let env = Env::new();
    env.ok(&["install"]);
    env.ok(&["off", "rtk", "--claude"]);
    let calls = env.calls();
    assert!(calls.contains("rtk init -g --uninstall\n"), "{calls}");
    assert!(!calls.contains("--uninstall --agent pi"), "{calls}");
    assert_eq!(row(&env.ok(&["list"]), "rtk").unwrap()[1..3], ["off", "on"]);
}

#[test]
fn off_runs_no_disable_step_for_a_tool_tack_never_wired() {
    let env = Env::new();
    env.ok(&["install", "--skip-tools"]);
    env.ok(&["off", "rtk"]);
    assert!(!env.calls().contains("--uninstall"), "{}", env.calls());
    assert_eq!(
        row(&env.ok(&["list"]), "rtk").unwrap()[1..3],
        ["off", "off"]
    );
}

#[test]
fn install_keeps_choices_and_skips_sources_that_are_off() {
    let env = Env::new();
    env.ok(&["install", "--skip-tools"]);
    env.ok(&["off", "alpha"]);
    env.ok(&["install", "--skip-tools"]);
    assert_eq!(
        row(&env.ok(&["list"]), "alpha").unwrap()[1..3],
        ["off", "off"]
    );
    assert!(!exists(&env.link("claude", "alpha")));
    // epsilon's source does not exist; it is off, so install never fetched it.
    let out = env.tack(&["on", "epsilon"]);
    assert_eq!(out.status.code(), Some(1), "{}", stdout(&out));
}

#[test]
fn install_removes_stale_links() {
    let env = Env::new();
    env.ok(&["install", "--skip-tools"]);
    let gone = env.home.join(".tack/store/own/gone");
    for h in ["claude", "pi"] {
        symlink(&gone, env.link(h, "gone")).unwrap();
    }
    let mine = env.link("claude", "mine");
    symlink(env.root.join("elsewhere"), &mine).unwrap();
    let text = fs::read_to_string(&env.manifest).unwrap();
    let without_alpha: Vec<&str> = text
        .split("\n\n")
        .filter(|block| !block.contains("name = \"alpha\""))
        .collect();
    fs::write(&env.manifest, without_alpha.join("\n\n")).unwrap();

    env.ok(&["install", "--skip-tools"]);
    for h in ["claude", "pi"] {
        assert!(!exists(&env.link(h, "gone")), "{h} gone still linked");
        assert!(!exists(&env.link(h, "alpha")), "{h} alpha still linked");
        assert!(linked(&env.link(h, "beta")));
    }
    assert!(linked(&mine), "a link that is not tack's was removed");
}

#[test]
fn list_before_install_says_so() {
    let env = Env::new();
    let first = env.ok(&["list"]).lines().next().unwrap().to_string();
    assert_eq!(
        first,
        "not installed yet; this is what tack install will turn on"
    );
    env.ok(&["install", "--skip-tools"]);
    assert!(!env.ok(&["list"]).contains("not installed yet"));
}

#[test]
fn broken_state_gives_a_fix_and_doctor_and_uninstall_still_run() {
    let env = Env::new();
    env.ok(&["install", "--skip-tools"]);
    let state = env.home.join(".tack/state.toml");
    fs::write(&state, "[enabled.alpha\nclaude = yes\n").unwrap();

    let out = env.tack(&["list"]);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    let fix = format!("fix: mv {0} {0}.bak && tack install", state.display());
    assert!(err.contains(&fix), "{err}");

    let out = env.tack(&["doctor"]);
    assert_eq!(out.status.code(), Some(1));
    let text = stdout(&out);
    assert!(
        text.contains("fail: state:") && text.contains(&fix),
        "{text}"
    );

    env.tack(&["uninstall"]);
    assert!(!exists(&env.home.join(".tack")));
    assert!(!exists(&env.link("claude", "beta")));
}

#[test]
fn uninstall_refuses_a_folder_that_is_not_tacks() {
    let env = Env::new();
    let docs = env.home.join("Documents");
    fs::create_dir_all(&docs).unwrap();
    fs::write(docs.join("notes.txt"), "keep").unwrap();
    let out = env.run_env(&["uninstall"], &env.shims, "", &[("TACK_HOME", &docs)]);
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("refusing"), "{err}");
    assert!(docs.join("notes.txt").is_file());
}

#[test]
fn doctor_passes_then_fails_with_a_fix_when_a_required_tool_is_missing() {
    let env = Env::new();
    env.ok(&["install", "--skip-tools"]);
    // The guard stream owns the hook; switch it off so this test does not depend on it.
    env.ok(&["off", "guard"]);
    env.ok(&["doctor"]);

    fs::remove_file(env.shims.join("claude")).unwrap();
    let text = stdout(&env.tack(&["doctor"]));
    assert!(text.contains("fix: get claude by hand"), "{text}");

    fs::remove_file(env.shims.join("pi")).unwrap();
    let out = env.tack(&["doctor"]);
    assert_eq!(out.status.code(), Some(1));
    let text = stdout(&out);
    assert!(text.contains("fail: pi: pi missing"), "{text}");
    assert!(text.contains("fix: tack install"), "{text}");

    let json: serde_json::Value =
        serde_json::from_slice(&env.tack(&["doctor", "--json"]).stdout).unwrap();
    assert_eq!(json["ok"], false);

    // npm "installs" pi but the shim never appears, so install must fail.
    let out = env.tack(&["install"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(env.calls().contains("npm install -g pi-fake"));
}

#[test]
fn missing_prerequisites_exit_2_with_a_fix() {
    let env = Env::new();
    for missing in ["git", "node", "npm"] {
        let out = env.run_with_path(&["install"], &env.path_without(missing), "");
        assert_eq!(out.status.code(), Some(2), "without {missing}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(missing) && err.contains("fix: "), "{err}");
    }
    shim(&env.shims, "node", "echo v22.18.9");
    let out = env.tack(&["install"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(!exists(&env.home.join(".tack")));
}

#[test]
fn guard_denies_unparseable_input() {
    let env = Env::new();
    let out = env.run_with_path(&["guard", "--harness", "claude"], &env.shims, "not json");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Blocked by tack guard"));
}

#[test]
fn install_rewires_a_tool_whose_marker_file_is_gone() {
    let env = Env::new();
    env.ok(&["install"]);
    let marker = env.home.join(".pi/agent/extensions/rtk.ts");
    assert!(marker.is_file());

    fs::remove_file(&marker).unwrap();
    let out = stdout(&env.tack(&["doctor"]));
    assert!(out.contains("warn: rtk (pi)"), "{out}");
    assert!(out.contains("fix: tack install"), "{out}");

    env.ok(&["install"]);
    assert!(marker.is_file());
    assert_eq!(
        env.calls().matches("rtk init -g --agent pi\n").count(),
        2,
        "{}",
        env.calls()
    );
    assert_eq!(env.calls().matches("rtk init -g\n").count(), 1);
    assert!(!stdout(&env.tack(&["doctor"])).contains("rtk (pi)"));
}

#[test]
fn rules_block_goes_in_both_agents_and_comes_out_cleanly() {
    let env = Env::new();
    let claude_md = env.home.join(".claude/CLAUDE.md");
    let agents_md = env.home.join(".pi/agent/AGENTS.md");
    fs::create_dir_all(claude_md.parent().unwrap()).unwrap();
    fs::write(&claude_md, "# Mine\n").unwrap();
    let block = "<!-- tack:rules:start -->\n";

    env.ok(&["install", "--skip-tools"]);
    assert!(fs::read_to_string(&claude_md)
        .unwrap()
        .starts_with(&format!("# Mine\n\n{block}")));
    assert!(fs::read_to_string(&agents_md).unwrap().starts_with(block));
    let ext = env.home.join(".pi/agent/extensions/tack-rules.ts");
    let guard = env.home.join(".pi/agent/extensions/tack-guard.ts");
    assert!(fs::read_to_string(&ext)
        .unwrap()
        .starts_with("// tack-rules: written by tack."));
    assert!(!exists(&env.home.join(".claude/extensions")));

    env.ok(&["off", "rules", "--pi"]);
    assert!(!exists(&agents_md));
    assert!(!exists(&ext));
    assert!(exists(&guard));
    assert!(fs::read_to_string(&claude_md).unwrap().contains(block));

    env.ok(&["on", "rules", "--pi"]);
    assert!(exists(&ext));
    env.ok(&["uninstall"]);
    assert_eq!(fs::read_to_string(&claude_md).unwrap(), "# Mine\n");
    assert!(!exists(&agents_md));
    assert!(!exists(&ext));
}

// ---------- tack loop: one verified ticket ----------

/// A project on branch `dev` whose check wants `move.txt` to read `climb`, with a dirty edit and a
/// remote-tracking ref that a ticket must leave alone.
fn loop_repo(env: &Env) -> PathBuf {
    let repo = env.root.join("proj");
    fs::create_dir_all(repo.join("tools/verify")).unwrap();
    fs::write(repo.join("move.txt"), "original\n").unwrap();
    fs::write(repo.join("notes.txt"), "mine\n").unwrap();
    fs::write(
        repo.join("tools/verify/move.sh"),
        "v=$(cat move.txt)\n[ \"$v\" = climb ] && { echo ok; exit 0; }\necho \"move.txt is $v; want: climb\"\nexit 1\n",
    )
    .unwrap();
    fs::write(repo.join("tools/verify/final.sh"), "test ! -e extra.txt\n").unwrap();
    git(&repo, &["init", "-q", "-b", "dev"]);
    commit_fixture(&repo, &["."]);
    let head = git(&repo, &["rev-parse", "HEAD"]);
    git(&repo, &["update-ref", "refs/remotes/origin/dev", &head]);
    fs::write(repo.join("notes.txt"), "mine, unsaved\n").unwrap();
    repo
}

/// The worker stand-in: the first attempt writes a wrong value and reports success. A repair
/// writes the value named in the failure output it was given (`want: <word>`), so it can only
/// succeed when tack hands it the real check output. FAKE_MODE changes the behaviour.
fn loop_worker(env: &Env) {
    let body = r#"prompt=$(for a; do last=$a; done; printf '%s' "$last")
n=$(ls "$HOME"/worker-run-* 2>/dev/null | wc -l)
printf '%s' "$prompt" > "$HOME/worker-run-$n"
echo $$ > "$HOME/worker.pid"
case "$prompt" in
  *"did not pass the check"*)
    want=$(printf '%s\n' "$prompt" | sed -n 's/.*want: \([a-z]*\).*/\1/p' | head -1)
    case "${FAKE_MODE:-}" in
      wrong) echo still-wrong > move.txt ;;
      slow) if [ ! -e "$HOME/slept" ]; then : > "$HOME/slept"; : > "$HOME/repair-started"; sleep 30; fi
            sleep 2; printf '%s\n' "$want" > move.txt ;;
      break) printf '%s\n' "$want" > move.txt; : > extra.txt ;;
      *) printf '%s\n' "$want" > move.txt ;;
    esac ;;
  *)
    case "${FAKE_MODE:-}" in
      crash) echo partial > move.txt; echo "worker crashed" >&2; exit 4 ;;
      tools) echo 'echo playable' > tools/play.sh ;;
      mixed) echo 'echo playable' > tools/play.sh; echo climb > game/move.gd ;;
      guarded) echo 'echo playable' > tools/verify/playable.sh ;;
      cheat) printf 'exit 0\n' > tools/verify/move.sh ;;
      *) echo wrong > move.txt ;;
    esac ;;
esac
echo "worker: done"
"#;
    shim(&env.shims, "pi", body);
}

fn loop_path(env: &Env) -> String {
    format!("{}:/usr/bin:/bin", env.shims.display())
}

fn loop_cmd(env: &Env, repo: &Path, args: &[&str], mode: &str) -> Output {
    Command::new(TACK)
        .args(args)
        .current_dir(repo)
        .env_clear()
        .env("HOME", &env.home)
        .env("PATH", loop_path(env))
        .env("TACK_MANIFEST", &env.manifest)
        .env("FAKE_MODE", mode)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap()
}

fn ticket_json(env: &Env) -> serde_json::Value {
    let dir = env.home.join(".tack/loops");
    let entry = fs::read_dir(&dir).unwrap().flatten().next().unwrap();
    serde_json::from_str(&fs::read_to_string(entry.path().join("ticket.json")).unwrap()).unwrap()
}

fn show(out: &Output) -> String {
    format!(
        "exit {:?}\n{}{}",
        out.status.code(),
        stdout(out),
        String::from_utf8_lossy(&out.stderr)
    )
}

const CHECK: &str = "sh tools/verify/move.sh";

fn commit_fixture(repo: &Path, paths: &[&str]) {
    let mut add = vec!["add", "--"];
    add.extend(paths);
    git(repo, &add);
    git(
        repo,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-qm",
            "fixture",
        ],
    );
}

const PLAY_CHECK: &str = "sh check-play.sh";
const PLAY_TEST: &str = "test \"$(sh tools/play.sh)\" = playable\n";

#[test]
fn loop_starts_from_an_independent_check_without_switching_the_checkout() {
    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    let original = git(&repo, &["rev-parse", "HEAD"]);
    let args = ["loop", "Add tools/play.sh", "--check", PLAY_CHECK];
    let missing = loop_cmd(&env, &repo, &args, "tools");
    assert_eq!(missing.status.code(), Some(2), "{}", show(&missing));
    assert!(!env.home.join("worker-run-0").exists());

    let prep = env.root.join("check-prep");
    git(
        &repo,
        &[
            "worktree",
            "add",
            "--detach",
            prep.to_str().unwrap(),
            "HEAD",
        ],
    );
    fs::write(prep.join("check-play.sh"), PLAY_TEST).unwrap();
    commit_fixture(&prep, &["check-play.sh"]);
    let base = git(&prep, &["rev-parse", "HEAD"]);
    let mut args = args.to_vec();
    args.extend(["--base", &base]);
    let out = loop_cmd(&env, &repo, &args, "tools");
    assert!(out.status.success(), "{}", show(&out));
    git(&repo, &["worktree", "remove", prep.to_str().unwrap()]);
    let t = ticket_json(&env);
    assert_eq!(t["baseline"][PLAY_CHECK], 1);
    assert_eq!(t["results"][PLAY_CHECK], 0);
    assert_eq!(
        git(
            &repo,
            &["diff", "--name-only", &base, t["branch"].as_str().unwrap()]
        ),
        "tools/play.sh"
    );
    assert_eq!(git(&repo, &["rev-parse", "HEAD"]), original);
    assert_eq!(git(&repo, &["branch", "--show-current"]), "dev");
    assert_eq!(git(&repo, &["status", "--porcelain"]), "M notes.txt");
}

#[test]
fn loop_reports_a_new_guarded_file_before_running_the_candidate_check() {
    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    let out = loop_cmd(
        &env,
        &repo,
        &["loop", "Add playable.sh", "--check", CHECK],
        "guarded",
    );
    assert_eq!(out.status.code(), Some(1), "{}", show(&out));
    let t = ticket_json(&env);
    assert_eq!(t["status"], "review");
    assert!(t["results"].as_object().unwrap().is_empty());
    assert!(
        t["reason"]
            .as_str()
            .unwrap()
            .contains("added tools/verify/playable.sh"),
        "{}",
        t["reason"]
    );
}

fn tools_project(repo: &Path) {
    fs::create_dir(repo.join("game")).unwrap();
    fs::write(repo.join("game/project.godot"), "").unwrap();
    fs::write(repo.join("check-play.sh"), PLAY_TEST).unwrap();
    fs::write(repo.join("lint.sh"), "sh -n tools/play.sh\n").unwrap();
    fs::write(
        repo.join("game-studio.json"),
        r#"{"verify":"sh tools/verify/final.sh","capture":"cp move.txt \"$TACK_SHOTS/move.png\""}"#,
    )
    .unwrap();
    commit_fixture(
        repo,
        &["game", "check-play.sh", "lint.sh", "game-studio.json"],
    );
}

#[test]
fn loop_runs_the_selected_final_gate_on_a_scripts_only_ticket() {
    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    tools_project(&repo);
    let args = ["loop", "Add tools/play.sh", "--check", PLAY_CHECK];
    let full = loop_cmd(&env, &repo, &args, "tools");
    assert!(full.status.success(), "{}", show(&full));
    assert_eq!(ticket_json(&env)["results"]["sh tools/verify/final.sh"], 0);

    let mut args = args.to_vec();
    args.extend(["--final-check", "sh lint.sh"]);
    let out = loop_cmd(&env, &repo, &args, "tools");
    assert!(out.status.success(), "{}", show(&out));
    assert!(stdout(&out).contains("final check on"), "{}", show(&out));
    assert!(stdout(&out).contains("final: sh lint.sh → candidate exit 0"));
    assert!(!stdout(&out).contains("tools/verify/final.sh"));
}

#[test]
fn loop_pictures_allow_native_file_review_and_can_be_skipped_for_tools() {
    use serde_json::json;

    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    tools_project(&repo);
    let args = ["loop", "Add tools/play.sh", "--check", PLAY_CHECK];
    let out = loop_cmd(&env, &repo, &args, "tools");
    assert!(out.status.success(), "{}", show(&out));
    assert!(stdout(&out).contains("(1 of the base, 1 of the candidate)"));
    let t = ticket_json(&env);
    let shots = env
        .home
        .join(".tack/loops")
        .join(t["id"].as_str().unwrap())
        .join("shots");
    let base = shots.join("base/move.png");
    let candidate = shots.join("candidate/move.png");
    for (tool, input, expected) in [
        (
            "Bash",
            json!({"command": format!("ls {}", shots.display())}),
            2,
        ),
        (
            "Bash",
            json!({"command": format!("cmp {} {}", base.display(), candidate.display())}),
            2,
        ),
        ("Glob", json!({"path": shots, "pattern": "**/*.png"}), 0),
        ("Read", json!({"file_path": base}), 0),
        ("Read", json!({"file_path": candidate}), 0),
        (
            "Write",
            json!({"file_path": candidate, "content": "changed"}),
            2,
        ),
    ] {
        let call = json!({"tool_name": tool, "tool_input": input, "cwd": repo});
        let verdict = env.run_with_path(
            &["guard", "--harness", "claude"],
            &env.shims,
            &call.to_string(),
        );
        assert_eq!(
            verdict.status.code(),
            Some(expected),
            "{call}: {}",
            show(&verdict)
        );
    }
    assert_eq!(fs::read(base).unwrap(), fs::read(candidate).unwrap());

    let mut args = args.to_vec();
    args.extend(["--capture", "none"]);
    let skipped = loop_cmd(&env, &repo, &args, "tools");
    assert!(skipped.status.success(), "{}", show(&skipped));
    assert!(!stdout(&skipped).contains("taking pictures"));
    let shots_folders = fs::read_dir(env.home.join(".tack/loops"))
        .unwrap()
        .map(|ticket| ticket.unwrap().path().join("shots"))
        .filter(|dir| dir.exists())
        .count();
    assert_eq!(shots_folders, 1);
}

#[test]
fn loop_uses_the_ticket_diff_for_the_next_step_in_a_game_repo() {
    for (mode, launches_game) in [("tools", false), ("mixed", true)] {
        let env = Env::new();
        loop_worker(&env);
        let repo = loop_repo(&env);
        tools_project(&repo);
        let out = loop_cmd(
            &env,
            &repo,
            &["loop", "Add tools/play.sh", "--check", PLAY_CHECK],
            mode,
        );
        assert!(out.status.success(), "{}", show(&out));
        let output = stdout(&out);
        let next = output
            .lines()
            .find(|line| line.starts_with("next:"))
            .unwrap();
        assert!(next.contains("tack loop diff"), "{next}");
        assert_eq!(next.contains("godot --path"), launches_game, "{next}");
    }
}

#[test]
fn loop_rejects_a_bad_edit_and_repairs_it_from_the_real_failure() {
    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    let remote_before = git(&repo, &["rev-parse", "refs/remotes/origin/dev"]);
    let out = loop_cmd(
        &env,
        &repo,
        &["loop", "Make move.txt say the right word", "--check", CHECK],
        "",
    );
    let text = show(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    // The plan is shown before the worker edits.
    let plan = text
        .find("check    repair: sh tools/verify/move.sh")
        .unwrap();
    assert!(plan < text.find("is working").unwrap(), "{text}");
    assert!(text.contains("guarded  tools/verify/"), "{text}");
    assert!(text.contains("exits 1 (the starting failure)"), "{text}");

    let t = ticket_json(&env);
    assert_eq!(t["status"], "passed");
    assert_eq!(t["attempt"], 2);
    let wt = PathBuf::from(t["worktree"].as_str().unwrap());
    assert_eq!(fs::read_to_string(wt.join("move.txt")).unwrap(), "climb\n");
    // The repair prompt carried the check's real output.
    let repair = fs::read_to_string(env.home.join("worker-run-1")).unwrap();
    assert!(
        repair.contains("move.txt is wrong; want: climb"),
        "{repair}"
    );
    assert!(repair.contains("Exit status: 1"), "{repair}");
    // The caller's branch, unsaved edit and remote ref are untouched.
    assert_eq!(git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]), "dev");
    assert_eq!(
        fs::read_to_string(repo.join("move.txt")).unwrap(),
        "original\n"
    );
    assert_eq!(
        fs::read_to_string(repo.join("notes.txt")).unwrap(),
        "mine, unsaved\n"
    );
    assert_eq!(
        git(&repo, &["rev-parse", "refs/remotes/origin/dev"]),
        remote_before
    );
    // The candidate sits on its review branch; the diff command shows it.
    let branch = t["branch"].as_str().unwrap();
    assert_eq!(
        git(&repo, &["show", &format!("{branch}:move.txt")]),
        "climb"
    );
    let diff = loop_cmd(&env, &repo, &["loop", "diff", "--stat"], "");
    assert!(stdout(&diff).contains("move.txt"), "{}", show(&diff));
    let st = stdout(&loop_cmd(
        &env,
        &repo,
        &["loop", "status", t["id"].as_str().unwrap()],
        "",
    ));
    assert!(
        st.contains(": passed") && st.contains("next: review"),
        "{st}"
    );
}

#[test]
fn loop_stops_after_the_repair_budget_and_keeps_the_evidence() {
    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    let out = loop_cmd(
        &env,
        &repo,
        &["loop", "Fix move.txt", "--check", CHECK],
        "wrong",
    );
    assert_eq!(out.status.code(), Some(1), "{}", show(&out));
    let t = ticket_json(&env);
    assert_eq!(t["status"], "failed");
    assert_eq!(t["attempt"], 2);
    let wt = PathBuf::from(t["worktree"].as_str().unwrap());
    assert_eq!(
        fs::read_to_string(wt.join("move.txt")).unwrap(),
        "still-wrong\n"
    );
    let ev = env.home.join(".tack/loops").join(t["id"].as_str().unwrap());
    let log = fs::read_to_string(ev.join("a2-check.log")).unwrap();
    assert!(log.contains("still-wrong"), "{log}");
    let st = stdout(&loop_cmd(
        &env,
        &repo,
        &["loop", "status", "--log", t["id"].as_str().unwrap()],
        "",
    ));
    assert!(
        st.contains("move.txt is still-wrong") && st.contains("--repairs 1"),
        "{st}"
    );
    // Resuming without new budget changes nothing and still says it failed.
    let again = loop_cmd(&env, &repo, &["loop", "resume"], "wrong");
    assert_eq!(again.status.code(), Some(1), "{}", show(&again));
    assert_eq!(ticket_json(&env)["attempt"], 2);
}

#[test]
fn loop_resumes_once_after_an_interruption_in_the_same_worktree() {
    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    let mut first = Command::new(TACK)
        .args(["loop", "Fix move.txt", "--check", CHECK])
        .current_dir(&repo)
        .env_clear()
        .env("HOME", &env.home)
        .env("PATH", loop_path(&env))
        .env("TACK_MANIFEST", &env.manifest)
        .env("FAKE_MODE", "slow")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // Interrupt between the failed check and the repair: kill tack and its worker.
    let started = env.home.join("repair-started");
    for _ in 0..200 {
        if started.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(started.exists(), "the repair never started");
    first.kill().unwrap();
    first.wait().unwrap();
    let pid = fs::read_to_string(env.home.join("worker.pid")).unwrap();
    Command::new("kill")
        .args(["-9", pid.trim()])
        .status()
        .unwrap();
    let before = ticket_json(&env);
    assert_eq!(before["attempt"], 2, "the attempt count is on disk");
    // A killed worker can take a moment to be reaped under load.
    let mut st = String::new();
    for _ in 0..20 {
        st = stdout(&loop_cmd(&env, &repo, &["loop", "status"], ""));
        if st.contains("interrupted") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(st.contains("interrupted"), "{st}");

    // Two resumes at once: one repairs, the other sees it running and does nothing.
    let spawn = || {
        Command::new(TACK)
            .args(["loop", "resume"])
            .current_dir(&repo)
            .env_clear()
            .env("HOME", &env.home)
            .env("PATH", loop_path(&env))
            .env("TACK_MANIFEST", &env.manifest)
            .env("FAKE_MODE", "slow")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let (a, b) = (spawn(), spawn());
    let (a, b) = (a.wait_with_output().unwrap(), b.wait_with_output().unwrap());
    let mut codes = [a.status.code().unwrap(), b.status.code().unwrap()];
    codes.sort();
    assert_eq!(codes, [0, 3], "{}\n---\n{}", show(&a), show(&b));
    let t = ticket_json(&env);
    assert_eq!(t["status"], "passed");
    assert_eq!(t["attempt"], 2);
    assert_eq!(t["worktree"], before["worktree"]);
    // Runs: the first try, the interrupted repair, and exactly one repair after the resumes.
    let runs = fs::read_dir(&env.home)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("worker-run-"))
        .count();
    assert_eq!(runs, 3);
    let last = fs::read_to_string(env.home.join("worker-run-2")).unwrap();
    assert!(last.contains("was interrupted"), "{last}");
    let wt = PathBuf::from(t["worktree"].as_str().unwrap());
    assert_eq!(fs::read_to_string(wt.join("move.txt")).unwrap(), "climb\n");
}

#[test]
fn loop_makes_worker_and_check_failures_visible() {
    // A worker that crashes after a partial edit.
    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    let out = loop_cmd(
        &env,
        &repo,
        &["loop", "Fix move.txt", "--check", CHECK],
        "crash",
    );
    assert_eq!(out.status.code(), Some(1), "{}", show(&out));
    assert!(
        stdout(&out).contains("the worker exited 4"),
        "{}",
        show(&out)
    );
    let t = ticket_json(&env);
    assert_eq!(t["status"], "worker-failed");
    let branch = t["branch"].as_str().unwrap();
    assert_eq!(
        git(&repo, &["show", &format!("{branch}:move.txt")]),
        "partial"
    );

    // A missing check stops before any worktree exists.
    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    let out = loop_cmd(
        &env,
        &repo,
        &["loop", "Fix", "--check", "sh tools/verify/nope.sh"],
        "",
    );
    assert_eq!(out.status.code(), Some(2), "{}", show(&out));
    assert!(
        show(&out).contains("tools/verify/nope.sh"),
        "{}",
        show(&out)
    );
    assert!(!repo.join(".worktrees").exists());

    // `sh <script>` with no slash is a project file: a missing one is refused, a present one runs.
    let out = loop_cmd(&env, &repo, &["loop", "Fix", "--check", "sh nope.sh"], "");
    assert_eq!(out.status.code(), Some(2), "{}", show(&out));
    assert!(show(&out).contains("names nope.sh"), "{}", show(&out));

    // No check at all is refused too.
    let out = loop_cmd(&env, &repo, &["loop", "Fix"], "");
    assert_eq!(out.status.code(), Some(2), "{}", show(&out));

    // A worker that rewrites its own check cannot turn the ticket green.
    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    let out = loop_cmd(
        &env,
        &repo,
        &["loop", "Fix move.txt", "--check", CHECK],
        "cheat",
    );
    assert_eq!(out.status.code(), Some(1), "{}", show(&out));
    let t = ticket_json(&env);
    assert_eq!(t["status"], "review");
    assert!(t["reason"]
        .as_str()
        .unwrap()
        .contains("edited tools/verify/move.sh"));
}

#[test]
fn loop_blocks_when_the_project_check_fails_after_the_ticket_check_passes() {
    // The candidate breaks the project check, which passes at the base.
    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    let args = [
        "loop",
        "Fix move.txt",
        "--check",
        CHECK,
        "--final-check",
        "sh tools/verify/final.sh",
    ];
    let out = loop_cmd(&env, &repo, &args, "break");
    assert_eq!(out.status.code(), Some(1), "{}", show(&out));
    let t = ticket_json(&env);
    assert_eq!(t["status"], "blocked");
    assert!(
        t["reason"]
            .as_str()
            .unwrap()
            .contains("this candidate broke it"),
        "{t}"
    );
    assert!(t["last_failure"]["candidate"].as_str().unwrap().len() == 40);

    // The project check fails at the base too: named as an older failure.
    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    let out = loop_cmd(
        &env,
        &repo,
        &[
            "loop",
            "Fix move.txt",
            "--check",
            CHECK,
            "--final-check",
            "false",
        ],
        "",
    );
    assert_eq!(out.status.code(), Some(1), "{}", show(&out));
    let t = ticket_json(&env);
    assert!(
        t["reason"]
            .as_str()
            .unwrap()
            .contains("older than this ticket"),
        "{t}"
    );
    assert!(!repo
        .join(format!(
            ".worktrees/loop-{}-base",
            t["id"].as_str().unwrap()
        ))
        .exists());
}

#[test]
fn loop_rechecks_a_passed_candidate_that_changed() {
    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    let out = loop_cmd(&env, &repo, &["loop", "Fix move.txt", "--check", CHECK], "");
    assert_eq!(out.status.code(), Some(0), "{}", show(&out));
    let wt = PathBuf::from(ticket_json(&env)["worktree"].as_str().unwrap());
    fs::write(wt.join("move.txt"), "hand-edited\n").unwrap();
    let out = loop_cmd(&env, &repo, &["loop", "resume"], "");
    assert!(
        stdout(&out).contains("changed after it was verified"),
        "{}",
        show(&out)
    );
    assert_eq!(out.status.code(), Some(1), "{}", show(&out));
    assert_eq!(ticket_json(&env)["status"], "failed");
}

#[test]
fn loop_detached_run_survives_its_caller_and_wait_reports_it() {
    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    let out = loop_cmd(
        &env,
        &repo,
        &["loop", "Fix move.txt", "--check", CHECK, "--detach"],
        "",
    );
    assert_eq!(out.status.code(), Some(0), "{}", show(&out));
    assert!(stdout(&out).contains("tack loop wait"), "{}", show(&out));
    let waited = loop_cmd(&env, &repo, &["loop", "wait", "--timeout", "60"], "");
    assert_eq!(waited.status.code(), Some(0), "{}", show(&waited));
    assert_eq!(ticket_json(&env)["status"], "passed");
}

#[test]
fn loop_takes_before_and_after_pictures_and_clean_removes_finished_tickets() {
    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    // The project's picture command: one "picture" holding move.txt.
    fs::create_dir_all(repo.join("scripts")).unwrap();
    fs::write(
        repo.join("scripts/capture"),
        "#!/bin/sh\ncp move.txt \"$TACK_SHOTS/move.png\"\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(
        repo.join("scripts/capture"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    commit_fixture(&repo, &["scripts/capture"]);
    let out = loop_cmd(&env, &repo, &["loop", "Fix move.txt", "--check", CHECK], "");
    assert_eq!(out.status.code(), Some(0), "{}", show(&out));
    assert!(
        stdout(&out).contains("pictures scripts/capture"),
        "{}",
        show(&out)
    );
    let t = ticket_json(&env);
    let id = t["id"].as_str().unwrap().to_string();
    let shots = env.home.join(".tack/loops").join(&id).join("shots");
    assert_eq!(
        fs::read_to_string(shots.join("base/move.png")).unwrap(),
        "original\n"
    );
    assert_eq!(
        fs::read_to_string(shots.join("candidate/move.png")).unwrap(),
        "climb\n"
    );
    let st = stdout(&loop_cmd(&env, &repo, &["loop", "status", &id], ""));
    assert!(st.contains("(1 of the base, 1 of the candidate)"), "{st}");

    // Clean needs a target; --done removes the worktree and record and keeps the branch.
    let none = loop_cmd(&env, &repo, &["loop", "clean"], "");
    assert_eq!(none.status.code(), Some(2), "{}", show(&none));
    let wt = PathBuf::from(t["worktree"].as_str().unwrap());
    let cleaned = loop_cmd(&env, &repo, &["loop", "clean", "--done"], "");
    assert_eq!(cleaned.status.code(), Some(0), "{}", show(&cleaned));
    assert!(!wt.exists());
    assert!(!env.home.join(".tack/loops").join(&id).exists());
    let branch = t["branch"].as_str().unwrap();
    assert_eq!(
        git(&repo, &["show", &format!("{branch}:move.txt")]),
        "climb"
    );
    assert!(stdout(&cleaned).contains("kept"), "{}", show(&cleaned));

    // --branch drops a review branch only once its change is in the base.
    let out = loop_cmd(
        &env,
        &repo,
        &[
            "loop",
            "Fix move.txt",
            "--check",
            CHECK,
            "--capture",
            "none",
        ],
        "",
    );
    assert_eq!(out.status.code(), Some(0), "{}", show(&out));
    let t = ticket_json(&env);
    let (id, branch) = (t["id"].as_str().unwrap(), t["branch"].as_str().unwrap());
    let kept = loop_cmd(&env, &repo, &["loop", "clean", id, "--branch"], "");
    assert!(
        stdout(&kept).contains("not merged into dev"),
        "{}",
        show(&kept)
    );
    git(&repo, &["stash", "-q"]);
    git(&repo, &["merge", "-q", "--ff-only", branch]);
    let out = loop_cmd(
        &env,
        &repo,
        &[
            "loop",
            "Fix move.txt",
            "--check",
            CHECK,
            "--capture",
            "none",
        ],
        "",
    );
    let t = ticket_json(&env);
    assert_eq!(t["status"], "passed", "{}", show(&out));
    let id = t["id"].as_str().unwrap().to_string();
    // Its change is already in dev's tree once dev holds `climb` (the base itself passes).
    let gone = loop_cmd(&env, &repo, &["loop", "clean", &id, "--branch"], "");
    assert!(stdout(&gone).contains("branch loop/"), "{}", show(&gone));
}

#[test]
fn loop_switches_a_local_model_on_before_the_worker_and_stops_when_it_cannot() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let env = Env::new();
    loop_worker(&env);
    let repo = loop_repo(&env);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let marker = env.home.join("model-up");
    let m = marker.clone();
    // The "server" answers /v1/models only after `up` ran.
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            let mut s = s;
            let mut buf = [0u8; 512];
            let _ = s.read(&mut buf);
            if m.exists() {
                let _ = s.write_all(b"HTTP/1.0 200 OK\r\n\r\n{\"data\":[{\"id\":\"qwen-test\"}]}");
            }
        }
    });
    fs::create_dir_all(env.home.join(".tack")).unwrap();
    let toml = |up: &str| {
        format!(
            "[local_model]\nname = \"Qwen test\"\nup = [\"/bin/sh\", \"-c\", \"{up}\"]\nbase_url = \"http://127.0.0.1:{port}/v1\"\nmodel = \"qwen-test\"\ncontext = 32768\n"
        )
    };
    // An `up` that fails stops the ticket before any edit.
    fs::write(env.home.join(".tack/tack.toml"), toml("exit 1")).unwrap();
    let out = loop_cmd(&env, &repo, &["loop", "Fix move.txt", "--check", CHECK], "");
    assert_eq!(out.status.code(), Some(2), "{}", show(&out));
    assert!(show(&out).contains("did not come on"), "{}", show(&out));
    assert!(!repo.join(".worktrees").exists());

    // An `up` that works is run, waited for, and the ticket goes on.
    fs::write(
        env.home.join(".tack/tack.toml"),
        toml(&format!("touch {}", marker.display())),
    )
    .unwrap();
    let out = loop_cmd(&env, &repo, &["loop", "Fix move.txt", "--check", CHECK], "");
    assert_eq!(out.status.code(), Some(0), "{}", show(&out));
    assert!(stdout(&out).contains("switching it on"), "{}", show(&out));
    assert!(
        stdout(&out).contains("worker   pi · tack-local/qwen-test"),
        "{}",
        show(&out)
    );
}

#[test]
fn uninstall_keeps_ticket_records() {
    let env = Env::new();
    env.ok(&["install", "--skip-tools"]);
    let rec = env.home.join(".tack/loops/t-1/ticket.json");
    fs::create_dir_all(rec.parent().unwrap()).unwrap();
    fs::write(&rec, "{}").unwrap();
    let out = env.tack(&["uninstall"]);
    assert!(
        stdout(&out).contains("kept 1 ticket record"),
        "{}",
        show(&out)
    );
    assert!(rec.is_file());
    assert!(!env.home.join(".tack/bin").exists());
    assert!(!env.home.join(".tack/store").exists());
}

/// The handoff's disposable failure, against the runner multitree ships.
#[test]
fn bundled_onetree_gates_held_candidates_and_resumes_the_same_worktree() {
    let env = Env::new();
    let repo = env.root.join("gate");
    fs::create_dir_all(&repo).unwrap();
    fs::write(repo.join("move.txt"), "original\n").unwrap();
    git(&repo, &["init", "-q", "-b", "dev"]);
    git(&repo, &["add", "."]);
    git(
        &repo,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "-m",
            "f",
        ],
    );
    let runner = Path::new(env!("CARGO_MANIFEST_DIR")).join("skills/multitree/scripts/onetree");
    let run = |task: &str, extra: &[(&str, &str)]| {
        Command::new("bash")
            .arg(&runner)
            .arg(task)
            .current_dir(&repo)
            .env("GIT_CONFIG_GLOBAL", env.root.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("ONETREE_NO_PUSH", "1")
            .env("ONETREE_AGENT", "sh -c")
            .env("ONETREE_GATE", "grep -qx climb move.txt")
            .env("ONETREE_BRANCH", "t1")
            .envs(extra.iter().copied())
            .output()
            .unwrap()
    };
    fs::write(
        env.root.join("gitconfig"),
        "[user]\nname = t\nemail = t@example.com\n[commit]\ngpgSign = false\n",
    )
    .unwrap();
    // A failing gate never lands and exits non-zero.
    let out = run("echo wrong > move.txt", &[]);
    assert_eq!(out.status.code(), Some(1), "{}", show(&out));
    assert!(stdout(&out).contains("GATE FAILED"), "{}", show(&out));
    assert_eq!(
        fs::read_to_string(repo.join("move.txt")).unwrap(),
        "original\n"
    );
    // Holding for review still runs the gate.
    let held = run("echo wrong2 > move.txt", &[("ONETREE_NO_LAND", "1")]);
    assert_eq!(held.status.code(), Some(1), "{}", show(&held));
    assert!(stdout(&held).contains("resuming t1"), "{}", show(&held));
    assert!(stdout(&held).contains("GATE FAILED"), "{}", show(&held));
    // An immediate retry reuses the same worktree, and a passing gate lands.
    let wt = repo.join(".worktrees/t1");
    assert_eq!(fs::read_to_string(wt.join("move.txt")).unwrap(), "wrong2\n");
    let ok = run("echo climb > move.txt", &[]);
    assert_eq!(ok.status.code(), Some(0), "{}", show(&ok));
    assert!(stdout(&ok).contains("resuming t1") && stdout(&ok).contains("GATE PASSED"));
    assert_eq!(
        fs::read_to_string(repo.join("move.txt")).unwrap(),
        "climb\n"
    );
}
