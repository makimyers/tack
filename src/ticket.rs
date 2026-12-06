//! `tack loop`: one ticket, one worktree, an independent check, a bounded repair, resume and review.
//!
//! The run's evidence lives in `$TACK_HOME/loops/<id>/`, outside the worktree, where the tack guard
//! stops every agent from writing. The worker edits only its worktree; tack commits each attempt to the
//! review branch `loop/<id>` and runs the checks itself.
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::doctor::tilde;
use crate::local;
use crate::manifest;
use crate::paths::Paths;
use crate::run;

/// Exit codes: 0 passed, 1 not passed (failed, blocked, worker failed, needs review), 2 cannot start,
/// 3 another process is already running this ticket.
pub const BUSY: i32 = 3;

/// Gitignored folders a check may need, linked from the main checkout when present there.
const SHARED: [&str; 2] = ["node_modules", "game/baked"];
const TAIL_LINES: usize = 60;
/// How long a local model that tack starts may take to answer.
const MODEL_WAIT: u64 = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    Setup,
    Work,
    Check,
    Final,
    Done,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Failure {
    pub command: String,
    pub exit: i32,
    pub tail: String,
    pub log: PathBuf,
    pub candidate: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub at: String,
    pub what: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ticket {
    pub id: String,
    pub repo: PathBuf,
    pub base_ref: String,
    pub base: String,
    pub branch: String,
    pub worktree: PathBuf,
    pub agent: String,
    /// What the worker is launched with (`tack-local/qwen4-35b-a3b`), empty = the harness default.
    pub model: String,
    pub check: String,
    pub final_check: Option<String>,
    pub protect: Vec<String>,
    pub share: Vec<String>,
    pub repairs: u32,
    pub timeout: u64,
    pub attempt: u32,
    pub phase: Phase,
    pub status: String,
    pub reason: String,
    pub last_failure: Option<Failure>,
    pub verified: Option<String>,
    /// Check command -> exit status at the base commit.
    pub baseline: BTreeMap<String, i32>,
    /// Check command -> exit status on the last candidate.
    pub results: BTreeMap<String, i32>,
    pub approved_check_edits: bool,
    /// The worker is told to leave the check to tack (slow or GPU-bound checks).
    #[serde(default)]
    pub no_worker_check: bool,
    pub worker_note: Option<String>,
    /// Takes pictures for review into `$TACK_SHOTS` (at the base and on a passing candidate).
    #[serde(default)]
    pub capture: Option<String>,
    pub events: Vec<Event>,
}

pub struct StartOpts {
    pub brief: String,
    pub agent: String,
    pub model: Option<String>,
    pub check: Option<String>,
    pub final_check: Option<String>,
    pub base: Option<String>,
    pub repairs: u32,
    pub protect: Vec<String>,
    pub share: Vec<String>,
    pub timeout: u64,
    pub detach: bool,
    pub no_worker_check: bool,
    pub capture: Option<String>,
}

fn loops_dir(paths: &Paths) -> PathBuf {
    paths.tack.join("loops")
}

fn now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let mut argv = vec!["git".to_string(), "-C".into(), dir.display().to_string()];
    argv.extend(args.iter().map(|a| a.to_string()));
    Ok(run::run(&argv)?.trim().to_string())
}

fn git_ok(dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn alive(pid: u32) -> bool {
    // A killed process stays a zombie until reaped; `kill -0` still succeeds on it (Linux /proc).
    if let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) {
        if stat
            .rsplit_once(')')
            .is_some_and(|(_, rest)| rest.trim_start().starts_with('Z'))
        {
            return false;
        }
    }
    pid != 0
        && Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

impl Ticket {
    fn dir(&self, paths: &Paths) -> PathBuf {
        loops_dir(paths).join(&self.id)
    }

    fn save(&self, paths: &Paths) -> Result<()> {
        let dir = self.dir(paths);
        fs::create_dir_all(&dir)?;
        let tmp = dir.join("ticket.json.new");
        fs::write(&tmp, serde_json::to_string_pretty(self)? + "\n")?;
        fs::rename(&tmp, dir.join("ticket.json"))?;
        Ok(())
    }

    fn load(paths: &Paths, id: &str) -> Result<Ticket> {
        let file = loops_dir(paths).join(id).join("ticket.json");
        let text = fs::read_to_string(&file)
            .with_context(|| format!("no ticket {id} (looked for {})", file.display()))?;
        serde_json::from_str(&text).with_context(|| format!("reading {}", file.display()))
    }

    fn event(&mut self, what: impl Into<String>) {
        let what = what.into();
        println!("loop: {what}");
        self.events.push(Event { at: now(), what });
    }

    fn worker_label(&self) -> String {
        if self.model.is_empty() {
            format!("{} (its configured default model)", self.agent)
        } else {
            format!("{} · {}", self.agent, self.model)
        }
    }

    fn checks(&self) -> Vec<(&'static str, &str)> {
        let mut out = vec![("repair", self.check.as_str())];
        if let Some(f) = self.final_check.as_deref().filter(|f| *f != self.check) {
            out.push(("final", f));
        }
        out
    }

    fn attempts_allowed(&self) -> u32 {
        1 + self.repairs
    }
}

// ---------- resolving the ticket before any edit ----------

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 28 {
            break;
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "ticket".into()
    } else {
        out
    }
}

/// The brief text and a name for it. A path that exists is read; anything else is the ticket text.
fn read_brief(arg: &str) -> Result<(String, String)> {
    let p = Path::new(arg);
    if p.is_file() {
        let text = fs::read_to_string(p).with_context(|| format!("reading {arg}"))?;
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_string());
        return Ok((text, stem.unwrap_or_default()));
    }
    let first = arg
        .lines()
        .map(|l| l.trim().trim_start_matches('#').trim())
        .find(|l| !l.is_empty())
        .unwrap_or_default()
        .to_string();
    Ok((arg.to_string(), first))
}

/// The project's own verify command: `game-studio.json`'s `verify`, else `./verify.sh`.
fn project_check(repo: &Path) -> Option<String> {
    if let Ok(text) = fs::read_to_string(repo.join("game-studio.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(cmd) = v["verify"].as_str().filter(|s| !s.trim().is_empty()) {
                return Some(cmd.to_string());
            }
        }
    }
    repo.join("verify.sh")
        .is_file()
        .then(|| "./verify.sh".to_string())
}

/// The project's picture command: `game-studio.json`'s `capture`, else `scripts/capture`.
fn project_capture(repo: &Path, base: &str) -> Option<String> {
    if let Ok(text) = fs::read_to_string(repo.join("game-studio.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(cmd) = v["capture"].as_str().filter(|s| !s.trim().is_empty()) {
                return Some(cmd.to_string());
            }
        }
    }
    git_ok(
        repo,
        &["cat-file", "-e", &format!("{base}:scripts/capture")],
    )
    .then(|| "scripts/capture".to_string())
}

