// tack craft helper, run by `tack look`, `tack judge`, `tack blender` and `tack asset` (written by tack; no dependencies).
//   look <url|file|dir> [--out DIR] [--shots N] [--every MS] [--wait MS] [--size WxH] [--orbit] [--gpu]
//   judge <QUALITY.md> <image>... [--ref "subject" | --ref photo.jpg] [--local | --claude] [--model NAME]
//   blender <script.py> [args...]
//   asset search <query> [--count N] | asset get <sketchfab uid or url> [--out DIR]
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const die = (msg, code = 2) => {
  console.error(msg);
  process.exit(code);
};

function parse(argv, flags) {
  const out = { _: [] };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (!a.startsWith("--")) {
      out._.push(a);
      continue;
    }
    const k = a.slice(2);
    if (!(k in flags)) die(`unknown option ${a}`);
    if (flags[k] === "bool") out[k] = true;
    else {
      if (i + 1 >= argv.length) die(`${a} needs a value`);
      out[k] = argv[++i];
    }
  }
  return out;
}

// ---------- look ----------

function findChrome() {
  const env = process.env.CHROME_PATH;
  if (env && fs.existsSync(env)) return env;
  const home = os.homedir();
  const globs = [
    [path.join(home, ".cache/puppeteer/chrome"), ["chrome-linux64/chrome", "chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing"]],
    [path.join(home, ".cache/ms-playwright"), ["chrome-linux/chrome", "chrome-linux64/chrome", "chrome-mac/Chromium.app/Contents/MacOS/Chromium", "chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing"]],
    [path.join(home, "Library/Caches/ms-playwright"), ["chrome-mac/Chromium.app/Contents/MacOS/Chromium", "chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing"]],
  ];
  for (const [root, tails] of globs) {
    let dirs = [];
    try {
      dirs = fs.readdirSync(root).filter((d) => !d.includes("headless")).sort().reverse();
    } catch {
      continue;
    }
    for (const d of dirs) for (const t of tails) {
      const p = path.join(root, d, t);
      if (fs.existsSync(p)) return p;
    }
  }
  for (const name of ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "chrome"]) {
    const r = spawnSync("sh", ["-c", `command -v ${name}`], { encoding: "utf8" });
    if (r.status === 0 && r.stdout.trim()) return r.stdout.trim();
  }
  for (const p of ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/Applications/Chromium.app/Contents/MacOS/Chromium"]) {
    if (fs.existsSync(p)) return p;
  }
  return null;
}

const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".css": "text/css", ".json": "application/json", ".png": "image/png", ".jpg": "image/jpeg", ".jpeg": "image/jpeg", ".webp": "image/webp", ".svg": "image/svg+xml", ".glb": "model/gltf-binary", ".gltf": "model/gltf+json", ".bin": "application/octet-stream", ".hdr": "application/octet-stream", ".exr": "application/octet-stream", ".wasm": "application/wasm", ".ktx2": "image/ktx2", ".mp3": "audio/mpeg", ".ogg": "audio/ogg", ".wav": "audio/wav" };

// A local file or folder is served over http on a free port: ES modules and fetch fail on file://.
function serve(root) {
  return new Promise((resolve) => {
    const server = http.createServer((req, res) => {
      const rel = decodeURIComponent(new URL(req.url, "http://x").pathname);
      let file = path.join(root, rel);
      if (!file.startsWith(root)) return res.writeHead(403).end();
      try {
        if (fs.statSync(file).isDirectory()) file = path.join(file, "index.html");
        const body = fs.readFileSync(file);
        res.writeHead(200, { "content-type": TYPES[path.extname(file).toLowerCase()] || "application/octet-stream" });
        res.end(body);
      } catch {
        res.writeHead(404).end("not found");
      }
    });
    server.listen(0, "127.0.0.1", () => resolve(server));
  });
}

class Cdp {
  constructor(url) {
    this.ws = new WebSocket(url);
    this.id = 0;
    this.pending = new Map();
    this.handlers = [];
    this.ws.onmessage = (m) => {
      const msg = JSON.parse(m.data);
      if (msg.id && this.pending.has(msg.id)) {
        const { ok, fail } = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        msg.error ? fail(new Error(`${msg.error.message}`)) : ok(msg.result);
      } else if (msg.method) for (const h of this.handlers) h(msg.method, msg.params);
    };
  }
  open() {
    return new Promise((ok, fail) => {
      this.ws.onopen = ok;
      this.ws.onerror = () => fail(new Error("could not connect to Chrome"));
    });
  }
  send(method, params = {}) {
    const id = ++this.id;
    this.ws.send(JSON.stringify({ id, method, params }));
    return new Promise((ok, fail) => {
      this.pending.set(id, { ok, fail });
      setTimeout(() => this.pending.has(id) && (this.pending.delete(id), fail(new Error(`${method} timed out`))), 60000);
    });
  }
  on(h) {
    this.handlers.push(h);
  }
}

