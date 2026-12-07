// tack-craft: written by tack. `tack install` rewrites this file; `tack off craft-gate --pi` removes it.
// The quality gate. A local model stops at the first version that runs and says "here you go".
// This extension does not let a run that changed files end until the model has looked at the
// result (screenshots for anything visual, a real run otherwise), scored it against the bar, and
// fixed what scored below 8: up to MAX_ROUNDS extra rounds per prompt. Build requests also get a
// pointer to the craft skill before the model starts.
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

const MAX_ROUNDS = 4;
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

  pi.on("before_agent_start", (event) => {
    if (event.messageType !== "user") return undefined;
    prompt = event.prompt ?? "";
    wrote = 0;
    looked = false;
    ran = false;
    rounds = 0;
    lastText = "";
    if (!MAKE.test(prompt)) return undefined;
    return {
      message: {
        customType: "tack-craft",
        display: false,
        content:
          "This is a build request: the owner wants the excellent version, not the first one that runs. " +
          "Read the craft skill's SKILL.md now and follow it: write QUALITY.md (the bar), research how " +
          "experts do it and the best assets, build, then `tack look` the result and open the pictures, " +
          "score, fix the worst flaw, and repeat until every check is 8/10 or better. " +
          "Short replies, never short work.",
      },
    };
  });

  pi.on("tool_call", (event) => {
    const input = (event.input ?? {}) as Record<string, unknown>;
    if (event.toolName === "write" || event.toolName === "edit") {
      if (NOTE.test(String(input.path ?? input.file_path ?? ""))) return undefined;
      wrote++;
      looked = false;
      ran = false;
    } else if (event.toolName === "read") {
      const p = String(input.path ?? input.file_path ?? "");
      if (IMAGE.test(p)) looked = true;
    } else if (event.toolName === "bash") {
      const cmd = String(input.command ?? "");
      if (shellWrites(cmd)) {
        wrote++;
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
    return {
      entries: [...event.entries, { type: "custom_message", customType: "tack-craft", content: say.join("\n"), display: false }],
      continue: true,
    };
  });
}