/// Repo paths a check command names (`tools/verify/stamina.sh`, `./verify.sh`).
fn named_paths(repo: &Path, base: &str, cmd: &str) -> Vec<String> {
    cmd.split_whitespace()
        .map(|w| w.trim_matches(|c| c == '"' || c == '\''))
        .map(|w| w.strip_prefix("./").unwrap_or(w))
        .filter(|w| !w.is_empty() && !w.starts_with('-') && !w.starts_with('/'))
        .filter(|w| git_ok(repo, &["cat-file", "-e", &format!("{base}:{w}")]))
        .map(String::from)
        .collect()
}

/// What a worker must not change without review: each repo path the checks name, and the whole
/// folder of a check script that sits below a top-level folder (its expected results live there).
fn protected_paths(repo: &Path, base: &str, checks: &[&str], extra: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for cmd in checks {
        for p in named_paths(repo, base, cmd) {
            let parent = Path::new(&p).parent().map(|d| d.display().to_string());
            match parent {
                Some(d) if d.contains('/') => out.push(format!("{d}/")),
                _ => out.push(p),
            }
        }
    }
    out.extend(extra.iter().cloned());
    out.sort();
    out.dedup();
    out
}

/// Fails before any edit when a check's program cannot be found.
fn check_runnable(repo: &Path, base: &str, cmd: &str) -> Result<()> {
    let first = cmd
        .split_whitespace()
        .find(|w| !w.contains('='))
        .ok_or_else(|| anyhow!("the check is empty"))?;
    let (prog, args): (&str, Vec<&str>) = {
        let words: Vec<&str> = cmd
            .split_whitespace()
            .filter(|w| !w.contains('='))
            .collect();
        (first, words[1..].to_vec())
    };
    // `bash tools/x.sh` and `sh x.sh` name the script as their first argument.
    let shell = matches!(prog, "bash" | "sh" | "zsh");
    let target = if shell {
        args.iter().find(|a| !a.starts_with('-')).copied()
    } else {
        Some(prog)
    };
    // `sh check.sh`: a shell's script argument is a file in the project even without a slash.
    if let Some(t) = target.filter(|t| shell && !t.contains('/')) {
        if !git_ok(repo, &["cat-file", "-e", &format!("{base}:{t}")]) {
            bail!("the check `{cmd}` names {t}, which is not in {base}");
        }
        return Ok(());
    }
    match target {
        Some(t) if t.contains('/') && !t.starts_with('/') => {
            let rel = t.strip_prefix("./").unwrap_or(t);
            if !git_ok(repo, &["cat-file", "-e", &format!("{base}:{rel}")]) {
                bail!("the check `{cmd}` names {rel}, which is not in {base}");
            }
        }
        Some(t) if t.starts_with('/') => {
            if !Path::new(t).exists() {
                bail!("the check `{cmd}` names {t}, which does not exist");
            }
        }
        Some(t) if !t.contains('/') && run::which(t).is_none() && !is_shell_word(t) => {
            bail!("the check `{cmd}` runs {t}, which is not on PATH");
        }
        _ => {}
    }
    Ok(())
}

fn is_shell_word(w: &str) -> bool {
    matches!(
        w,
        "test" | "[" | "true" | "false" | "echo" | "cd" | "exit" | "!" | "{" | "("
    ) || w.starts_with('(')
}

/// The worker's model as it is launched. A local model that is off is switched on first.
fn resolve_model(paths: &Paths, agent: &str, model: Option<&str>) -> Result<String> {
    if agent != "pi" {
        return Ok(model.unwrap_or_default().to_string());
    }
    let m = manifest::load(paths)?;
    let locals = m.all_local_models();
    let chosen = match model {
        Some(q) if q.contains('/') => {
            let id = q.strip_prefix(&format!("{}/", local::PROVIDER));
            match id.and_then(|id| locals.iter().copied().find(|lm| lm.model == id)) {
                Some(lm) => Some(lm),
                None => return Ok(q.to_string()),
            }
        }
        Some(q) => match local::find_model(&locals, q) {
            Some(lm) => Some(lm),
            None => return Ok(q.to_string()),
        },
        None => locals.first().copied(),
    };
    let Some(lm) = chosen else {
        return Ok(String::new());
    };
    ensure_on(lm)?;
    Ok(format!("{}/{}", local::PROVIDER, lm.model))
}

/// Switches a local model on (its `up` command) and waits until it answers.
fn ensure_on(lm: &manifest::LocalModel) -> Result<()> {
    if local::running(lm) != Some(false) {
        return Ok(());
    }
    println!(
        "loop: {} is off; switching it on (tack model on {})",
        lm.name,
        lm.slug()
    );
    let started = local::run(&lm.up).unwrap_or(false);
    let wait = std::env::var("TACK_MODEL_WAIT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(MODEL_WAIT);
    let deadline = Instant::now() + Duration::from_secs(wait);
    while started && local::running(lm) == Some(false) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_secs(3));
    }
    if local::running(lm) == Some(false) {
        bail!(
            "{} is off and did not come on, so pi has no model to run\n  fix: tack model on {}  (read its output), or pick another with --model\n  (in a sandboxed terminal, such as Antigravity's, run tack loop outside the sandbox: the sandbox hides the model)",
            lm.name,
            lm.slug()
        );
    }
    println!("loop: {} is on", lm.name);
    Ok(())
}

/// Before each pi run: the ticket's local model may have been switched off since it started.
fn ensure_worker_model(paths: &Paths, t: &Ticket) -> Result<()> {
    let Some(id) = t
        .model
        .strip_prefix(&format!("{}/", local::PROVIDER))
        .filter(|_| t.agent == "pi")
    else {
        return Ok(());
    };
    let m = manifest::load(paths)?;
    match m.all_local_models().into_iter().find(|lm| lm.model == id) {
        Some(lm) => ensure_on(lm),
        None => Ok(()),
    }
}

