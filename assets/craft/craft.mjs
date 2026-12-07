// tack craft helper, run by `tack look` and `tack review` (written by tack; no dependencies).
//   look <url|file|dir> [--out DIR] [--shots N] [--every MS] [--wait MS] [--size WxH] [--orbit] [--gpu]
//   review <QUALITY.md> <image>... [--model NAME]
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

// ---------- review ----------

function review(argv) {
  const o = parse(argv, { model: "" });
  const [brief, ...images] = o._.map((p) => path.resolve(p));
  if (!brief || !images.length) die("usage: tack review <QUALITY.md> <screenshot.png>... [--model opus|sonnet]");
  for (const f of [brief, ...images]) if (!fs.existsSync(f)) die(`review: ${f} does not exist`);
  const model = o.model || process.env.TACK_REVIEW_MODEL || "opus";
  const prompt = [
    "You are a demanding art director and senior engineer at a top studio, reviewing work a weaker model made.",
    `Read the brief: ${brief} (the ask, the reference for what top work looks like, and the checks).`,
    `Then open and study each screenshot: ${images.join(" ")}`,
    "Score every check 0-10 against the reference, not against effort; 8 means a professional would accept it.",
    "Then list the 5 fixes that would raise the scores most, most important first. Make each concrete enough to do: what to change, which technique, asset or setting, and what it should look like after.",
    "Flag anything that contradicts the ask (for example a stylised look when realistic was asked) and any claim in the brief the pictures do not back up.",
    "Plain text, under 300 words, no preamble.",
  ].join("\n");
  const r = spawnSync("claude", ["-p", prompt, "--model", model, "--allowedTools", "Read", "--output-format", "text"], { cwd: path.dirname(brief), encoding: "utf8", timeout: 600000, maxBuffer: 1 << 24 });
  if (r.error?.code === "ENOENT") die("review: Claude Code (`claude`) is not installed; skip this step and say so");
  if (r.status !== 0) die(`review: claude failed (exit ${r.status}): ${(r.stderr || r.stdout || "").trim().slice(0, 500)}`);
  console.log(r.stdout.trim());
}

const [cmd, ...rest] = process.argv.slice(2);
if (cmd === "look") await look(rest);
else if (cmd === "review") review(rest);
else die("usage: craft.mjs look|review ...");