// Decodes an 8-bit, non-interlaced PNG (what Chrome writes) and returns luma mean and spread.
function pngStats(buf) {
  let p = 8, w = 0, h = 0, ct = 0;
  const idat = [];
  while (p < buf.length) {
    const len = buf.readUInt32BE(p);
    const type = buf.toString("ascii", p + 4, p + 8);
    const data = buf.subarray(p + 8, p + 8 + len);
    if (type === "IHDR") {
      w = data.readUInt32BE(0);
      h = data.readUInt32BE(4);
      ct = data[9];
    } else if (type === "IDAT") idat.push(data);
    p += 12 + len;
  }
  const bpp = ct === 6 ? 4 : ct === 2 ? 3 : null;
  if (!bpp) return null;
  const raw = zlib.inflateSync(Buffer.concat(idat));
  const stride = w * bpp;
  const prev = Buffer.alloc(stride), cur = Buffer.alloc(stride);
  let n = 0, sum = 0, sum2 = 0;
  const buckets = new Map();
  for (let y = 0; y < h; y++) {
    const f = raw[y * (stride + 1)];
    const line = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    for (let x = 0; x < stride; x++) {
      const a = x >= bpp ? cur[x - bpp] : 0, b = prev[x], c = x >= bpp ? prev[x - bpp] : 0;
      let v = line[x];
      if (f === 1) v += a;
      else if (f === 2) v += b;
      else if (f === 3) v += (a + b) >> 1;
      else if (f === 4) {
        const pp = a + b - c, pa = Math.abs(pp - a), pb = Math.abs(pp - b), pc = Math.abs(pp - c);
        v += pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
      }
      cur[x] = v & 255;
    }
    if (y % 4 === 0) for (let x = 0; x < w; x += 4) {
      const i = x * bpp;
      const l = 0.2126 * cur[i] + 0.7152 * cur[i + 1] + 0.0722 * cur[i + 2];
      n++, sum += l, sum2 += l * l;
      const k = (cur[i] >> 4) * 256 + (cur[i + 1] >> 4) * 16 + (cur[i + 2] >> 4);
      buckets.set(k, (buckets.get(k) || 0) + 1);
    }
    prev.set(cur);
  }
  const mean = sum / n;
  const spread = Math.sqrt(Math.max(0, sum2 / n - mean * mean));
  const top = Math.max(...buckets.values()) / n;
  return { w, h, mean, spread, top };
}