pub fn start(paths: &Paths, o: StartOpts) -> Result<i32> {
    if !matches!(o.agent.as_str(), "pi" | "claude" | "agy") {
        eprintln!("tack: unknown agent {:?}; use pi, claude or agy", o.agent);
        return Ok(2);
    }
    let (brief, name) = read_brief(&o.brief)?;
    if brief.trim().is_empty() {
        eprintln!("tack: the ticket is empty");
        return Ok(2);
    }
    let repo = PathBuf::from(
        git(Path::new("."), &["rev-parse", "--show-toplevel"])
            .context("run tack loop from inside the project's git checkout")?,
    );
    let base_ref = o.base.clone().unwrap_or_else(|| "HEAD".into());
    let base = git(
        &repo,
        &["rev-parse", "--verify", &format!("{base_ref}^{{commit}}")],
    )
    .with_context(|| format!("unknown base {base_ref}"))?;
    let base_ref = if base_ref == "HEAD" {
        git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or(base_ref)
    } else {
        base_ref
    };

    let project = project_check(&repo);
    let (check, final_check) = match (o.check.clone(), o.final_check.clone().or(project)) {
        (Some(c), f) => (c, f),
        (None, Some(f)) => (f, None),
        (None, None) => {
            eprintln!(
                "tack: no check for this ticket, so nothing could tell a good edit from a bad one"
            );
            eprintln!("  fix: add --check \"<command that exits 0 when the ticket is done>\"");
            return Ok(2);
        }
    };
    let mut cmds = vec![check.as_str()];
    cmds.extend(final_check.as_deref());
    for c in &cmds {
        if let Err(e) = check_runnable(&repo, &base, c) {
            eprintln!("tack: {e:#}");
            eprintln!("  fix: pass a check that exists at the base, with --check / --final-check");
            return Ok(2);
        }
    }
    let model = match resolve_model(paths, &o.agent, o.model.as_deref()) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("tack: {e:#}");
            return Ok(2);
        }
    };
    let protect = protected_paths(&repo, &base, &cmds, &o.protect);
    let capture = o
        .capture
        .clone()
        .or_else(|| project_capture(&repo, &base))
        .filter(|c| c != "none");

    let stamp = now().replace(['-', ':'], "");
    let stamp = &stamp[4..15]; // MMDDTHHMMSS
    let mut id = format!("{}-{}", slug(&name), stamp.replace('T', "-"));
    let mut n = 2;
    while loops_dir(paths).join(&id).exists()
        || git_ok(
            &repo,
            &[
                "rev-parse",
                "--verify",
                "-q",
                &format!("refs/heads/loop/{id}"),
            ],
        )
    {
        id = format!("{}-{}-{n}", slug(&name), stamp.replace('T', "-"));
        n += 1;
    }
    let mut share: Vec<String> = SHARED.iter().map(|s| s.to_string()).collect();
    share.extend(o.share.iter().cloned());

    let mut t = Ticket {
        branch: format!("loop/{id}"),
        worktree: repo.join(".worktrees").join(format!("loop-{id}")),
        id,
        repo: repo.clone(),
        base_ref,
        base,
        agent: o.agent.clone(),
        model,
        check,
        final_check,
        protect,
        share,
        repairs: o.repairs,
        timeout: o.timeout,
        attempt: 1,
        phase: Phase::Setup,
        status: "running".into(),
        reason: String::new(),
        last_failure: None,
        verified: None,
        baseline: BTreeMap::new(),
        results: BTreeMap::new(),
        approved_check_edits: false,
        no_worker_check: o.no_worker_check,
        worker_note: None,
        capture,
        events: Vec::new(),
    };
    let dir = t.dir(paths);
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("brief.md"), &brief)?;
    print_plan(paths, &t);
    if !git_ok(&repo, &["diff", "--quiet", "HEAD"]) {
        println!(
            "note: {} has uncommitted edits; the worktree starts from {} without them",
            repo.display(),
            short(&t.base)
        );
    }
    t.event(format!("created from {}", short(&t.base)));
    t.save(paths)?;
    if o.detach {
        return detach(paths, &t);
    }
    resume_locked(paths, &t.id, None, false)
}

fn short(sha: &str) -> &str {
    &sha[..sha.len().min(10)]
}

fn print_plan(paths: &Paths, t: &Ticket) {
    println!("ticket   {}", t.id);
    println!("worker   {}", t.worker_label());
    for (label, cmd) in t.checks() {
        println!("check    {label}: {cmd}");
    }
    if let Some(c) = &t.capture {
        println!("pictures {c} (at the base and on a passing candidate)");
    }
    println!(
        "repairs  {} (then the work is kept and the ticket stops)",
        t.repairs
    );
    println!("base     {} {}", t.base_ref, short(&t.base));
    println!("worktree {}  (branch {})", t.worktree.display(), t.branch);
    if !t.protect.is_empty() {
        println!(
            "guarded  {} (changes here need your review)",
            t.protect.join(", ")
        );
    }
    println!("evidence {}", tilde(&paths.home, &t.dir(paths)));
}

fn detach(paths: &Paths, t: &Ticket) -> Result<i32> {
    use std::os::unix::process::CommandExt;
    let log = t.dir(paths).join("run.log");
    let out = OpenOptions::new().create(true).append(true).open(&log)?;
    let err = out.try_clone()?;
    let child = Command::new(std::env::current_exe()?)
        .args(["loop", "resume", &t.id])
        .current_dir(&t.repo)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        // Its own process group, so closing the chat or terminal does not stop it.
        .process_group(0)
        .spawn()
        .context("starting the background run")?;
    println!(
        "running in the background (pid {}); watch it with: tack loop status {}",
        child.id(),
        t.id
    );
    println!("wait for the result with: tack loop wait {}", t.id);
    Ok(0)
}

// ---------- the lock: one runner per ticket ----------

struct Lock {
    file: PathBuf,
}

impl Lock {
    fn set_worker(&self, pid: u32) {
        let tmp = self.file.with_extension("new");
        if fs::write(&tmp, format!("{} {pid}\n", std::process::id())).is_ok() {
            let _ = fs::rename(&tmp, &self.file);
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.file);
    }
}

fn lock_pids(file: &Path) -> Vec<u32> {
    fs::read_to_string(file)
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|w| w.parse().ok())
        .collect()
}

/// Takes the ticket's lock, or returns the live pids holding it. A lock whose runner and worker
/// are both gone is stale and taken over; `lock.steal` makes two takers agree on one winner.
fn acquire(dir: &Path) -> Result<std::result::Result<Lock, Vec<u32>>> {
    let file = dir.join("lock");
    // The lock appears with its pid already in it (a hard link of a written file), so another
    // taker never reads an empty lock and mistakes it for a stale one.
    let take = || -> std::io::Result<()> {
        let tmp = dir.join(format!("lock.{}", std::process::id()));
        fs::write(&tmp, format!("{} 0\n", std::process::id()))?;
        let linked = fs::hard_link(&tmp, &file);
        let _ = fs::remove_file(&tmp);
        linked
    };
    for _ in 0..3 {
        match take() {
            Ok(()) => return Ok(Ok(Lock { file })),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let pids = lock_pids(&file);
                let live: Vec<u32> = pids.iter().copied().filter(|&p| alive(p)).collect();
                if !live.is_empty() {
                    return Ok(Err(live));
                }
                let steal = dir.join("lock.steal");
                if fs::create_dir(&steal).is_err() {
                    return Ok(Err(pids));
                }
                // Re-read under the steal lock: the holder may have changed.
                let still_stale = lock_pids(&file) == pids;
                if still_stale {
                    let _ = fs::remove_file(&file);
                }
                let got = still_stale && take().is_ok();
                let _ = fs::remove_dir(&steal);
                if got {
                    return Ok(Ok(Lock { file }));
                }
            }
            Err(e) => return Err(e).with_context(|| format!("locking {}", file.display())),
        }
    }
    Ok(Err(lock_pids(&file)))
}

