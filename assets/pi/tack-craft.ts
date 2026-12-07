// tack-craft: written by tack. `tack install` rewrites this file; `tack off craft-gate --pi` removes it.
// The quality gate. A local model stops at the first version that runs and says "here you go",
// and when asked to score its own work it gives itself 8/10 for a horse made of boxes. So:
// - visual build requests pass only on an independent judge's verdict (`tack judge`: Claude, or the
//   local model in a fresh context with a reference photo), newer than the last edit; the
//   builder's own scores are ignored, and the judge's fixes are sent back, up to MAX_ROUNDS;
// - other runs that changed files must run the result and reply with a `Checked:` line.
// Build requests also get a pointer to the craft skill before the model starts.
import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

const MAX_ROUNDS = 6;
const VERDICT = join(process.env.TACK_CRAFT_DIR || join(homedir(), ".cache", "tack", "craft"), "verdict.json");

type Verdict = { time: number; pass: boolean; by?: string; scores?: Record<string, number>; fixes?: string[]; summary?: string };
function readVerdict(): Verdict | null {
  try {
    return JSON.parse(readFileSync(VERDICT, "utf8")) as Verdict;
  } catch {
    return null;
  }
}
const MAKE =
  /\b(make|create|build|design|generate|draw|render|animate|prototype|realistic|aaa|polish(ed)?|beautiful|stunning|game|website|landing page|3d)\b/i;
const VISUAL =
  /\b(3d|three\.?js|webgl|scene|render|model|animat\w*|game|page|site|website|ui|ux|css|svg|image|logo|icon|design|visual|realistic|aaa|shader|canvas|chart|sprite|level|horse|character)\b/i;