async function look(argv) {
  const o = parse(argv, { out: "", shots: "", every: "", wait: "", size: "", orbit: "bool", gpu: "bool" });
  const target = o._[0];
  if (!target) die("usage: tack look <url|file|dir> [--out DIR] [--shots N] [--every MS] [--wait MS] [--size WxH] [--orbit] [--gpu]");
  const shots = Math.max(1, parseInt(o.shots || "1", 10));
  const every = parseInt(o.every || "1000", 10);
  const wait = parseInt(o.wait || "3000", 10);
  const [W, H] = (o.size || "1280x720").split("x").map((n) => parseInt(n, 10));
  const outDir = path.resolve(o.out || path.join("shots", `look-${new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19)}`));
  fs.mkdirSync(outDir, { recursive: true });

  let server = null, url = target;
  if (!/^[a-z]+:\/\//i.test(target)) {
    const abs = path.resolve(target);
    if (!fs.existsSync(abs)) die(`look: ${target} does not exist`);
    const isDir = fs.statSync(abs).isDirectory();
    const root = isDir ? abs : path.dirname(abs);
    server = await serve(root);
    url = `http://127.0.0.1:${server.address().port}/${isDir ? "" : encodeURIComponent(path.basename(abs))}`;
  }

  const chrome = findChrome();
  if (!chrome) die("look: no Chrome found. Fix: npx -y @puppeteer/browsers install chrome@stable --path ~/.cache/puppeteer (or set CHROME_PATH)");
  const profile = fs.mkdtempSync(path.join(os.tmpdir(), "tack-look-"));
  const gl = o.gpu ? ["--enable-gpu", "--ignore-gpu-blocklist", "--use-angle=vulkan", "--enable-features=Vulkan"] : ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"];
  const proc = spawn(chrome, ["--headless=new", "--no-first-run", "--no-default-browser-check", "--no-sandbox", "--hide-scrollbars", "--mute-audio", `--user-data-dir=${profile}`, "--remote-debugging-port=0", `--window-size=${W},${H}`, ...gl, "about:blank"], { stdio: "ignore" });

  const cleanup = () => {
    try { proc.kill("SIGKILL"); } catch {}
    try { server?.close(); } catch {}
    try { fs.rmSync(profile, { recursive: true, force: true }); } catch {}
  };
  process.on("exit", cleanup);

  let port = null;
  for (let i = 0; i < 100 && !port; i++) {
    await sleep(100);
    try { port = fs.readFileSync(path.join(profile, "DevToolsActivePort"), "utf8").split("\n")[0]; } catch {}
  }
  if (!port) die("look: Chrome did not start");
  const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const page = list.find((t) => t.type === "page");
  const cdp = new Cdp(page.webSocketDebuggerUrl);
  await cdp.open();

  const errors = [], failed = [], reqs = new Map();
  let loaded = false;
  cdp.on((m, p) => {
    if (JSON.stringify(p ?? {}).includes("/favicon.ico")) return; // browsers ask for it unprompted
    if (m === "Runtime.consoleAPICalled" && p.type === "error") errors.push("console.error: " + p.args.map((a) => a.value ?? a.description ?? "").join(" "));
    else if (m === "Runtime.exceptionThrown") errors.push("exception: " + (p.exceptionDetails.exception?.description || p.exceptionDetails.text));
    else if (m === "Log.entryAdded" && p.entry.level === "error") errors.push("browser: " + p.entry.text + (p.entry.url ? ` (${p.entry.url})` : ""));
    else if (m === "Network.requestWillBeSent") reqs.set(p.requestId, p.request.url);
    else if (m === "Network.loadingFailed" && !p.canceled) failed.push(`${reqs.get(p.requestId)}: ${p.errorText}`);
    else if (m === "Network.responseReceived" && p.response.status >= 400) failed.push(`${p.response.url}: HTTP ${p.response.status}`);
    else if (m === "Page.loadEventFired") loaded = true;
  });
  for (const d of ["Runtime", "Log", "Page", "Network"]) await cdp.send(`${d}.enable`);
  await cdp.send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 1, mobile: false });
  await cdp.send("Page.navigate", { url });
  for (let i = 0; i < 300 && !loaded; i++) await sleep(100);
  if (!loaded) errors.push("page did not finish loading in 30 s");
  await sleep(wait);

  const results = [];
  let blank = 0;
  for (let i = 0; i < shots; i++) {
    if (i > 0) {
      if (o.orbit) {
        const y = Math.round(H / 2), x0 = Math.round(W * 0.35), dx = Math.round(W * 0.3);
        await cdp.send("Input.dispatchMouseEvent", { type: "mousePressed", x: x0, y, button: "left", buttons: 1, clickCount: 1 });
        for (let s = 1; s <= 10; s++) await cdp.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: x0 + (dx * s) / 10, y, button: "left", buttons: 1 });
        await cdp.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: x0 + dx, y, button: "left", buttons: 1, clickCount: 1 });
      }
      await sleep(every);
    }
    const { data } = await cdp.send("Page.captureScreenshot", { format: "png" });
    const buf = Buffer.from(data, "base64");
    const file = path.join(outDir, `shot-${i + 1}.png`);
    fs.writeFileSync(file, buf);
    const s = pngStats(buf);
    const isBlank = s && (s.spread < 3 || s.top > 0.97);
    if (isBlank) blank++;
    results.push(`shot: ${file}` + (s ? ` (${s.w}x${s.h}, brightness ${s.mean.toFixed(0)}/255, contrast ${s.spread.toFixed(0)}, top colour ${(s.top * 100).toFixed(0)}%)` : "") + (isBlank ? "  BLANK: nothing drawn, fix this first" : ""));
  }
  const title = (await cdp.send("Runtime.evaluate", { expression: "document.title", returnByValue: true })).result.value;

  console.log(`look: ${url}${title ? ` "${title}"` : ""} (${o.gpu ? "GPU" : "software WebGL"})`);
  for (const r of results) console.log(r);
  const uniq = (a) => [...new Set(a)];
  for (const e of uniq(errors).slice(0, 12)) console.log(`error: ${e.slice(0, 300)}`);
  for (const f of uniq(failed).slice(0, 12)) console.log(`failed: ${f.slice(0, 300)}`);
  const bad = errors.length + failed.length + blank;
  console.log(bad ? `look: ${uniq(errors).length} errors, ${uniq(failed).length} failed requests, ${blank} blank shots: fix these before judging the look` : `look: ${shots} shots, no errors. Now open each shot with your read tool and score it.`);
  cleanup();
  process.exit(bad ? 1 : 0);
}