fn running_pids(paths: &Paths, id: &str) -> Vec<u32> {
    lock_pids(&loops_dir(paths).join(id).join("lock"))
        .into_iter()
        .filter(|&p| alive(p))
        .collect()
}

// ---------- resume and the drive loop ----------

pub struct ResumeOpts {
    pub id: Option<String>,
    pub repairs: Option<u32>,
    pub approve_check_edits: bool,
    pub detach: bool,
}

pub fn resume(paths: &Paths, o: ResumeOpts) -> Result<i32> {
    let id = find_id(paths, o.id.as_deref())?;
    if o.detach {
        let t = Ticket::load(paths, &id)?;
        let live = running_pids(paths, &id);
        if !live.is_empty() {
            println!(
                "ticket {id} is already running (pid {}); nothing started",
                live[0]
            );
            return Ok(BUSY);
        }
        if o.repairs.is_some() || o.approve_check_edits {
            // Apply the owner's decision now, under the lock, then hand over.
            let dir = t.dir(paths);
            let Ok(lock) = acquire(&dir)? else {
                println!("ticket {id} is already running; nothing started");
                return Ok(BUSY);
            };
            let mut t = Ticket::load(paths, &id)?;
            apply_decisions(&mut t, o.repairs, o.approve_check_edits);
            t.save(paths)?;
            drop(lock);
            return detach(paths, &t);
        }
        return detach(paths, &t);
    }
    resume_locked(paths, &id, o.repairs, o.approve_check_edits)
}

fn apply_decisions(t: &mut Ticket, repairs: Option<u32>, approve: bool) {
    if let Some(n) = repairs.filter(|n| *n > 0) {
        t.repairs += n;
        t.event(format!("owner added {n} repair attempt(s)"));
        if t.status == "failed" {
            t.attempt += 1;
            t.phase = Phase::Work;
            t.status = "running".into();
        }
    }
    if approve && t.status == "review" {
        t.approved_check_edits = true;
        t.event("owner approved the edits to guarded files");
        t.phase = Phase::Check;
        t.status = "running".into();
    }
}

fn resume_locked(paths: &Paths, id: &str, repairs: Option<u32>, approve: bool) -> Result<i32> {
    let dir = loops_dir(paths).join(id);
    let lock = match acquire(&dir)? {
        Ok(l) => l,
        Err(pids) => {
            println!(
                "ticket {id} is already running (pid {}); this run did nothing",
                pids.first().copied().unwrap_or(0)
            );
            println!("watch it with: tack loop status {id}");
            return Ok(BUSY);
        }
    };
    let mut t = Ticket::load(paths, id)?;
    let fresh = t
        .events
        .last()
        .is_some_and(|e| e.what.starts_with("created"));
    if t.status == "running" && !fresh {
        t.event(format!(
            "resumed after an interruption during {:?} (attempt {} of {})",
            t.phase,
            t.attempt,
            t.attempts_allowed()
        ));
        if t.phase == Phase::Work {
            t.worker_note = Some(
                "A previous run of this attempt was interrupted. Any edits it made are already in the worktree; finish the ticket."
                    .into(),
            );
        }
    }
    apply_decisions(&mut t, repairs, approve);
    match t.status.as_str() {
        "worker-failed" | "launch-failed" => {
            t.event(format!("retrying the worker for attempt {}", t.attempt));
            t.phase = Phase::Work;
            t.status = "running".into();
        }
        "blocked" => {
            t.event("re-checking the candidate");
            t.phase = Phase::Check;
            t.status = "running".into();
        }
        "passed" if changed_since_verified(&t) => {
            t.event("the candidate changed after it was verified; re-checking");
            t.phase = Phase::Check;
            t.status = "running".into();
        }
        _ => {}
    }
    t.save(paths)?;
    let code = drive(paths, &mut t, &lock);
    t.save(paths)?;
    drop(lock);
    let code = code?;
    println!();
    print_status(paths, &t, false);
    Ok(code)
}

fn changed_since_verified(t: &Ticket) -> bool {
    let head = git(&t.worktree, &["rev-parse", "HEAD"]).unwrap_or_default();
    let dirty = !git(&t.worktree, &["status", "--porcelain"])
        .unwrap_or_default()
        .is_empty();
    dirty || t.verified.as_deref() != Some(head.as_str())
}

fn drive(paths: &Paths, t: &mut Ticket, lock: &Lock) -> Result<i32> {
    loop {
        t.save(paths)?;
        match t.phase {
            Phase::Setup => setup(paths, t)?,
            Phase::Work => {
                if let Some(code) = work(paths, t, lock)? {
                    return Ok(code);
                }
            }
            Phase::Check => {
                if let Some(code) = check(paths, t)? {
                    return Ok(code);
                }
            }
            Phase::Final => {
                if let Some(code) = final_check(paths, t)? {
                    return Ok(code);
                }
            }
            Phase::Done => return Ok(i32::from(t.status != "passed")),
        }
    }
}

fn setup(paths: &Paths, t: &mut Ticket) -> Result<()> {
    let exclude = PathBuf::from(git(&t.repo, &["rev-parse", "--git-path", "info/exclude"])?);
    let exclude = if exclude.is_absolute() {
        exclude
    } else {
        t.repo.join(exclude)
    };
    let mut lines = fs::read_to_string(&exclude).unwrap_or_default();
    let mut wanted = vec!["/.worktrees/".to_string()];
    wanted.extend(t.share.iter().map(|s| format!("/{s}")));
    for w in wanted {
        if !lines.lines().any(|l| l == w) {
            if !lines.is_empty() && !lines.ends_with('\n') {
                lines.push('\n');
            }
            lines += &format!("{w}\n");
        }
    }
    if let Some(d) = exclude.parent() {
        fs::create_dir_all(d)?;
    }
    fs::write(&exclude, lines)?;

    if !t.worktree.join(".git").exists() {
        let wt = t.worktree.display().to_string();
        if git_ok(
            &t.repo,
            &[
                "rev-parse",
                "--verify",
                "-q",
                &format!("refs/heads/{}", t.branch),
            ],
        ) {
            git(&t.repo, &["worktree", "add", "-q", &wt, &t.branch])?;
        } else {
            git(
                &t.repo,
                &["worktree", "add", "-q", "-b", &t.branch, &wt, &t.base],
            )?;
        }
        t.event(format!("worktree {} on {}", t.worktree.display(), t.branch));
    }
    for s in &t.share {
        let (from, to) = (t.repo.join(s), t.worktree.join(s));
        let tracked = git_ok(&t.repo, &["ls-files", "--error-unmatch", s]);
        if from.is_dir() && !tracked && to.symlink_metadata().is_err() {
            if let Some(d) = to.parent() {
                fs::create_dir_all(d)?;
            }
            std::os::unix::fs::symlink(&from, &to)?;
        }
    }

    let log = t.dir(paths).join("base-check.log");
    let code = run_check(&t.worktree, &t.check, &log)?;
    t.baseline.insert(t.check.clone(), code);
    t.event(format!(
        "at the base, `{}` exits {code}{}",
        t.check,
        if code == 0 {
            " (it already passes before any edit)"
        } else {
            " (the starting failure)"
        }
    ));
    // The check may write files; the worker starts from the clean base.
    restore(t)?;
    capture(paths, t, "base")?;
    t.phase = Phase::Work;
    Ok(())
}