const IMAGE = /\.(png|jpe?g|webp|gif)$/i;
// A shell command that writes a file: a redirect (not to /dev/null or a numbered stream), a
// heredoc into a file, an in-place edit, or a download.
const SHELL_WRITE =
  /(^|[^0-9&>])>{1,2}\s*(?!\/dev\/null|&)[\w.~/$"'-]|\btee\b|\bsed\s+-i|\bcurl\b[^|]*\s-[a-zA-Z]*o\s|\bwget\b|\bcp\b|\bmv\b|\bnpm (i|install)\b/;

// Notes and scores (QUALITY.md, README.md) are not the work: writing them needs no new look.
const NOTE = /\.(md|txt)$/i;
const REDIRECT = /(?:^|[^0-9&>])>{1,2}\s*([^\s;|&<>]+)/g;
function shellWrites(cmd: string): boolean {
  if (/\btack look\b/.test(cmd) || !SHELL_WRITE.test(cmd)) return false;
  const targets = [...cmd.matchAll(REDIRECT)].map((m) => m[1].replace(/["']/g, ""));
  const other = /\btee\b|\bsed\s+-i|\bcurl\b|\bwget\b|\bcp\b|\bmv\b|\bnpm (i|install)\b/.test(cmd);
  return other || targets.some((t) => t !== "/dev/null" && !NOTE.test(t));
}

const BAR =
  "If QUALITY.md is missing, write it first (craft skill): the ask word for word, what a top studio " +
  "or expert would ship for it, 5 to 8 checks you can pass or fail by looking, and a kill list. " +
  "Score every check 0 to 10 against that reference, not against your first version; 8 means a " +
  "professional would accept it. Write the scores in QUALITY.md under a new `## Round N`.";

export default function (pi: ExtensionAPI) {
  let prompt = "";
  let wrote = 0;
  let looked = false;
  let ran = false;
  let rounds = 0;
  let lastText = "";
  let startedAt = 0;
  let lastWriteAt = 0;

  pi.on("before_agent_start", (event) => {
    if (event.messageType !== "user") return undefined;
    prompt = event.prompt ?? "";
    wrote = 0;
    looked = false;
    ran = false;
    rounds = 0;
    lastText = "";
    startedAt = Date.now();
    lastWriteAt = 0;
    if (!MAKE.test(prompt)) return undefined;
    return {
      message: {
        customType: "tack-craft",
        display: false,
        content:
          "This is a build request: the owner wants the excellent version, not the first one that runs. " +
          "Read the craft skill's SKILL.md now and follow it: write QUALITY.md (the bar), choose an approach " +
          "that can reach it, build, `tack look` the result, then `tack judge` it. An independent judge " +
          "decides when it is good enough, not you: keep fixing what the judge names until it passes. " +
          "Short replies, never short work.",
      },
    };
  });

  pi.on("tool_call", (event) => {
    const input = (event.input ?? {}) as Record<string, unknown>;
    if (event.toolName === "write" || event.toolName === "edit") {
      if (NOTE.test(String(input.path ?? input.file_path ?? ""))) return undefined;
      wrote++;
      lastWriteAt = Date.now();
      looked = false;
      ran = false;
    } else if (event.toolName === "read") {
      const p = String(input.path ?? input.file_path ?? "");
      if (IMAGE.test(p)) looked = true;
    } else if (event.toolName === "bash") {
      const cmd = String(input.command ?? "");
      if (shellWrites(cmd)) {
        wrote++;
        lastWriteAt = Date.now();
        looked = false;
        ran = false;
      } else {
        ran = true;
      }
    }
    return undefined;
  });

  pi.on("message_end", (event) => {
    const m = event.message as { role?: string; content?: unknown };
    if (m?.role !== "assistant") return undefined;
    const parts = Array.isArray(m.content) ? m.content : [m.content];
    const text = parts
      .map((p) => (typeof p === "string" ? p : (p as { type?: string; text?: string })?.type === "text" ? (p as { text: string }).text : ""))
      .join("\n")
      .trim();
    if (text) lastText = text;
    return undefined;
  });

  pi.on("agent_before_settle", (event) => {
    if (!wrote || rounds >= MAX_ROUNDS) return undefined;
    const make = MAKE.test(prompt);
    const visual = VISUAL.test(prompt);
    const send = (lines: string[]) => ({
      entries: [...event.entries, { type: "custom_message", customType: "tack-craft", content: lines.join("\n"), display: false }],
      continue: true,
    });

    if (make && visual) {
      const v = readVerdict();
      const fresh = v !== null && v.time > Math.max(lastWriteAt, startedAt);
      if (fresh && v.pass) return undefined;
      rounds++;
      const say = [`Quality gate, round ${rounds} of ${MAX_ROUNDS}. Do not reply yet. Your own scores do not count; an independent judge decides.`];
      if (!fresh) {
        say.push(
          "Take fresh screenshots of the current version (`tack look <url-or-file> --out shots/round-N --shots 3 --every 1500`, add `--orbit` for 3D; fix any error or BLANK first), " +
            'then run `tack judge QUALITY.md shots/round-N/*.png --ref "<the real subject, e.g. horse side view>"` and read its verdict.',
        );
      } else {
        const scores = Object.entries(v.scores ?? {}).map(([k, n]) => `${k} ${n}/10`).join(", ");
        say.push(`The judge (${v.by ?? "independent"}) FAILED the current version: ${scores}. ${v.summary ?? ""}`);
        say.push("Its fixes, most important first:\n" + (v.fixes ?? []).map((f, i) => `${i + 1}. ${f}`).join("\n"));
        say.push(
          "Do fix 1 properly (if it says the approach caps the result, change the approach: see the craft skill's references), then look and judge again. Do not argue with the verdict or lower the bar.",
        );
      }
      if (rounds === MAX_ROUNDS) {
        say.push("This is the last gate round. If the judge still fails it, reply with the judge's scores, say plainly it is not yet realistic/finished, and name the one change that would fix it.");
      }
      return send(say);
    }

    const checkedLine = lastText.split("\n").find((l) => /^\W*Checked:/i.test(l)) ?? "";
    const checked = checkedLine !== "";
    // Scores as "anatomy 8/10" or "anatomy 8", read from the Checked line only.
    const scores = [...checkedLine.matchAll(/(?<![\d.\/])(\d+(?:\.\d+)?)(?:\s*\/\s*10)?(?!\d|\.\d|\s*(shots?|runs?|rounds?|errors?|views?|angles?|x\b))/gi)]
      .map((s) => Number(s[1]))
      .filter((n) => n <= 10);
    const low = scores.filter((s) => s < 8);
    const evidence = visual ? looked : looked || ran;
    if (evidence && checked && low.length === 0 && (!make || scores.length > 0)) return undefined;

    rounds++;
    const say: string[] = [`Quality gate, round ${rounds} of ${MAX_ROUNDS}. Do not reply yet.`];
    if (!evidence) {
      say.push(
        visual
          ? "You changed files and have not looked at the result since. Run `tack look <url-or-file> --shots 3 --every 1500` (add `--orbit` for a 3D scene), fix any error, failed request or BLANK it reports, then open every screenshot with read and really look."
          : "You changed files and have not run anything since. Run the result (or its tests) on real input and read the output.",
      );
    }
    if (make) say.push(BAR);
    if (low.length) {
      say.push(`Your own scores include ${low.map((s) => `${s}/10`).join(", ")}. Fix the lowest-scoring check now, look again, and rescore.`);
    } else if (make) {
      say.push("If any check is below 8, fix the biggest flaw, look again and rescore before you reply.");
    }
    say.push(
      "Then reply, with one line `Checked: <how you looked> — scores <check: n/10, ...>`. " +
        "Never call it done, realistic or AAA while a check is below 8.",
    );
    if (rounds === MAX_ROUNDS) {
      say.push("This is the last gate round: if a check is still below 8, say plainly which, why, and what would fix it.");
    }
    return send(say);
  });
}