// ---------- judge ----------
// The builder never grades its own work: the judge is a different model (Claude by default) in a
// fresh context, told only that a contractor delivered this. It first describes what it literally
// sees, then answers yes/no questions per check, then scores against fixed anchors and, when given,
// a photo of the real thing. Its verdict, not the builder's opinion, decides whether the work passes.

const VERDICT_DIR = process.env.TACK_CRAFT_DIR || path.join(os.homedir(), ".cache", "tack", "craft");
const ANCHORS = "Score anchors: 0-2 = blocks, boxes or primitives stuck together, a toy; 3-4 = recognisable but crude (seams, cut-off ends, wrong proportions); 5-6 = decent hobby or indie work; 7 = good, with clear flaws a professional would send back; 8 = a professional studio would ship it; 9-10 = hard to tell from the reference.";

// The judge sees the bar, not the history: the builder's own round scores and earlier verdicts are
// cut out so they cannot anchor it.
function cleanBrief(text) {
  const out = [];
  let skip = false;
  for (const line of text.split("\n")) {
    if (/^#{1,3}\s/.test(line)) skip = /^#{1,3}\s*(round\b|judge verdict|review\b|scores?\b|verdict\b)/i.test(line);
    if (!skip) out.push(line);
  }
  return out.join("\n").trim();
}

function judgePrompt(brief, images, refs) {
  return [
    "You are the final quality judge at a top studio. A contractor delivered the work shown in the screenshots. You are rewarded for accurate, harsh judgement, never for kindness; the contractor's own claims count for nothing.",
    "",
    "THE BRIEF (the ask, what top work looks like, and the checks):",
    brief.trim(),
    "",
    refs.length ? `REFERENCE photos of the real subject: ${refs.join(" ")}` : "No reference photo was given: compare against what the real subject looks like.",
    `SCREENSHOTS of the delivered work: ${images.join(" ")}`,
    "",
    "Do this in order:",
    "1. LOOK: for each screenshot, describe in plain words what is literally there: shapes, joins, silhouette, surfaces, light, anything broken. Describe, do not judge yet. If it looks like boxes, slabs or primitives, say so.",
    "2. COMPARE: put the work next to the reference (or the real subject) and list every visible difference in proportion, shape and surface.",
    "3. CHECKS: for each check in the brief, answer 2 to 4 concrete yes/no questions that decide it, then give a score. " + ANCHORS,
    "4. FIXES: the 5 changes that would raise the lowest scores most, most important first, each concrete enough to do (what to change, which technique, what it should look like after). If the approach itself caps the result (for example a box-built body), the first fix is to change the approach and name the better one.",
    "",
    'End with exactly one fenced ```json block: {"scores": {"<short check name>": <0-10>}, "pass": <true only if every score is 8 or more>, "fixes": ["..."], "summary": "<one sentence>"}',
  ].join("\n");
}

function parseVerdict(text) {
  const blocks = [...text.matchAll(/```json\s*([\s\S]*?)```/g)];
  const raw = blocks.length ? blocks[blocks.length - 1][1] : (text.match(/\{[\s\S]*"scores"[\s\S]*\}/) || [""])[0];
  try {
    const v = JSON.parse(raw);
    const scores = Object.values(v.scores || {}).map(Number);
    v.pass = scores.length > 0 && scores.every((n) => n >= 8);
    return v;
  } catch {
    return null;
  }
}

async function fetchRefs(query, dir) {
  const api = "https://commons.wikimedia.org/w/api.php?action=query&format=json&generator=search&gsrnamespace=6&gsrlimit=8&prop=imageinfo&iiprop=url|mime&iiurlwidth=1024&gsrsearch=" + encodeURIComponent(`${query} filetype:bitmap -drawing -sketch -painting -illustration -engraving -diagram -map`);
  const out = [];
  try {
    const res = await fetch(api, { headers: { "user-agent": "tack-craft/1.0 (reference photo lookup)" } });
    const pages = Object.values((await res.json()).query?.pages || {}).sort((a, b) => a.index - b.index);
    for (const p of pages) {
      const info = p.imageinfo?.[0];
      if (!info || info.mime !== "image/jpeg") continue; // photos, not drawings or diagrams
      const img = await fetch(info.thumburl || info.url, { headers: { "user-agent": "tack-craft/1.0" } });
      if (!img.ok) continue;
      const file = path.join(dir, `ref-${out.length + 1}.jpg`);
      fs.writeFileSync(file, Buffer.from(await img.arrayBuffer()));
      out.push(file);
      if (out.length >= 2) break;
    }
  } catch {}
  return out;
}

function judgeWithClaude(prompt, cwd, model) {
  const r = spawnSync("claude", ["-p", prompt, "--model", model, "--allowedTools", "Read", "--output-format", "text"], { cwd, encoding: "utf8", timeout: 900000, maxBuffer: 1 << 24 });
  if (r.error?.code === "ENOENT") return { error: "claude not installed" };
  if (r.status !== 0) return { error: `claude failed (exit ${r.status}): ${(r.stderr || r.stdout || "").trim().slice(0, 300)}` };
  return { text: r.stdout.trim() };
}

async function judgeWithLocal(prompt, images, refs) {
  const base = (process.env.TACK_JUDGE_URL || "http://127.0.0.1:8080/v1").replace(/\/$/, "");
  let model;
  try {
    model = (await (await fetch(`${base}/models`)).json()).data?.[0]?.id;
  } catch {
    return { error: `no local model answering at ${base}` };
  }
  const img = (f) => ({ type: "image_url", image_url: { url: `data:image/${f.endsWith(".png") ? "png" : "jpeg"};base64,${fs.readFileSync(f).toString("base64")}` } });
  const content = [{ type: "text", text: prompt }];
  for (const f of refs) content.push({ type: "text", text: `Reference photo ${path.basename(f)}:` }, img(f));
  for (const f of images) content.push({ type: "text", text: `Screenshot ${path.basename(f)}:` }, img(f));
  const ask = async (messages, max_tokens) => {
    const res = await fetch(`${base}/chat/completions`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ model, messages, temperature: 0.2, max_tokens }) });
    const j = await res.json();
    return (j.choices?.[0]?.message?.content || "").trim() || JSON.stringify(j).slice(0, 300);
  };
  try {
    const messages = [{ role: "user", content }];
    let text = await ask(messages, 16000);
    // A long analysis can run out before the verdict: ask for the JSON on its own.
    if (!parseVerdict(text)) {
      messages.push({ role: "assistant", content: text }, { role: "user", content: 'Now give only the final fenced ```json block: {"scores": {...}, "pass": ..., "fixes": [...], "summary": "..."}' });
      text += "\n\n" + (await ask(messages, 3000));
    }
    return { text };
  } catch (e) {
    return { error: `local judge failed: ${e.message}` };
  }
}