fn build_prompt(paths: &Paths, t: &Ticket) -> String {
    let brief = fs::read_to_string(t.dir(paths).join("brief.md")).unwrap_or_default();
    let mut p = format!(
        "You are working on one ticket in the git worktree {wt}. Work only inside it.\n\n\
         Ticket:\n{brief}\n\n\
         Rules:\n\
         - Change only what the ticket needs.\n\
         - Do not commit, push, merge or switch branches; tack records your work.\n",
        wt = t.worktree.display(),
        brief = brief.trim()
    );
    if !t.protect.is_empty() {
        p += &format!(
            "- Do not edit the check or its expected results: {}.\n",
            t.protect.join(", ")
        );
    }
    p += &format!(
        "\nThe check that decides whether you are done (tack runs it itself after you stop):\n  {}\n{}\
         When you are done, reply with one line: what you changed.\n",
        t.check,
        if t.no_worker_check {
            "Do not run it yourself: it is slow or needs a shared lock. Stop when the edit is made.\n"
        } else {
            "Run it yourself before you stop.\n"
        }
    );
    if let Some(f) = &t.last_failure {
        p += &format!(
            "\nAttempt {} of {}. Your previous change did not pass the check.\n\
             Command: {}\nExit status: {}\nLast lines of its output:\n{}\n\n\
             Fix the code so the check passes, within the original ticket.\n",
            t.attempt,
            t.attempts_allowed(),
            f.command,
            f.exit,
            f.tail.trim_end()
        );
    }
    if let Some(note) = &t.worker_note {
        p += &format!("\n{note}\n");
    }
    p
}

fn worker_argv(t: &Ticket, prompt: &str) -> Vec<String> {
    let mut argv: Vec<String> = match t.agent.as_str() {
        "pi" => vec!["pi".into(), "--no-session".into()],
        "claude" => vec!["claude".into()],
        _ => vec!["agy".into()],
    };
    if !t.model.is_empty() {
        argv.extend(["--model".into(), t.model.clone()]);
    }
    // Last, and next to its prompt: agy's -p takes the following word as the prompt.
    argv.extend(["-p".into(), prompt.to_string()]);
    argv
}

/// Runs the worker. `Some(code)` stops the drive loop.
fn work(paths: &Paths, t: &mut Ticket, lock: &Lock) -> Result<Option<i32>> {
    let prompt = build_prompt(paths, t);
    let dir = t.dir(paths);
    fs::write(dir.join(format!("a{}-prompt.md", t.attempt)), &prompt)?;
    let log = dir.join(format!("a{}-worker.log", t.attempt));
    t.event(format!(
        "attempt {} of {}: {} is working",
        t.attempt,
        t.attempts_allowed(),
        t.worker_label()
    ));
    t.save(paths)?;
    if let Err(e) = ensure_worker_model(paths, t) {
        t.status = "launch-failed".into();
        t.reason = format!("{e:#}");
        t.event(t.reason.clone());
        t.phase = Phase::Done;
        return Ok(Some(1));
    }
    let argv = worker_argv(t, &prompt);
    let out = File::create(&log)?;
    let err = out.try_clone()?;
    let spawned = Command::new(&argv[0])
        .args(&argv[1..])
        .current_dir(&t.worktree)
        .env_remove("CLAUDECODE")
        .env("TACK_LOOP_TICKET", &t.id)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            t.status = "launch-failed".into();
            t.reason = format!("could not start {}: {e}", argv[0]);
            t.event(t.reason.clone());
            t.phase = Phase::Done;
            return Ok(Some(1));
        }
    };
    lock.set_worker(child.id());
    let started = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break Some(s);
        }
        if started.elapsed() > Duration::from_secs(t.timeout) {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(300));
    };
    lock.set_worker(0);
    let code = status.map(|s| s.code().unwrap_or(128));
    commit(t, &format!("loop {}: attempt {}", t.id, t.attempt))?;
    if code != Some(0) {
        t.status = "worker-failed".into();
        t.reason = match code {
            None => format!("the worker ran past {}s and was stopped", t.timeout),
            Some(c) => format!("the worker exited {c}"),
        };
        t.event(format!(
            "{}; its edits are kept on {} (log: {})",
            t.reason,
            t.branch,
            tilde(&paths.home, &log)
        ));
        t.worker_note = Some(format!(
            "Your previous run on this attempt stopped early ({}). Its edits are already in the worktree; finish the ticket.",
            t.reason
        ));
        t.phase = Phase::Done;
        return Ok(Some(1));
    }
    t.worker_note = None;
    t.event(format!("the worker finished attempt {}", t.attempt));
    t.phase = Phase::Check;
    Ok(None)
}

/// Drops what a check wrote (logs, caches, regenerated files), so the candidate stays exactly the
/// worker's commit. Gitignored files stay.
fn restore(t: &Ticket) -> Result<()> {
    git(&t.worktree, &["checkout", "-q", "--", "."])?;
    git(&t.worktree, &["clean", "-fdq"])?;
    Ok(())
}

/// Commits whatever is in the worktree to the review branch; returns HEAD.
fn commit(t: &Ticket, msg: &str) -> Result<String> {
    git(&t.worktree, &["add", "-A"])?;
    if !git_ok(&t.worktree, &["diff", "--cached", "--quiet"]) {
        let mut args = vec!["-c", "commit.gpgsign=false"];
        let has_identity = git_ok(&t.worktree, &["config", "user.email"]);
        if !has_identity {
            args.extend([
                "-c",
                "user.name=tack loop",
                "-c",
                "user.email=tack@localhost",
            ]);
        }
        args.extend(["commit", "-q", "--no-verify", "-m", msg]);
        git(&t.worktree, &args)?;
    }
    git(&t.worktree, &["rev-parse", "HEAD"])
}

fn touched_guarded(t: &Ticket) -> Result<Vec<String>> {
    // Show a rename as a removal and an addition so both paths are checked.
    let changed = git(
        &t.worktree,
        &[
            "diff",
            "--no-renames",
            "--name-status",
            "-z",
            &t.base,
            "HEAD",
            "--",
        ],
    )?;
    let mut fields = changed.split_terminator('\0');
    let mut guarded = Vec::new();
    while let (Some(status), Some(path)) = (fields.next(), fields.next()) {
        if t.protect
            .iter()
            .any(|p| path == p || (p.ends_with('/') && path.starts_with(p)))
        {
            let action = match status {
                "A" => "added",
                "D" => "deleted",
                _ => "edited",
            };
            guarded.push(format!("{action} {path}"));
        }
    }
    Ok(guarded)
}

fn tail(file: &Path, n: usize) -> String {
    let text = fs::read_to_string(file).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

fn run_check(dir: &Path, cmd: &str, log: &Path) -> Result<i32> {
    let out = File::create(log)?;
    let err = out.try_clone()?;
    let status = Command::new("/bin/sh")
        .args(["-c", cmd])
        .current_dir(dir)
        .env_remove("CLAUDECODE")
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .status()
        .with_context(|| format!("running `{cmd}`"))?;
    Ok(status.code().unwrap_or(128))
}

fn check(paths: &Paths, t: &mut Ticket) -> Result<Option<i32>> {
    let sha = commit(
        t,
        &format!("loop {}: edits after attempt {}", t.id, t.attempt),
    )?;
    if sha == t.base {
        t.event("the worker changed nothing");
    }
    let guarded = touched_guarded(t)?;
    if !guarded.is_empty() && !t.approved_check_edits {
        t.status = "review".into();
        t.reason = format!(
            "guarded check files changed ({}); a ticket cannot pass by changing its own check",
            guarded.join(", ")
        );
        t.event(t.reason.clone());
        t.phase = Phase::Done;
        return Ok(Some(1));
    }
    let log = t.dir(paths).join(format!("a{}-check.log", t.attempt));
    let cmd = t.check.clone();
    t.event(format!("checking {}: {cmd}", short(&sha)));
    t.save(paths)?;
    let code = run_check(&t.worktree, &cmd, &log)?;
    restore(t)?;
    t.results.insert(cmd.clone(), code);
    if matches!(code, 126 | 127) {
        t.status = "blocked".into();
        t.reason = format!("the check could not run (exit {code}: missing program or script)");
        t.last_failure = Some(failure(&cmd, code, &log, &sha));
        t.event(t.reason.clone());
        t.phase = Phase::Done;
        return Ok(Some(1));
    }
    if code == 0 {
        t.event(format!("check passed on attempt {}", t.attempt));
        t.last_failure = None;
        t.phase = Phase::Final;
        return Ok(None);
    }
    t.last_failure = Some(failure(&cmd, code, &log, &sha));
    if t.attempt < t.attempts_allowed() {
        t.event(format!(
            "check failed (exit {code}); sending the output back for repair"
        ));
        t.attempt += 1;
        t.phase = Phase::Work;
        return Ok(None);
    }
    t.status = "failed".into();
    t.reason = format!(
        "the check still fails after {} attempt(s); the work is kept for inspection",
        t.attempt
    );
    t.event(t.reason.clone());
    t.phase = Phase::Done;
    Ok(Some(1))
}

fn failure(cmd: &str, code: i32, log: &Path, sha: &str) -> Failure {
    Failure {
        command: cmd.to_string(),
        exit: code,
        tail: tail(log, TAIL_LINES),
        log: log.to_path_buf(),
        candidate: sha.to_string(),
    }
}

fn final_check(paths: &Paths, t: &mut Ticket) -> Result<Option<i32>> {
    let sha = git(&t.worktree, &["rev-parse", "HEAD"])?;
    let Some(cmd) = t.final_check.clone().filter(|f| *f != t.check) else {
        capture(paths, t, "candidate")?;
        return Ok(Some(pass(t, sha)));
    };
    let log = t.dir(paths).join("final.log");
    t.event(format!("final check on {}: {cmd}", short(&sha)));
    t.save(paths)?;
    let code = run_check(&t.worktree, &cmd, &log)?;
    restore(t)?;
    t.results.insert(cmd.clone(), code);
    if code == 0 {
        capture(paths, t, "candidate")?;
        return Ok(Some(pass(t, sha)));
    }
    t.last_failure = Some(failure(&cmd, code, &log, &sha));
    let at_base = match t.baseline.get(&cmd) {
        Some(c) => *c,
        None => {
            t.event(
                "the final check failed; running it at the base to see if the failure is older",
            );
            t.save(paths)?;
            let c = check_at_base(paths, t, &cmd)?;
            t.baseline.insert(cmd.clone(), c);
            c
        }
    };
    t.status = "blocked".into();
    t.reason = if at_base != 0 {
        format!(
            "the ticket check passed, but `{cmd}` fails (exit {code}); it also fails at the base {} (exit {at_base}), so the failure is older than this ticket",
            short(&t.base)
        )
    } else {
        format!(
            "the ticket check passed, but `{cmd}` fails (exit {code}) and passes at the base, so this candidate broke it"
        )
    };
    t.event(t.reason.clone());
    t.phase = Phase::Done;
    Ok(Some(1))
}

fn pass(t: &mut Ticket, sha: String) -> i32 {
    t.status = "passed".into();
    t.reason = "every check passed on the candidate".into();
    t.event(format!("passed: {} on {}", short(&sha), t.branch));
    t.verified = Some(sha);
    t.phase = Phase::Done;
    0
}

fn check_at_base(paths: &Paths, t: &Ticket, cmd: &str) -> Result<i32> {
    let dir = t
        .repo
        .join(".worktrees")
        .join(format!("loop-{}-base", t.id));
    let d = dir.display().to_string();
    if !dir.exists() {
        git(&t.repo, &["worktree", "add", "-q", "--detach", &d, &t.base])?;
    }
    for s in &t.share {
        let (from, to) = (t.repo.join(s), dir.join(s));
        if from.is_dir() && to.symlink_metadata().is_err() {
            if let Some(p) = to.parent() {
                fs::create_dir_all(p)?;
            }
            let _ = std::os::unix::fs::symlink(&from, &to);
        }
    }
    let code = run_check(&dir, cmd, &t.dir(paths).join("base-final.log"));
    let _ = git(&t.repo, &["worktree", "remove", "--force", &d]);
    code
}

/// Runs the picture command into `shots/<which>/`. A failed capture is noted, never a failed ticket.
fn capture(paths: &Paths, t: &mut Ticket, which: &str) -> Result<()> {
    let Some(cmd) = t.capture.clone() else {
        return Ok(());
    };
    let out = t.dir(paths).join("shots").join(which);
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&out)?;
    let log = t.dir(paths).join(format!("capture-{which}.log"));
    t.event(format!("taking pictures of the {which}: {cmd}"));
    t.save(paths)?;
    let f = File::create(&log)?;
    let e = f.try_clone()?;
    let code = Command::new("/bin/sh")
        .args(["-c", &cmd])
        .current_dir(&t.worktree)
        .env_remove("CLAUDECODE")
        .env("TACK_SHOTS", &out)
        .stdin(Stdio::null())
        .stdout(f)
        .stderr(e)
        .status()
        .map(|s| s.code().unwrap_or(128))
        .unwrap_or(127);
    restore(t)?;
    let n = pictures(&out).len();
    if code == 0 && n > 0 {
        t.event(format!(
            "{n} picture(s) of the {which} in {}",
            tilde(&paths.home, &out)
        ));
    } else {
        t.event(format!(
            "no pictures of the {which} (`{cmd}` exited {code}, {n} picture(s); log {})",
            tilde(&paths.home, &log)
        ));
    }
    Ok(())
}