async function judge(argv) {
  const o = parse(argv, { model: "", ref: "", local: "bool", claude: "bool" });
  const [brief, ...images] = o._.map((p) => path.resolve(p));
  if (!brief || !images.length) die('usage: tack judge <QUALITY.md> <screenshot.png>... [--ref "horse side view" | --ref photo.jpg] [--local | --claude] [--model opus]');
  for (const f of [brief, ...images]) if (!fs.existsSync(f)) die(`judge: ${f} does not exist`);
  const shotsDir = path.dirname(images[0]);
  let refs = [];
  if (o.ref && fs.existsSync(o.ref)) refs = [path.resolve(o.ref)];
  else if (o.ref) {
    refs = await fetchRefs(o.ref, shotsDir);
    if (!refs.length) console.log(`judge: no reference photo found for "${o.ref}"; judging without one`);
  }
  const prompt = judgePrompt(cleanBrief(fs.readFileSync(brief, "utf8")), images, refs);
  const useClaude = !o.local && (o.claude || spawnSync("sh", ["-c", "command -v claude"]).status === 0);
  const by = useClaude ? `Claude ${o.model || process.env.TACK_JUDGE_MODEL || process.env.TACK_REVIEW_MODEL || "opus"}` : "local model (fresh context)";
  let r = useClaude ? judgeWithClaude(prompt, path.dirname(brief), o.model || process.env.TACK_JUDGE_MODEL || process.env.TACK_REVIEW_MODEL || "opus") : await judgeWithLocal(prompt, images, refs);
  if (r.error && useClaude && !o.claude) {
    console.log(`judge: ${r.error}; using the local model instead`);
    r = await judgeWithLocal(prompt, images, refs);
  }
  if (r.error) die(`judge: ${r.error}`, 1);
  const v = parseVerdict(r.text);
  console.log(r.text.replace(/```json[\s\S]*?```\s*$/, "").trim());
  if (!v) die("judge: the judge gave no readable scores; run it again", 1);
  const record = { time: Date.now(), by, brief, images, refs, ...v };
  fs.mkdirSync(VERDICT_DIR, { recursive: true });
  fs.writeFileSync(path.join(VERDICT_DIR, "verdict.json"), JSON.stringify(record, null, 2));
  const lines = Object.entries(v.scores).map(([k, n]) => `${k} ${n}/10`).join(", ");
  fs.appendFileSync(brief, `\n## Judge verdict (${new Date().toISOString().slice(0, 16)}, ${by}): ${v.pass ? "PASS" : "FAIL"}\nScores: ${lines}\n${(v.fixes || []).map((f, i) => `${i + 1}. ${f}`).join("\n")}\n`);
  console.log(`\nverdict: ${v.pass ? "PASS" : "FAIL"} (${by}) — ${lines}`);
  if (!v.pass) console.log("Do the fixes above, take new screenshots with tack look, then run tack judge again. Your own scores do not count.");
  process.exit(v.pass ? 0 : 1);
}