fn pictures(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                matches!(
                    e.to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "webp"
                )
            })
        })
        .collect();
    out.sort();
    out
}

// ---------- looking at tickets ----------

fn all_tickets(paths: &Paths) -> Vec<Ticket> {
    let mut out: Vec<Ticket> = fs::read_dir(loops_dir(paths))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Ticket::load(paths, &e.file_name().to_string_lossy()).ok())
        .collect();
    out.sort_by(|a, b| {
        let at = |t: &Ticket| t.events.first().map(|e| e.at.clone()).unwrap_or_default();
        at(b).cmp(&at(a)).then(b.id.cmp(&a.id))
    });
    out
}

/// An id, a unique prefix of one, or (none) the newest ticket of this checkout.
fn find_id(paths: &Paths, q: Option<&str>) -> Result<String> {
    let all = all_tickets(paths);
    match q {
        Some(q) => {
            if loops_dir(paths).join(q).join("ticket.json").is_file() {
                return Ok(q.to_string());
            }
            let hits: Vec<&Ticket> = all.iter().filter(|t| t.id.starts_with(q)).collect();
            match hits.as_slice() {
                [one] => Ok(one.id.clone()),
                [] => bail!("no ticket {q}; see `tack loop status`"),
                _ => bail!("{q} matches {} tickets; give more of the id", hits.len()),
            }
        }
        None => {
            let here = git(Path::new("."), &["rev-parse", "--show-toplevel"])
                .ok()
                .map(PathBuf::from);
            let common = |p: &Path| {
                git(
                    p,
                    &["rev-parse", "--path-format=absolute", "--git-common-dir"],
                )
                .ok()
            };
            let here_common = here.as_deref().and_then(common);
            // Inside a project, only its own tickets: another project's ticket would mislead.
            let found = match &here_common {
                Some(_) => all.iter().find(|t| common(&t.repo) == here_common),
                None => all.first(),
            };
            found.map(|t| t.id.clone()).ok_or_else(|| match here {
                Some(h) => anyhow!(
                    "no tickets for {}; start one with tack loop <brief>, or name one (tack loop status lists all)",
                    h.display()
                ),
                None => anyhow!("no tickets yet; start one with tack loop <brief>"),
            })
        }
    }
}

pub fn status(paths: &Paths, id: Option<&str>, all: bool, log: bool) -> Result<i32> {
    if all || (id.is_none() && !log) {
        let tickets = all_tickets(paths);
        if tickets.is_empty() {
            println!("no tickets yet; start one with: tack loop <brief file or text> --agent pi");
            return Ok(0);
        }
        println!("{:<44} {:<14} {:<8} project", "ticket", "status", "attempt");
        for t in tickets.iter().take(if all { usize::MAX } else { 10 }) {
            println!(
                "{:<44} {:<14} {:<8} {}",
                t.id,
                shown_status(paths, t),
                format!("{}/{}", t.attempt, t.attempts_allowed()),
                t.repo.file_name().unwrap_or_default().to_string_lossy()
            );
        }
        println!("details: tack loop status <ticket>");
        return Ok(0);
    }
    let id = find_id(paths, id)?;
    let t = Ticket::load(paths, &id)?;
    print_status(paths, &t, log);
    Ok(0)
}

fn shown_status(paths: &Paths, t: &Ticket) -> String {
    if t.status == "running" && running_pids(paths, &t.id).is_empty() {
        "interrupted".into()
    } else {
        t.status.clone()
    }
}

fn try_hint(t: &Ticket) -> Option<String> {
    let wt = &t.worktree;
    let candidate = t.verified.as_deref()?;
    if git_ok(
        wt,
        &[
            "diff",
            "--quiet",
            &t.base,
            candidate,
            "--",
            ".",
            ":(exclude)tools",
            ":(exclude)*.sh",
        ],
    ) {
        return None;
    }
    Some(if wt.join("game/project.godot").is_file() {
        format!("godot --path {}/game", wt.display())
    } else if wt.join("project.godot").is_file() {
        format!("godot --path {}", wt.display())
    } else if wt.join("pubspec.yaml").is_file() {
        let flutter = if wt.join("scripts/flutterw").is_file() {
            "./scripts/flutterw"
        } else {
            "flutter"
        };
        format!("cd {} && {flutter} run -d linux", wt.display())
    } else {
        format!("cd {}", wt.display())
    })
}

fn print_status(paths: &Paths, t: &Ticket, full_log: bool) {
    let st = shown_status(paths, t);
    println!(
        "ticket   {}: {st}{}",
        t.id,
        if t.reason.is_empty() || st == "running" {
            String::new()
        } else {
            format!(" — {}", t.reason)
        }
    );
    println!(
        "attempt  {} of {} · worker {}",
        t.attempt,
        t.attempts_allowed(),
        t.worker_label()
    );
    for (label, cmd) in t.checks() {
        let base = t
            .baseline
            .get(cmd)
            .map(|c| format!(", base exit {c}"))
            .unwrap_or_default();
        let got = t
            .results
            .get(cmd)
            .map(|c| format!("candidate exit {c}"))
            .unwrap_or_else(|| "not run on a candidate yet".into());
        println!("check    {label}: {cmd} → {got}{base}");
    }
    println!(
        "worktree {}  (branch {}, base {} {})",
        t.worktree.display(),
        t.branch,
        t.base_ref,
        short(&t.base)
    );
    println!("evidence {}", tilde(&paths.home, &t.dir(paths)));
    let shots = t.dir(paths).join("shots");
    let (b, c) = (
        pictures(&shots.join("base")).len(),
        pictures(&shots.join("candidate")).len(),
    );
    if b + c > 0 {
        println!(
            "pictures {} ({b} of the base, {c} of the candidate)",
            tilde(&paths.home, &shots)
        );
    }
    if let Some(f) = &t.last_failure {
        println!(
            "\nlast failure: `{}` exit {} on {} (log {})",
            f.command,
            f.exit,
            short(&f.candidate),
            tilde(&paths.home, &f.log)
        );
        let shown = if full_log {
            fs::read_to_string(&f.log).unwrap_or_default()
        } else {
            tail(&f.log, 15)
        };
        for l in shown.lines() {
            println!("  | {l}");
        }
    }
    if full_log {
        let worker = t.dir(paths).join(format!("a{}-worker.log", t.attempt));
        println!("\nworker log ({}):", tilde(&paths.home, &worker));
        for l in tail(&worker, 40).lines() {
            println!("  | {l}");
        }
    }
    let next = match st.as_str() {
        "passed" => format!(
            "review with `tack loop diff {id}`{}, then merge {} yourself",
            try_hint(t).map(|cmd| format!(", try it with `{cmd}`")).unwrap_or_default(),
            t.branch,
            id = t.id
        ),
        "running" => format!("wait with `tack loop wait {}`", t.id),
        "interrupted" | "worker-failed" | "launch-failed" => {
            format!("tack loop resume {}", t.id)
        }
        "failed" => format!(
            "inspect with `tack loop status {id} --log`; one more try: tack loop resume {id} --repairs 1",
            id = t.id
        ),
        "review" => format!(
            "read `tack loop diff {id}`; if the check edits are right: tack loop resume {id} --approve-check-edits",
            id = t.id
        ),
        _ => format!(
            "inspect with `tack loop status {id} --log`; after fixing, re-check: tack loop resume {id}",
            id = t.id
        ),
    };
    println!("next: {next}");
}

pub fn diff(paths: &Paths, id: Option<&str>, stat: bool) -> Result<i32> {
    let id = find_id(paths, id)?;
    let t = Ticket::load(paths, &id)?;
    println!(
        "# {} · {} · git -C {} diff {}",
        t.id,
        shown_status(paths, &t),
        t.worktree.display(),
        short(&t.base)
    );
    println!("{}", git(&t.worktree, &["diff", "--stat", &t.base])?);
    if !stat {
        let full = Command::new("git")
            .arg("-C")
            .arg(&t.worktree)
            .args(["--no-pager", "diff", &t.base])
            .status()?;
        return Ok(i32::from(!full.success()));
    }
    Ok(0)
}

pub fn wait(paths: &Paths, id: Option<&str>, timeout: Option<u64>) -> Result<i32> {
    let id = find_id(paths, id)?;
    let started = Instant::now();
    loop {
        let t = Ticket::load(paths, &id)?;
        let busy = !running_pids(paths, &id).is_empty();
        // A background run takes the lock a moment after it starts.
        let starting = t.status == "running" && started.elapsed() < Duration::from_secs(5);
        if !busy && !starting {
            print_status(paths, &t, false);
            return Ok(match t.status.as_str() {
                "passed" => 0,
                _ => 1,
            });
        }
        if timeout.is_some_and(|s| started.elapsed() > Duration::from_secs(s)) {
            println!(
                "still running ({}, attempt {} of {}); wait again with: tack loop wait {id}",
                t.events.last().map(|e| e.what.as_str()).unwrap_or(""),
                t.attempt,
                t.attempts_allowed()
            );
            return Ok(BUSY);
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

pub struct CleanOpts {
    pub ids: Vec<String>,
    pub done: bool,
    pub branch: bool,
}

/// Removes finished tickets: their worktree and their record in `loops/`. The review branch stays
/// unless `--branch` is given and the branch adds nothing that is not already in its base.
pub fn clean(paths: &Paths, o: CleanOpts) -> Result<i32> {
    let mut targets: Vec<Ticket> = Vec::new();
    for q in &o.ids {
        targets.push(Ticket::load(paths, &find_id(paths, Some(q))?)?);
    }
    if o.done {
        for t in all_tickets(paths) {
            let finished = matches!(
                shown_status(paths, &t).as_str(),
                "passed" | "failed" | "blocked" | "review"
            );
            if (finished || !t.repo.is_dir()) && !targets.iter().any(|x| x.id == t.id) {
                targets.push(t);
            }
        }
    }
    if o.ids.is_empty() && !o.done {
        eprintln!("tack: name the tickets to clean, or --done for every finished one");
        eprintln!("  see them with: tack loop status");
        return Ok(2);
    }
    let mut code = 0;
    for t in targets {
        if !running_pids(paths, &t.id).is_empty() {
            println!("{}: still running; left alone", t.id);
            code = 1;
            continue;
        }
        let mut what: Vec<String> = Vec::new();
        let mut kept = String::new();
        if t.repo.is_dir() {
            for wt in [
                t.worktree.clone(),
                t.repo
                    .join(".worktrees")
                    .join(format!("loop-{}-base", t.id)),
            ] {
                if wt.exists() {
                    let d = wt.display().to_string();
                    if git(&t.repo, &["worktree", "remove", "--force", &d]).is_err() {
                        let _ = fs::remove_dir_all(&wt);
                    }
                    what.push("worktree".into());
                }
            }
            let _ = git(&t.repo, &["worktree", "prune"]);
            let has_branch = git_ok(
                &t.repo,
                &[
                    "rev-parse",
                    "--verify",
                    "-q",
                    &format!("refs/heads/{}", t.branch),
                ],
            );
            if has_branch && o.branch {
                let merged = git_ok(
                    &t.repo,
                    &["merge-base", "--is-ancestor", &t.branch, &t.base_ref],
                );
                let nothing = git_ok(&t.repo, &["diff", "--quiet", &t.base, &t.branch]);
                if merged || nothing {
                    git(&t.repo, &["branch", "-D", &t.branch])?;
                    what.push(format!("branch {}", t.branch));
                } else {
                    println!(
                        "{}: kept {} (not merged into {}); drop it with: git -C {} branch -D {}",
                        t.id,
                        t.branch,
                        t.base_ref,
                        t.repo.display(),
                        t.branch
                    );
                }
            } else if has_branch {
                kept = format!("; branch {} kept", t.branch);
            }
        }
        fs::remove_dir_all(t.dir(paths))
            .with_context(|| format!("removing {}", t.dir(paths).display()))?;
        what.push("record".into());
        println!("{}: removed {}{kept}", t.id, what.join(", "));
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_and_dates() {
        assert_eq!(
            slug("# Fix: Enter opens the to-do!"),
            "fix-enter-opens-the-to-do"
        );
        assert_eq!(slug("***"), "ticket");
        assert!(slug(&"a".repeat(80)).len() <= 28);
        let n = now();
        assert_eq!(n.len(), 20, "{n}");
        assert!(n.starts_with("20") && n.ends_with('Z'));
    }

    #[test]
    fn brief_text_or_file() {
        let (text, name) = read_brief("# Stamina\nMake it 1 bar").unwrap();
        assert_eq!(name, "Stamina");
        assert!(text.contains("1 bar"));
    }
}