// ---------- blender ----------
// Runs Blender headless (native or Flathub) on a Python script, for organic models: build, export GLB, render a preview.
function blender(argv) {
  // `tack blender creature ...` runs the built-in smooth-creature builder (see the craft skill).
  const script = argv[0] === "creature" && process.env.TACK_CREATURE_PY ? process.env.TACK_CREATURE_PY : argv[0];
  if (!script || !fs.existsSync(script)) die("usage: tack blender <script.py | creature> [args for the script...]");
  const native = spawnSync("sh", ["-c", "command -v blender"], { encoding: "utf8" }).stdout.trim();
  const flatpak = !native && spawnSync("sh", ["-c", "flatpak info org.blender.Blender >/dev/null 2>&1"]).status === 0;
  if (!native && !flatpak) die("blender: Blender is not installed. Fix: flatpak install flathub org.blender.Blender (or your package manager)");
  const args = ["-b", "--factory-startup", "--python", path.resolve(script), "--", ...argv.slice(argv[1] === "--" ? 2 : 1)];
  // The flatpak launcher cds into /app/blender: call the binary directly so relative paths (--out shots/x) where you are.
  const cmd = native ? [native, ...args] : ["flatpak", "run", "--filesystem=home", "--filesystem=/tmp", "--command=sh", "org.blender.Blender", "-c", 'cd "$0" && exec /app/blender/blender "$@"', process.cwd(), ...args];
  const r = spawnSync(cmd[0], cmd.slice(1), { encoding: "utf8", maxBuffer: 1 << 26, timeout: 1800000 });
  const out = (r.stdout || "") + (r.stderr || "");
  // Drop Blender's banner and per-tile render progress; keep the script's prints and every error.
  const noise = /^(Blender \d|Read prefs|Read blend|Fra:\d|\d\d:\d\d:\d\d \| INFO: (?!Finished)|Color management:|Warning: .*fontconfig|I\d+ .*(oiio|OpenImageDenoise)|$)/;
  console.log(out.split("\n").filter((l) => !noise.test(l.trim())).slice(-80).join("\n"));
  process.exit(r.status ?? 1);
}

// ---------- asset ----------
// Real models beat models built from code: a scanned or sculpted asset is how studios get
// "realistic". Search is public; download needs the owner's Sketchfab API token (free account,
// https://sketchfab.com/settings/password), from $SKETCHFAB_API_TOKEN or ~/.config/tack/sketchfab-token.

function sketchfabToken() {
  if (process.env.SKETCHFAB_API_TOKEN) return process.env.SKETCHFAB_API_TOKEN.trim();
  try {
    return fs.readFileSync(path.join(os.homedir(), ".config", "tack", "sketchfab-token"), "utf8").trim();
  } catch {
    return "";
  }
}

async function asset(argv) {
  const [sub, ...more] = argv;
  const o = parse(more, { count: "", out: "", thumbs: "" });
  if (sub === "search") {
    const q = o._.join(" ");
    if (!q) die("usage: tack asset search <what> [--count 10]");
    const url = `https://api.sketchfab.com/v3/search?type=models&downloadable=true&count=${o.count || 10}&q=${encodeURIComponent(q)}`;
    const j = await (await fetch(url)).json();
    const rows = (j.results || []).map((m) => ({ uid: m.uid, name: m.name, licence: m.license?.label || "?", faces: m.faceCount, anims: m.animationCount, likes: m.likeCount, url: `https://sketchfab.com/3d-models/${m.uid}`, thumb: (m.thumbnails?.images || []).sort((a, b) => b.width - a.width).find((t) => t.width <= 1024)?.url }));
    if (!rows.length) return console.log(`no downloadable models for "${q}"`);
    if (o.thumbs) fs.mkdirSync(o.thumbs, { recursive: true });
    for (const r of rows) {
      let line = `${r.uid}  ${r.name}  | ${r.licence} | ${r.faces} faces | ${r.anims} animations | ${r.likes} likes | ${r.url}`;
      if (o.thumbs && r.thumb) {
        const f = path.join(o.thumbs, `${r.uid}.jpg`);
        try {
          fs.writeFileSync(f, Buffer.from(await (await fetch(r.thumb)).arrayBuffer()));
          line += ` | thumbnail ${f}`;
        } catch {}
      }
      console.log(line);
    }
    console.log(`\nLook at the thumbnails (--thumbs DIR saves them), pick the most realistic with a licence that fits, then: tack asset get <uid> --out assets/`);
    console.log(sketchfabToken() ? "Download token: found." : "Download token: missing. Ask the owner once for a Sketchfab API token (https://sketchfab.com/settings/password) and to save it to ~/.config/tack/sketchfab-token.");
    return;
  }
  if (sub === "get") {
    const uid = (o._[0] || "").match(/([0-9a-f]{32})/)?.[1];
    if (!uid) die("usage: tack asset get <sketchfab uid or url> [--out DIR]");
    const token = sketchfabToken();
    if (!token) die("asset: no Sketchfab token. Ask the owner for one (https://sketchfab.com/settings/password) saved to ~/.config/tack/sketchfab-token, or give them the model link to download by hand.", 1);
    const info = await (await fetch(`https://api.sketchfab.com/v3/models/${uid}`)).json();
    const dl = await fetch(`https://api.sketchfab.com/v3/models/${uid}/download`, { headers: { Authorization: `Token ${token}` } });
    if (!dl.ok) die(`asset: download refused (${dl.status}): ${(await dl.text()).slice(0, 200)}`, 1);
    const links = await dl.json();
    const pick = links.glb || links.gltf;
    if (!pick?.url) die(`asset: no glTF download offered for ${uid}`, 1);
    const out = path.resolve(o.out || "assets", (info.slug || uid).slice(0, 60));
    fs.mkdirSync(out, { recursive: true });
    const buf = Buffer.from(await (await fetch(pick.url)).arrayBuffer());
    if (links.glb) fs.writeFileSync(path.join(out, "model.glb"), buf);
    else {
      const zip = path.join(out, "model.zip");
      fs.writeFileSync(zip, buf);
      const r = spawnSync("unzip", ["-o", "-q", zip, "-d", out]);
      if (r.status !== 0) die(`asset: could not unzip ${zip}`, 1);
      fs.unlinkSync(zip);
    }
    const credit = `${info.name} by ${info.user?.displayName || info.user?.username} (${info.viewerUrl}), licence ${info.license?.label || "?"}`;
    fs.writeFileSync(path.join(out, "CREDIT.txt"), credit + "\n");
    console.log(`saved to ${out}\n${credit}\nPut that credit line in the project README.`);
    return;
  }
  die("usage: tack asset search <what> | tack asset get <uid> [--out DIR]");
}

const [cmd, ...rest] = process.argv.slice(2);
if (cmd === "look") await look(rest);
else if (cmd === "judge" || cmd === "review") await judge(rest);
else if (cmd === "blender") blender(rest);
else if (cmd === "asset") await asset(rest);
else die("usage: craft.mjs look|judge|blender|asset ...");
