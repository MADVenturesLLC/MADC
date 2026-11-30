/**
 * D-756 git panel snapshot tests: T1–T11 + T3p (PIN-madc-M0-omarchy-D756-git-snapshot-verdict-words.md §6).
 *
 * Covers every failure mode in §4.1–§4.5 and kills mutations M1–M26, M41–M48, M67–M74.
 */
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import {
  appendFileSync,
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, dirname, join } from "node:path";
import { Readable } from "node:stream";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { listCatalog } from "@madc/engine/client";
import type { CliIO } from "../io.ts";
import { RecordingOut, VirtualTty } from "../testing/virtual-tty.ts";
import { type AppOptions, type KeyValue, WitnessApp } from "./app.ts";
import type { BannerData } from "./frames.ts";
import {
  type GitSnapshotHandle,
  panelGitEnv,
  readGitSnapshot,
  startGitSnapshot,
} from "./git-snapshot.ts";
import { runWitnessApp } from "./launch.ts";
import { glyphsFor } from "./style.ts";
import { type GitSnapshot, gitPanelRows } from "./tokyo.ts";

const APP_DIR = dirname(fileURLToPath(import.meta.url));
const APP_FIXTURE = fileURLToPath(new URL("../testing/app-fixture.ts", import.meta.url));

async function until(cond: () => boolean, what: string, deadlineMs = 15_000): Promise<void> {
  const t0 = Date.now();
  while (!cond()) {
    if (Date.now() - t0 > deadlineMs) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 10));
  }
}

function isPidAlive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch (err) {
    if ((err as NodeJS.ErrnoException).code === "ESRCH") return false;
    throw err;
  }
}

function stripAnsi(s: string): string {
  // biome-ignore lint/suspicious/noControlCharactersInRegex: stripping ANSI escape sequences for frame checks
  return s.replace(/\u001b\[[0-9;?]*[A-Za-z]/g, "");
}

function makeFakeGit(dir: string, scriptBody: string): string {
  const binDir = join(dir, "fake-bin");
  mkdirSync(binDir, { recursive: true });
  const gitPath = join(binDir, "git");
  writeFileSync(gitPath, `#!/bin/sh\n${scriptBody}\n`, "utf8");
  chmodSync(gitPath, 0o755);
  return binDir;
}

/** Build a PATH without any directory containing an executable `git`, while keeping `node`/`bun`. */
function pathWithoutGit(dir: string): string {
  const safeBin = join(dir, "no-git-bin");
  mkdirSync(safeBin, { recursive: true });
  const rtName = process.execPath.endsWith("bun") ? "bun" : "node";
  const linkPath = join(safeBin, rtName);
  if (!existsSync(linkPath)) symlinkSync(process.execPath, linkPath);
  return safeBin;
}

function makeBanner(home: string, cwd: string): BannerData {
  return {
    version: "0.0.0",
    protocol: "madc-m1/1",
    seatId: "madc-default",
    seatSha: "6a2b9c46b956",
    backing: "kimi-code",
    backingLane: "allowed-direct",
    requested: "kimi-coding/kimi-for-coding",
    served: null,
    home,
    homeSource: "default",
    userHome: "/home/mike",
    cwd,
    threadId: null,
    doctor: {
      running: false,
      pass: 7,
      warn: 0,
      fail: 0,
      skip: 2,
      ms: 10,
      warnRows: [],
      allRows: [],
      failAtLaunch: false,
    },
    registry: {
      entries: 16,
      wired: ["kimi-code", "claude-code", "codex"],
      direct: 7,
      vendor: 3,
      interactive: 2,
      forbidden: 4,
    },
    uiNote: null,
    tools: ["read_file"],
    skills: [],
  };
}

function makeIo(
  _home: string,
  cwd: string,
  opts: {
    engineEntry?: string;
    stdout?: RecordingOut;
    stderr?: RecordingOut;
    env?: Record<string, string>;
  } = {},
): CliIO {
  return {
    stdout: opts.stdout ?? new RecordingOut(),
    stderr: opts.stderr ?? new RecordingOut(),
    stdin: Readable.from([]),
    env: opts.env ?? { TERM: "xterm-256color", LANG: "en_US.UTF-8", COLORTERM: "truecolor" },
    stdoutIsTTY: true,
    stderrIsTTY: true,
    stdinIsTTY: true,
    columns: 110,
    rows: 32,
    cwd,
    engineEntry: opts.engineEntry ?? APP_FIXTURE,
  };
}

function createApp(tty: VirtualTty, opts: AppOptions): WitnessApp {
  const app = new WitnessApp(tty, opts);
  tty.onKey((k) => app.onKey(k));
  tty.onResize(() => app.onResize());
  return app;
}

function sendPrompt(tty: VirtualTty, text: string): void {
  for (const ch of text) tty.key({ char: ch } as KeyValue);
  tty.key("enter");
}

function extractBody(src: string, sig: string): string {
  const start = src.indexOf(sig);
  assert.ok(start >= 0, `expected ${sig}`);
  const brace = src.indexOf("{", start);
  assert.ok(brace >= 0, `expected opening brace for ${sig}`);
  let depth = 0;
  for (let i = brace; i < src.length; i++) {
    const ch = src[i];
    if (ch === "{") depth++;
    else if (ch === "}") {
      depth--;
      if (depth === 0) return src.slice(brace, i + 1);
    }
  }
  throw new Error(`unbalanced braces for ${sig}`);
}

describe("D-756 git panel snapshot (T1–T11, T3p)", () => {
  it("T1: static render path has zero process/fs imports in tokyo.ts and zero git/fs calls in render functions", () => {
    const tokyoSrc = readFileSync(join(APP_DIR, "tokyo.ts"), "utf8");
    const appSrc = readFileSync(join(APP_DIR, "app.ts"), "utf8");
    assert.doesNotMatch(tokyoSrc, /from\s+["']node:child_process["']/);
    assert.doesNotMatch(tokyoSrc, /from\s+["']node:fs["']/);
    assert.doesNotMatch(tokyoSrc, /from\s+["']node:fs\/promises["']/);
    assert.doesNotMatch(tokyoSrc, /from\s+["']\.\/git-snapshot/);

    const forbidden =
      /\b(execFile|execFileSync|spawn|spawnSync|readFileSync|statSync|readGitPanel|startGitSnapshot|readGitSnapshot)\b/;
    for (const [label, body] of [
      ["WitnessApp.#frame", extractBody(appSrc, "#frame(): string[]")],
      ["WitnessApp.paint", extractBody(appSrc, "paint(): void")],
      ["renderTokyoFrame", extractBody(tokyoSrc, "export function renderTokyoFrame(")],
      ["gitPanelRows", extractBody(tokyoSrc, "export function gitPanelRows(")],
      ["transcriptLines", extractBody(tokyoSrc, "function transcriptLines(")],
      ["verdictOf", extractBody(tokyoSrc, "export function verdictOf(")],
      ["statusCenter", extractBody(tokyoSrc, "export function statusCenter(")],
    ] as const) {
      assert.doesNotMatch(body, forbidden, `${label} must not spawn/read git or touch fs`);
    }
  });

  it("T2: paint, 25 ticks, resize, and 20 keys never run git (seam count + fake-git log unchanged)", {
    timeout: 60_000,
  }, async () => {
    const dir = mkdtempSync(join(tmpdir(), "madc-d756-t2-"));
    const home = join(dir, "home");
    const cwd = join(dir, "work");
    mkdirSync(home, { recursive: true });
    mkdirSync(cwd, { recursive: true });
    const logPath = join(dir, "git.log");
    const fakeBin = makeFakeGit(
      dir,
      `echo "$*" >> "${logPath}"
if [ "$1" = "rev-parse" ] && [ "$2" = "--is-inside-work-tree" ]; then echo true; exit 0; fi
if [ "$1" = "rev-parse" ] && [ "$2" = "--abbrev-ref" ]; then echo main; exit 0; fi
if [ "$1" = "log" ]; then printf "a1b2c3\\nd4e5f6\\n"; exit 0; fi
if [ "$1" = "rev-list" ]; then echo "1 0"; exit 0; fi
exit 1`,
    );
    const prevPath = process.env.PATH ?? "";
    process.env.PATH = `${fakeBin}${delimiter}${prevPath}`;
    let seamCalls = 0;
    const tty = new VirtualTty(110, 32);
    const app = createApp(tty, {
      io: makeIo(home, cwd),
      home,
      turnIdleMs: 600_000,
      firstPrompt: null,
      banner: makeBanner(home, cwd),
      gitSnapshot: (c) => {
        seamCalls += 1;
        return startGitSnapshot(c);
      },
    });
    try {
      await app.start();
      app.onDoctorFinished(1);
      assert.equal(seamCalls, 1, "startup runs exactly 1 refresh through seam");
      const startupLogLines = readFileSync(logPath, "utf8").trim().split("\n");
      assert.equal(startupLogLines.length, 4, "startup runs 4 git commands in a repo");

      // 50 paint() calls
      for (let i = 0; i < 50; i++) app.paint();
      // resize
      tty.resize(100, 30);
      app.onResize();
      // 20 keys: Ctrl-B, Tab, Esc, letters, Enter on empty input, /new
      const keys: KeyValue[] = [
        "ctrl-b",
        "ctrl-b",
        "tab",
        "esc",
        { char: "a" },
        { char: "b" },
        "backspace",
        "backspace",
        "enter",
        { char: "/" },
        { char: "n" },
        { char: "e" },
        { char: "w" },
        "enter",
        "ctrl-b",
        "tab",
        "esc",
        { char: "x" },
        "backspace",
        "enter",
      ];
      assert.equal(keys.length, 20);
      for (const k of keys) app.onKey(k);
      // 25 real 200 ms tick periods (5.2 s)
      await new Promise((r) => setTimeout(r, 5_200));

      assert.equal(seamCalls, 1, "T2: seam count must stay 1 after paints, ticks, resize and keys");
      const afterLogLines = readFileSync(logPath, "utf8").trim().split("\n");
      assert.equal(
        afterLogLines.length,
        4,
        "T2 / M41: fake-git invocation log must stay at 4 (no bypass on paint/tick/keys)",
      );
    } finally {
      await app.dispose();
      process.env.PATH = prevPath;
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("T3: startup runs 4 git calls in repo, 1 in non-repo, holds first paint, and start() awaits refresh", {
    timeout: 60_000,
  }, async () => {
    const dir = mkdtempSync(join(tmpdir(), "madc-d756-t3-"));
    const prevPath = process.env.PATH ?? "";
    try {
      // (a) Slow repo startup: no frame before refresh settles; start() resolves only after; first frame has snapshot
      const homeA = join(dir, "homeA");
      const cwdA = join(dir, "workA");
      mkdirSync(homeA, { recursive: true });
      mkdirSync(cwdA, { recursive: true });
      const logA = join(dir, "gitA.log");
      const fakeBinA = makeFakeGit(
        dir,
        `echo "$*" >> "${logA}"
sleep 0.08
if [ "$1" = "rev-parse" ] && [ "$2" = "--is-inside-work-tree" ]; then echo true; exit 0; fi
if [ "$1" = "rev-parse" ] && [ "$2" = "--abbrev-ref" ]; then echo feat; exit 0; fi
if [ "$1" = "log" ]; then printf "112233\\n445566\\n"; exit 0; fi
if [ "$1" = "rev-list" ]; then echo "2 3"; exit 0; fi
exit 1`,
      );
      process.env.PATH = `${fakeBinA}${delimiter}${prevPath}`;
      const ttyA = new VirtualTty(110, 32);
      const appA = createApp(ttyA, {
        io: makeIo(homeA, cwdA),
        home: homeA,
        turnIdleMs: 600_000,
        firstPrompt: null,
        banner: makeBanner(homeA, cwdA),
      });
      let startResolved = false;
      const startP = appA.start().then(() => {
        startResolved = true;
      });
      // While refresh is still in flight, paint() must write nothing and start() must stay pending.
      await new Promise((r) => setTimeout(r, 80));
      appA.paint();
      appA.onKey("ctrl-b");
      assert.equal(
        startResolved,
        false,
        "T3 / M42: start() must not resolve before startup refresh settles",
      );
      assert.equal(
        ttyA.chunks.length,
        1,
        "T3 / M7: no frame may be written before startup refresh settles",
      );
      await startP;
      assert.equal(startResolved, true);
      assert.ok(ttyA.chunks.length >= 2, "first paint written once startup refresh settled");
      const firstFrame = stripAnsi(ttyA.chunks[1] ?? "");
      assert.match(firstFrame, /branch\s+feat/, "T3 / M6: first frame must carry startup branch");
      assert.match(firstFrame, /112233/);
      assert.match(firstFrame, /445566/);
      assert.match(firstFrame, /↑2 ↓3/);
      assert.equal(readFileSync(logA, "utf8").trim().split("\n").length, 4);
      await appA.dispose();

      // (b) Non-repo startup: exactly 1 git call (stops after step 1)
      const homeB = join(dir, "homeB");
      const cwdB = join(dir, "workB");
      mkdirSync(homeB, { recursive: true });
      mkdirSync(cwdB, { recursive: true });
      const logB = join(dir, "gitB.log");
      const fakeBinB = makeFakeGit(
        join(dir, "subB"),
        `echo "$*" >> "${logB}"
if [ "$1" = "rev-parse" ] && [ "$2" = "--is-inside-work-tree" ]; then echo false; exit 0; fi
exit 0`,
      );
      process.env.PATH = `${fakeBinB}${delimiter}${prevPath}`;
      const ttyB = new VirtualTty(110, 32);
      const appB = createApp(ttyB, {
        io: makeIo(homeB, cwdB),
        home: homeB,
        turnIdleMs: 600_000,
        firstPrompt: null,
        banner: makeBanner(homeB, cwdB),
      });
      await appB.start();
      assert.equal(
        readFileSync(logB, "utf8").trim().split("\n").length,
        1,
        "T3 / M8: non-repo step 1 must stop without running steps 2-4",
      );
      assert.match(stripAnsi(ttyB.chunks[1] ?? ""), /the folder/);
      await appB.dispose();
    } finally {
      process.env.PATH = prevPath;
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("T3p: madc '<text>' first prompt via runWitnessApp sends turn/start only after startup git exits and never runs git mid-stream", {
    timeout: 60_000,
  }, async () => {
    const dir = mkdtempSync(join(tmpdir(), "madc-d756-t3p-"));
    const home = join(dir, "home");
    const cwd = join(dir, "work");
    mkdirSync(home, { recursive: true });
    mkdirSync(cwd, { recursive: true });
    const eventLog = join(dir, "events.log");
    // Fake git that takes 800 ms per command (pin §6 T3p) and logs start/exit from sh directly
    // (no node -e spawns) so each invocation stays well under the 1,500 ms per-command timer.
    const fakeBin = makeFakeGit(
      dir,
      `printf 'git-start %s\\n' "$1" >> "${eventLog}"
sleep 0.8
printf 'git-exit %s\\n' "$1" >> "${eventLog}"
if [ "$1" = "rev-parse" ] && [ "$2" = "--is-inside-work-tree" ]; then echo false; exit 0; fi
exit 1`,
    );
    // Minimal fake engine that handles provider/list (for launch doctor) and logs turn/start timestamp.
    const catalogData = listCatalog().map((e) => ({
      id: e.id,
      status: e.status,
      wired: e.wired,
      verifiedAt: e.verifiedAt,
      stale: false,
      ...(e.connect === "direct" ? { credentialsPresent: false } : {}),
      ...(e.connect === "vendor-agent" ? { binaryPresent: false } : {}),
    }));
    const engineScript = join(dir, "t3p-engine.mjs");
    writeFileSync(
      engineScript,
      `import { appendFileSync, mkdirSync } from "node:fs";
import { createHash } from "node:crypto";
import { join } from "node:path";
import { createInterface } from "node:readline";
const home = process.env.MADC_HOME;
const evLog = ${JSON.stringify(eventLog)};
const catalogData = ${JSON.stringify(catalogData)};
const tid = "thr_t3p001";
const sfile = join(home, "sessions", tid + ".jsonl");
let seq = 0; let prev = "0".repeat(64);
const sorted = (v) => JSON.stringify(v, (_k, x) => x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.keys(x).sort().map(k => [k, x[k]])) : x);
const app = (type, payload) => {
  const body = { v: 1, seq, ts: 1 + seq, type, threadId: tid, seatId: "madc-default", payload };
  const hash = createHash("sha256").update(prev + "\\n" + sorted(body), "utf8").digest("hex");
  const { payload: p, ...h } = body;
  appendFileSync(sfile, JSON.stringify({ ...h, prevHash: prev, hash, payload: p }) + "\\n");
  prev = hash; seq++;
};
const send = (m) => process.stdout.write(JSON.stringify(m) + "\\n");
const rl = createInterface({ input: process.stdin });
rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.id === undefined) return;
  if (m.method === "initialize") {
    send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  } else if (m.method === "provider/list") {
    send({ id: m.id, result: { data: catalogData } });
  } else if (m.method === "thread/start") {
    mkdirSync(join(home, "sessions"), { recursive: true });
    app("session.open", { cwd: null, backing: "kimi-code", providerId: "kimi-code", pinnedModel: "kimi-coding/kimi-for-coding" });
    send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } });
  } else if (m.method === "turn/start") {
    appendFileSync(evLog, "turn-start " + Date.now() + "\\n");
    const turnId = "turn_t3p1";
    app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    setTimeout(() => {
      const items = [{ id: "m1", kind: "agentMessage", status: "completed", text: "hello" }];
      app("item", { turnId, item: items[0] });
      app("turn.end", { turnId, status: "completed", error: null });
      send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "completed", items, error: null, startedAt: 1, completedAt: 2 } } });
    }, 150);
  }
});
`,
      "utf8",
    );
    const prevPath = process.env.PATH ?? "";
    process.env.PATH = `${fakeBin}${delimiter}${prevPath}`;
    let verdictPaintAt = 0;
    const baseTty = new VirtualTty(110, 32);
    const origWrite = baseTty.write.bind(baseTty);
    baseTty.write = (s: string) => {
      origWrite(s);
      if (verdictPaintAt === 0 && stripAnsi(s).includes("chain VERIFIED")) {
        verdictPaintAt = Date.now();
        appendFileSync(eventLog, "verdict-paint\n");
      }
    };
    let liveApp: WitnessApp | null = null;
    try {
      const exitP = runWitnessApp({
        io: makeIo(home, cwd, {
          engineEntry: engineScript,
          env: {
            TERM: "xterm-256color",
            LANG: "en_US.UTF-8",
            COLORTERM: "truecolor",
            MADC_HOME: home,
          },
        }),
        home,
        turnIdleMs: 600_000,
        firstPrompt: "hello first",
        tty: baseTty,
        onApp: (a) => {
          liveApp = a;
        },
      });
      await until(() => verdictPaintAt > 0, "verdict paint");
      // Wait for turn-end git refresh to complete as well (2 total git-exit lines).
      await until(() => {
        if (!existsSync(eventLog)) return false;
        const lines = readFileSync(eventLog, "utf8").trim().split("\n");
        return lines.filter((l) => l.startsWith("git-exit ")).length >= 2;
      }, "turn-end git refresh");
      assert.ok(liveApp !== null);
      baseTty.key("ctrl-d");
      const code = await exitP;
      assert.equal(code, 0);

      const eventKinds = readFileSync(eventLog, "utf8")
        .trim()
        .split("\n")
        .map((l) => l.split(" ")[0] ?? "");
      const firstGitExitIdx = eventKinds.indexOf("git-exit");
      const turnStartIdx = eventKinds.indexOf("turn-start");
      const verdictPaintIdx = eventKinds.indexOf("verdict-paint");
      const gitStarts = eventKinds.filter((k) => k === "git-start");
      assert.ok(turnStartIdx >= 0, "turn/start logged");
      assert.ok(verdictPaintIdx > turnStartIdx, "verdict painted after turn/start");
      assert.ok(
        firstGitExitIdx >= 0 && firstGitExitIdx < turnStartIdx,
        "T3p / M42 / M43: turn/start only after startup git exits",
      );
      assert.equal(gitStarts.length, 2, "exactly 1 startup + 1 turn-end git refresh");
      const midStreamStarts = eventKinds
        .slice(turnStartIdx, verdictPaintIdx)
        .filter((k) => k === "git-start");
      assert.equal(midStreamStarts.length, 0, "T3p: no git invocation starts mid-stream");

      // (b) L1: Ctrl-D at ~300 ms during a slow startup git refresh skips doctor engine spawn,
      //     skips first prompt / turn/start, and writes no frame after terminal restore.
      const subQ = join(dir, "quit_during_startup");
      const homeQ = join(subQ, "home");
      const cwdQ = join(subQ, "work");
      mkdirSync(homeQ, { recursive: true });
      mkdirSync(cwdQ, { recursive: true });
      const spawnLogQ = join(subQ, "engine.log");
      const slowBinQ = makeFakeGit(
        subQ,
        `sleep 1.2
if [ "$1" = "rev-parse" ] && [ "$2" = "--is-inside-work-tree" ]; then echo false; exit 0; fi
exit 1`,
      );
      const engineScriptQ = join(subQ, "q-engine.mjs");
      writeFileSync(
        engineScriptQ,
        `import { appendFileSync } from "node:fs";
appendFileSync(${JSON.stringify(spawnLogQ)}, "spawn\\n");
process.exit(1);
`,
        "utf8",
      );
      process.env.PATH = `${slowBinQ}${delimiter}${prevPath}`;
      const ttyQ = new VirtualTty(110, 32);
      let quitApp: WitnessApp | null = null;
      const exitPQ = runWitnessApp({
        io: makeIo(homeQ, cwdQ, {
          engineEntry: engineScriptQ,
          env: {
            TERM: "xterm-256color",
            LANG: "en_US.UTF-8",
            COLORTERM: "truecolor",
            MADC_HOME: homeQ,
          },
        }),
        home: homeQ,
        turnIdleMs: 600_000,
        firstPrompt: "should never run",
        tty: ttyQ,
        onApp: (a) => {
          quitApp = a;
        },
      });
      await new Promise((r) => setTimeout(r, 300));
      ttyQ.key("ctrl-d");
      const codeQ = await exitPQ;
      assert.equal(codeQ, 0, "L1: Ctrl-D during startup git refresh exits 0");
      await new Promise((r) => setTimeout(r, 250));
      const rawTtyQ = ttyQ.chunks.join("");
      const restoreIdx = rawTtyQ.lastIndexOf("\u001b[?1049l");
      assert.ok(restoreIdx >= 0, "L1: restore sequence written on quit");
      assert.equal(
        rawTtyQ.slice(restoreIdx + "\u001b[?1049l".length),
        "",
        "L1: start() must not paint after terminal restore when quit arrived during startup git refresh",
      );
      // Even a direct late onFirstPrompt() call after quit must not spawn an engine.
      const appRef = quitApp as WitnessApp | null;
      assert.ok(appRef !== null);
      appRef.onDoctorFinished(1);
      await appRef.onFirstPrompt();
      await new Promise((r) => setTimeout(r, 100));
      assert.equal(
        existsSync(spawnLogQ),
        false,
        "L1: quit during startup git refresh must spawn no doctor engine and send no turn/start",
      );
    } finally {
      process.env.PATH = prevPath;
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("T4: turn-end refresh runs exactly once after verdict paint for every outcome, and zero times on quit during turn", {
    timeout: 60_000,
  }, async () => {
    const dir = mkdtempSync(join(tmpdir(), "madc-d756-t4-"));
    try {
      const outcomes = [
        "completed",
        "failed",
        "interrupted",
        "idle-answered",
        "idle-unanswered",
        "violation-protocol",
        "violation-nonprotocol",
        "engine-gone",
        "engine-gone-past-idle",
        "chain-failed",
        "torn-tail",
        "quit-during-turn",
      ] as const;

      for (const kind of outcomes) {
        const sub = join(dir, kind);
        const home = join(sub, "home");
        const cwd = join(sub, "work");
        mkdirSync(home, { recursive: true });
        mkdirSync(cwd, { recursive: true });

        const engineScript = join(sub, "engine.mjs");
        writeFileSync(
          engineScript,
          `import { appendFileSync, mkdirSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { join } from "node:path";
import { createInterface } from "node:readline";
const home = process.env.MADC_HOME;
const mode = ${JSON.stringify(kind)};
const tid = "thr_t4" + mode.replace(/[^a-z0-9]/g, "");
const sfile = join(home, "sessions", tid + ".jsonl");
let seq = 0; let prev = "0".repeat(64);
const sorted = (v) => JSON.stringify(v, (_k, x) => x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.keys(x).sort().map(k => [k, x[k]])) : x);
const app = (type, payload) => {
  const body = { v: 1, seq, ts: 1 + seq, type, threadId: tid, seatId: "madc-default", payload };
  const hash = createHash("sha256").update(prev + "\\n" + sorted(body), "utf8").digest("hex");
  const { payload: p, ...h } = body;
  appendFileSync(sfile, JSON.stringify({ ...h, prevHash: prev, hash, payload: p }) + "\\n");
  prev = hash; seq++;
};
const send = (m) => process.stdout.write(JSON.stringify(m) + "\\n");
const rl = createInterface({ input: process.stdin });
rl.on("close", () => process.exit(0));
let curTurnId = null;
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.id === undefined) return;
  if (m.method === "initialize") {
    send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  } else if (m.method === "thread/start") {
    mkdirSync(join(home, "sessions"), { recursive: true });
    app("session.open", { cwd: null, backing: "kimi-code", providerId: "kimi-code", pinnedModel: "kimi-coding/kimi-for-coding" });
    send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } });
  } else if (m.method === "turn/start") {
    curTurnId = "turn_1";
    app("turn.start", { turnId: curTurnId, input: [{ type: "text", text: "go" }] });
    if (mode === "quit-during-turn") {
      // Hold turn/start unanswered so ctrl-d closes the engine and #runTurn returns into #send's
      // post-turn quit guard (killing M13 cleanly).
      return;
    }
    send({ id: m.id, result: { turn: { id: curTurnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    if (mode === "completed" || mode === "chain-failed" || mode === "torn-tail") {
      const items = [{ id: "m1", kind: "agentMessage", status: "completed", text: "ok" }];
      app("item", { turnId: curTurnId, item: items[0] });
      app("turn.end", { turnId: curTurnId, status: "completed", error: null });
      if (mode === "chain-failed") appendFileSync(sfile, "{\\"bad\\":true}\\n");
      if (mode === "torn-tail") appendFileSync(sfile, "{\\"partial\\":true");
      send({ method: "turn/completed", params: { turn: { id: curTurnId, threadId: tid, status: "completed", items, error: null, startedAt: 1, completedAt: 2 } } });
    } else if (mode === "failed") {
      const err = { code: -32603, message: "boom" };
      app("turn.end", { turnId: curTurnId, status: "failed", error: err });
      send({ method: "turn/completed", params: { turn: { id: curTurnId, threadId: tid, status: "failed", items: [], error: err, startedAt: 1, completedAt: 2 } } });
    } else if (mode === "interrupted") {
      app("turn.end", { turnId: curTurnId, status: "interrupted", error: null });
      send({ method: "turn/completed", params: { turn: { id: curTurnId, threadId: tid, status: "interrupted", items: [], error: null, startedAt: 1, completedAt: 2 } } });
    } else if (mode === "violation-protocol") {
      send({ method: "turn/completed", params: { turn: { id: "bad", threadId: "wrong", status: "completed", items: [], error: null, startedAt: 1, completedAt: 2 } } });
    } else if (mode === "engine-gone" || mode === "engine-gone-past-idle") {
      setTimeout(() => process.exit(3), 15);
    }
    // idle-answered, idle-unanswered, quit-during-turn stay silent until turn/interrupt or EOF
  } else if (m.method === "turn/interrupt") {
    send({ id: m.id, result: {} });
    if (mode === "idle-answered") {
      app("turn.end", { turnId: curTurnId, status: "interrupted", error: null });
      send({ method: "turn/completed", params: { turn: { id: curTurnId, threadId: tid, status: "interrupted", items: [], error: null, startedAt: 1, completedAt: 2 } } });
    }
  }
});
`,
          "utf8",
        );

        let refreshCalls = 0;
        let sawVerdictBeforeTurnEndRefresh = false;
        let exited = false;
        const tty = new VirtualTty(110, 32);
        const turnIdleMs =
          kind === "idle-answered" || kind === "idle-unanswered"
            ? 80
            : kind === "engine-gone-past-idle"
              ? 400
              : 600_000;
        const io = makeIo(home, cwd, { engineEntry: engineScript });
        if (kind === "violation-nonprotocol") {
          // L3: drive the real non-protocol error catch-all path (app.ts:1408-1411), same as V5(b).
          let reads = 0;
          Object.defineProperty(io, "stdinIsTTY", {
            get() {
              reads += 1;
              if (reads >= 1) throw new Error("unexpected non-protocol error");
              return true;
            },
            enumerable: true,
          });
        }
        const app = createApp(tty, {
          io,
          home,
          turnIdleMs,
          firstPrompt: null,
          banner: makeBanner(home, cwd),
          onExit: () => {
            exited = true;
          },
          gitSnapshot: (): GitSnapshotHandle => {
            refreshCalls += 1;
            if (refreshCalls === 2) {
              const lastPainted = stripAnsi(tty.chunks[tty.chunks.length - 1] ?? "");
              sawVerdictBeforeTurnEndRefresh =
                lastPainted.includes("chain VERIFIED") ||
                lastPainted.includes("error -32603 boom") ||
                lastPainted.includes("▲ interrupted") ||
                lastPainted.includes("timeout: no engine message") ||
                lastPainted.includes("engine exited · turn not recorded as ended") ||
                lastPainted.includes("chain FAILED line") ||
                lastPainted.includes("torn tail at line");
            }
            return {
              promise: Promise.resolve({ kind: "not-repo" }),
              cancel: () => {},
            };
          },
        });
        try {
          await app.start();
          app.onDoctorFinished(1);
          assert.equal(refreshCalls, 1, `T4 (${kind}): 1 startup refresh`);

          sendPrompt(tty, "run");
          if (kind === "quit-during-turn") {
            await until(() => app.phase === "turn", "turn phase");
            await new Promise((r) => setTimeout(r, 30));
            tty.key("ctrl-d");
            await until(() => exited, "quit exit");
            await new Promise((r) => setTimeout(r, 50));
            assert.equal(
              refreshCalls,
              1,
              "T4 / M13: quit during turn must trigger 0 turn-end refreshes",
            );
          } else {
            await until(
              () =>
                app.turns.length === 1 &&
                app.turns[0]?.endTime !== null &&
                app.phase !== "turn" &&
                app.phase !== "verifying",
              `settled phase for ${kind}`,
            );
            await new Promise((r) => setTimeout(r, kind === "engine-gone-past-idle" ? 2_700 : 40));
            assert.equal(
              refreshCalls,
              2,
              `T4 / M11 / M12 (${kind}): expected exactly 1 startup + 1 turn-end refresh`,
            );
            assert.equal(
              sawVerdictBeforeTurnEndRefresh,
              true,
              `T4 / M9 / M10 (${kind}): verdict line must be painted BEFORE turn-end refresh starts`,
            );
            if (kind === "engine-gone-past-idle") {
              // M1: idle timer firing after mid-turn engine-gone must neither trigger a 2nd
              // turn-end refresh nor overwrite the SPEC:294 verdict line with a false timeout.
              const finalFrame = stripAnsi(tty.lastFrame().join("\n"));
              assert.match(
                finalFrame,
                /✗ engine exited · turn not recorded as ended/,
                "T4 (M1): verdict after engine-gone + idle deadline must stay SPEC:294",
              );
              assert.doesNotMatch(
                finalFrame,
                /timeout: no engine message/,
                "T4 (M1): must not draw false idle-timeout line after engine-gone",
              );
              assert.doesNotMatch(
                finalFrame,
                /interrupt not answered/,
                "T4 (M1): must not draw false interrupt-unanswered line after engine-gone",
              );
            }
          }
        } finally {
          await app.dispose();
        }
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("T5: never mid-stream — in-flight turn-end refresh gets SIGKILL before turn/start and cancelled result is dropped", {
    timeout: 60_000,
  }, async () => {
    const dir = mkdtempSync(join(tmpdir(), "madc-d756-t5-"));
    const home = join(dir, "home");
    const cwd = join(dir, "work");
    mkdirSync(home, { recursive: true });
    mkdirSync(cwd, { recursive: true });
    const gitPidFile = join(dir, "git.pid");
    const countFile = join(dir, "git.count");
    const tsLog = join(dir, "ts.log");

    // 1st refresh (startup): fast repo with branch "orig". 2nd refresh (after turn 1): write PID and sleep 10 s.
    const fakeBin = makeFakeGit(
      dir,
      `c=$(cat "${countFile}" 2>/dev/null || echo 0)
c=$((c + 1))
echo "$c" > "${countFile}"
if [ "$c" -le 4 ]; then
  if [ "$1" = "rev-parse" ] && [ "$2" = "--is-inside-work-tree" ]; then echo true; exit 0; fi
  if [ "$1" = "rev-parse" ] && [ "$2" = "--abbrev-ref" ]; then echo orig; exit 0; fi
  if [ "$1" = "log" ]; then echo "aaaaaa"; exit 0; fi
  if [ "$1" = "rev-list" ]; then echo "0 0"; exit 0; fi
fi
if [ "$c" -eq 5 ]; then
  echo "$$" > "${gitPidFile}.tmp" && mv "${gitPidFile}.tmp" "${gitPidFile}"
  node -e 'require("node:fs").appendFileSync(process.argv[1], "git5-start " + Date.now() + "\\n")' "${tsLog}"
  exec sleep 10
fi
if [ "$1" = "rev-parse" ] && [ "$2" = "--is-inside-work-tree" ]; then echo true; exit 0; fi
if [ "$1" = "rev-parse" ] && [ "$2" = "--abbrev-ref" ]; then echo next; exit 0; fi
if [ "$1" = "log" ]; then echo "bbbbbb"; exit 0; fi
if [ "$1" = "rev-list" ]; then echo "1 1"; exit 0; fi`,
    );
    const engineScript = join(dir, "t5-engine.mjs");
    writeFileSync(
      engineScript,
      `import { appendFileSync, existsSync, mkdirSync, readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { join } from "node:path";
import { createInterface } from "node:readline";
const home = process.env.MADC_HOME;
const pidFile = ${JSON.stringify(gitPidFile)};
const tsLog = ${JSON.stringify(tsLog)};
const tid = "thr_t50001";
const sfile = join(home, "sessions", tid + ".jsonl");
let seq = 0; let prev = "0".repeat(64); let tn = 0;
const sorted = (v) => JSON.stringify(v, (_k, x) => x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.keys(x).sort().map(k => [k, x[k]])) : x);
const app = (type, payload) => {
  const body = { v: 1, seq, ts: 1 + seq, type, threadId: tid, seatId: "madc-default", payload };
  const hash = createHash("sha256").update(prev + "\\n" + sorted(body), "utf8").digest("hex");
  const { payload: p, ...h } = body;
  appendFileSync(sfile, JSON.stringify({ ...h, prevHash: prev, hash, payload: p }) + "\\n");
  prev = hash; seq++;
};
const send = (m) => process.stdout.write(JSON.stringify(m) + "\\n");
const rl = createInterface({ input: process.stdin });
rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.id === undefined) return;
  if (m.method === "initialize") {
    send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  } else if (m.method === "thread/start") {
    mkdirSync(join(home, "sessions"), { recursive: true });
    app("session.open", { cwd: null, backing: "kimi-code", providerId: "kimi-code", pinnedModel: "kimi-coding/kimi-for-coding" });
    send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } });
  } else if (m.method === "turn/start") {
    tn++;
    if (tn === 2 && existsSync(pidFile)) {
      const pid = Number(readFileSync(pidFile, "utf8").trim());
      let alive = false;
      try { process.kill(pid, 0); alive = true; } catch {}
      // Allow 5 ms kernel reap after synchronous SIGKILL, record immediate observation too:
      appendFileSync(tsLog, "turn2-start " + Date.now() + " pid=" + pid + " alive=" + alive + "\\n");
    }
    const turnId = "turn_t5_" + tn;
    app("turn.start", { turnId, input: [{ type: "text", text: "go" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    const items = [{ id: "m" + tn, kind: "agentMessage", status: "completed", text: "ok" + tn }];
    app("item", { turnId, item: items[0] });
    app("turn.end", { turnId, status: "completed", error: null });
    setTimeout(() => {
      send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "completed", items, error: null, startedAt: 1, completedAt: 2 } } });
    }, tn === 2 ? 600 : 10);
  }
});
`,
      "utf8",
    );
    const prevPath = process.env.PATH ?? "";
    process.env.PATH = `${fakeBin}${delimiter}${prevPath}`;
    const tty = new VirtualTty(110, 32);
    const app = createApp(tty, {
      io: makeIo(home, cwd, { engineEntry: engineScript }),
      home,
      turnIdleMs: 600_000,
      firstPrompt: null,
      banner: makeBanner(home, cwd),
    });
    try {
      await app.start();
      app.onDoctorFinished(1);
      assert.match(stripAnsi(tty.lastFrame().join("\n")), /branch\s+orig/);

      sendPrompt(tty, "turn one");
      await until(() => existsSync(gitPidFile), "turn-end slow git started");
      const slowPid = Number(readFileSync(gitPidFile, "utf8").trim());
      assert.ok(isPidAlive(slowPid), "slow git child is running before turn 2");

      // Send turn 2 while turn-end refresh is in flight -> cancels synchronously with SIGKILL before turn/start!
      const tSend2 = Date.now();
      sendPrompt(tty, "turn two");
      await until(
        () => !isPidAlive(slowPid),
        "T5 / M14: slow git child killed on turn 2 send",
        400,
      );
      assert.ok(
        Date.now() - tSend2 < 400,
        "T5 / M14: slow git child must be killed immediately on send, not by the 1500 ms timeout",
      );
      assert.match(
        stripAnsi(tty.lastFrame().join("\n")),
        /branch\s+orig/,
        "T5: panel keeps older snapshot while turn 2 runs after cancelling turn-end refresh",
      );
      await until(() => app.turns.length === 2 && app.phase === "idle", "turn 2 completed");
      // Also verify M15 (cancelled/stale result resolved manually via seam is NEVER applied):
      const home2 = join(dir, "home2");
      mkdirSync(home2, { recursive: true });
      const tty2 = new VirtualTty(110, 32);
      let resolvePending: ((s: GitSnapshot | null) => void) | null = null;
      let seamN = 0;
      const app2 = createApp(tty2, {
        io: makeIo(home2, cwd, { engineEntry: engineScript }),
        home: home2,
        turnIdleMs: 600_000,
        firstPrompt: null,
        banner: makeBanner(home2, cwd),
        gitSnapshot: (): GitSnapshotHandle => {
          seamN++;
          if (seamN === 1) {
            return {
              promise: Promise.resolve({
                kind: "repo",
                branch: "keep",
                hashes: ["111111"],
                ahead: 0,
                behind: 0,
              }),
              cancel: () => {},
            };
          }
          return {
            promise: new Promise((r) => {
              resolvePending = r;
            }),
            // Intentionally ignore cancel() to simulate a result arriving after cancel (tests M15!)
            cancel: () => {},
          };
        },
      });
      try {
        await app2.start();
        app2.onDoctorFinished(1);
        sendPrompt(tty2, "first");
        await until(() => seamN === 2 && resolvePending !== null, "second refresh triggered");
        sendPrompt(tty2, "second");
        await until(() => app2.turns.length === 2, "turn 2 sent");
        // Resolve the cancelled turn-1 refresh with a DIFFERENT branch: MUST be dropped!
        (resolvePending as ((s: GitSnapshot | null) => void) | null)?.({
          kind: "repo",
          branch: "bad!",
          hashes: ["999999"],
          ahead: 9,
          behind: 9,
        });
        await new Promise((r) => setTimeout(r, 30));
        const f2 = stripAnsi(tty2.lastFrame().join("\n"));
        assert.match(
          f2,
          /branch\s+keep/,
          "T5 / M15: cancelled result must never overwrite snapshot",
        );
        assert.doesNotMatch(f2, /bad!/);
      } finally {
        await app2.dispose();
      }
    } finally {
      await app.dispose();
      process.env.PATH = prevPath;
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("T6: serialisation and stale drop — never two git children alive at once; only latest generation applies; 1 paint per applied result", {
    timeout: 60_000,
  }, async () => {
    const dir = mkdtempSync(join(tmpdir(), "madc-d756-t6-"));
    const home = join(dir, "home");
    const cwd = join(dir, "work");
    mkdirSync(home, { recursive: true });
    mkdirSync(cwd, { recursive: true });
    const activeDir = join(dir, "active");
    const overlapFile = join(dir, "overlap.txt");
    mkdirSync(activeDir, { recursive: true });
    const fakeBin = makeFakeGit(
      dir,
      `f="${activeDir}/$$"
touch "$f"
live=0
for p in "${activeDir}"/*; do
  [ -e "$p" ] || continue
  pid="$(basename "$p")"
  if kill -0 "$pid" 2>/dev/null; then live=$((live + 1)); fi
done
if [ "$live" -gt 1 ]; then echo "overlap=$live" >> "${overlapFile}"; fi
trap 'rm -f "$f"; exit 0' EXIT INT TERM
sleep 0.08
rm -f "$f"
if [ "$1" = "rev-parse" ] && [ "$2" = "--is-inside-work-tree" ]; then echo true; exit 0; fi
if [ "$1" = "rev-parse" ] && [ "$2" = "--abbrev-ref" ]; then echo main; exit 0; fi
if [ "$1" = "log" ]; then echo "abcdef"; exit 0; fi
if [ "$1" = "rev-list" ]; then echo "0 0"; exit 0; fi`,
    );
    const prevPath = process.env.PATH ?? "";
    process.env.PATH = `${fakeBin}${delimiter}${prevPath}`;
    try {
      // (a) Real fake git: two back-to-back triggers never overlap alive git children (kills M17)
      const ttyA = new VirtualTty(110, 32);
      const appA = createApp(ttyA, {
        io: makeIo(home, cwd),
        home,
        turnIdleMs: 600_000,
        firstPrompt: null,
        banner: makeBanner(home, cwd),
      });
      await appA.start();
      const p1 = appA.triggerGitRefreshForTest();
      await new Promise((r) => setTimeout(r, 20));
      const p2 = appA.triggerGitRefreshForTest();
      await Promise.all([p1, p2]);
      assert.equal(
        existsSync(overlapFile),
        false,
        "T6 / M17: two git children must never be alive at once",
      );
      await appA.dispose();

      // (b) Out-of-order settlement via seam: older generation dropped, only latest applied, 1 paint (kills M16)
      const ttyB = new VirtualTty(110, 32);
      const resolvers: Array<(s: GitSnapshot | null) => void> = [];
      let callIdx = 0;
      const appB = createApp(ttyB, {
        io: makeIo(home, cwd),
        home,
        turnIdleMs: 600_000,
        firstPrompt: null,
        banner: makeBanner(home, cwd),
        gitSnapshot: (): GitSnapshotHandle => {
          callIdx += 1;
          if (callIdx === 1) {
            return { promise: Promise.resolve({ kind: "not-repo" }), cancel: () => {} };
          }
          return {
            promise: new Promise((r) => {
              resolvers.push(r);
            }),
            cancel: () => {},
          };
        },
      });
      await appB.start();
      const paintsBefore = ttyB.chunks.length;
      const r1 = appB.triggerGitRefreshForTest();
      await until(() => resolvers.length === 1, "first handle created");
      const r2 = appB.triggerGitRefreshForTest();
      await until(() => resolvers.length === 2, "second handle created");
      // Resolve newer (gen 2) FIRST, then older (gen 1) AFTER:
      resolvers[1]?.({ kind: "repo", branch: "new!", hashes: ["222222"], ahead: 1, behind: 0 });
      await r2;
      assert.equal(ttyB.chunks.length, paintsBefore + 1, "T6: exactly 1 paint for applied result");
      assert.match(stripAnsi(ttyB.lastFrame().join("\n")), /branch\s+new!/);

      resolvers[0]?.({ kind: "repo", branch: "old!", hashes: ["111111"], ahead: 0, behind: 0 });
      await r1;
      assert.equal(
        ttyB.chunks.length,
        paintsBefore + 1,
        "T6 / M16: stale generation must not paint",
      );
      assert.match(stripAnsi(ttyB.lastFrame().join("\n")), /branch\s+new!/);
      assert.doesNotMatch(stripAnsi(ttyB.lastFrame().join("\n")), /old!/);
      await appB.dispose();
    } finally {
      process.env.PATH = prevPath;
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("T7: timeouts — SIGTERM-ignoring child and grandchild-holding-stdout settle at 1500 ms with SIGKILL, git-timeout, no later step, event loop unblocked", {
    timeout: 60_000,
  }, async () => {
    const dir = mkdtempSync(join(tmpdir(), "madc-d756-t7-"));
    const cwd = join(dir, "work");
    mkdirSync(cwd, { recursive: true });
    const prevPath = process.env.PATH ?? "";
    const orphanPids: number[] = [];
    try {
      // (a) Child ignores SIGTERM and never exits
      const pidFileA = join(dir, "a.pid");
      const logA = join(dir, "a.log");
      const binA = makeFakeGit(
        join(dir, "caseA"),
        `echo "$$" > "${pidFileA}"
echo "$*" >> "${logA}"
trap '' TERM
while true; do sleep 1; done`,
      );
      process.env.PATH = `${binA}${delimiter}${prevPath}`;
      let ticksDuringA = 0;
      const tickerA = setInterval(() => {
        ticksDuringA += 1;
      }, 50);
      const t0A = Date.now();
      const snapA = await readGitSnapshot(cwd);
      const elapsedA = Date.now() - t0A;
      clearInterval(tickerA);
      assert.equal(
        snapA.kind,
        "git-timeout",
        "T7(a) / M67: timed-out command must yield git-timeout",
      );
      assert.ok(elapsedA >= 1450, `T7(a): settled too early (${elapsedA} ms)`);
      assert.ok(elapsedA <= 2500, `T7(a) / M21: settled past 1500+1000 ms bound (${elapsedA} ms)`);
      assert.ok(ticksDuringA >= 5, `T7(a) / M18: event loop was blocked (ticks=${ticksDuringA})`);
      const pidA = Number(readFileSync(pidFileA, "utf8").trim());
      await until(
        () => !isPidAlive(pidA),
        "T7(a) / M20: SIGTERM-ignoring child must be killed by SIGKILL",
        1_000,
      );
      assert.equal(
        readFileSync(logA, "utf8").trim().split("\n").length,
        1,
        "T7(a): no later step runs",
      );

      // (b) Child starts background sleep 30 inheriting stdout and exits immediately (close never fires)
      const gcPidFile = join(dir, "gc.pid");
      const logB = join(dir, "b.log");
      const binB = makeFakeGit(
        join(dir, "caseB"),
        `echo "$*" >> "${logB}"
sleep 30 &
echo "$!" > "${gcPidFile}"
exit 0`,
      );
      process.env.PATH = `${binB}${delimiter}${prevPath}`;
      let ticksDuringB = 0;
      const tickerB = setInterval(() => {
        ticksDuringB += 1;
      }, 50);
      const t0B = Date.now();
      const snapB = await readGitSnapshot(cwd);
      const elapsedB = Date.now() - t0B;
      clearInterval(tickerB);
      if (existsSync(gcPidFile)) orphanPids.push(Number(readFileSync(gcPidFile, "utf8").trim()));
      assert.equal(
        snapB.kind,
        "git-timeout",
        "T7(b) / M19 / M67: open grandchild stdout must settle as git-timeout on own timer",
      );
      assert.ok(elapsedB >= 1450, `T7(b): settled too early (${elapsedB} ms)`);
      assert.ok(elapsedB <= 2500, `T7(b) / M21: settled past 1500+1000 ms bound (${elapsedB} ms)`);
      assert.ok(
        ticksDuringB >= 5,
        `T7(b) / M18: event loop must stay unblocked (ticks=${ticksDuringB})`,
      );
      assert.equal(
        readFileSync(logB, "utf8").trim().split("\n").length,
        1,
        "T7(b): no later step runs",
      );
    } finally {
      for (const pid of orphanPids) {
        try {
          process.kill(pid, "SIGKILL");
        } catch {}
      }
      process.env.PATH = prevPath;
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("T8: mapping table and env stripping — every §4.2 row, GIT_DIR/GIT_CONFIG_* stripped, GIT_TERMINAL_PROMPT=0, stdin EOF, maxBuffer", {
    timeout: 60_000,
  }, async () => {
    const dir = mkdtempSync(join(tmpdir(), "madc-d756-t8-"));
    const prevPath = process.env.PATH ?? "";
    const prevGitDir = process.env.GIT_DIR;
    const prevGitWork = process.env.GIT_WORK_TREE;
    const prevGitCfg = process.env.GIT_CONFIG_COUNT;
    try {
      // 1. Real temp repo + explicit GIT_DIR / GIT_WORK_TREE / GIT_CONFIG_COUNT override on non-repo (M23)
      const realRepo = join(dir, "real-repo");
      const nonRepo = join(dir, "non-repo");
      mkdirSync(realRepo, { recursive: true });
      mkdirSync(nonRepo, { recursive: true });
      const cleanGitEnv = panelGitEnv();
      execFileSync("git", ["init", "-q", "-b", "main"], { cwd: realRepo, env: cleanGitEnv });
      execFileSync("git", ["config", "user.email", "t@example.test"], {
        cwd: realRepo,
        env: cleanGitEnv,
      });
      execFileSync("git", ["config", "user.name", "Test"], { cwd: realRepo, env: cleanGitEnv });
      // Zero commits in real repo
      const zeroCommitSnap = await readGitSnapshot(realRepo);
      assert.equal(zeroCommitSnap.kind, "repo");
      assert.deepEqual(zeroCommitSnap.hashes, []);
      assert.equal(zeroCommitSnap.ahead, null);
      assert.equal(zeroCommitSnap.behind, null);

      // One commit + detached HEAD
      writeFileSync(join(realRepo, "a.txt"), "hi\n", "utf8");
      execFileSync("git", ["add", "a.txt"], { cwd: realRepo, env: cleanGitEnv });
      execFileSync("git", ["commit", "-q", "-m", "init"], { cwd: realRepo, env: cleanGitEnv });
      const oneCommitSnap = await readGitSnapshot(realRepo);
      assert.equal(oneCommitSnap.kind, "repo");
      assert.equal(oneCommitSnap.branch, "main");
      assert.equal(oneCommitSnap.hashes.length, 1);
      assert.equal(oneCommitSnap.ahead, null);
      assert.equal(oneCommitSnap.behind, null);

      const headSha = execFileSync("git", ["rev-parse", "HEAD"], {
        cwd: realRepo,
        encoding: "utf8",
        env: cleanGitEnv,
      }).trim();
      execFileSync("git", ["checkout", "-q", "--detach", headSha], {
        cwd: realRepo,
        env: cleanGitEnv,
      });
      const detachedSnap = await readGitSnapshot(realRepo);
      assert.equal(detachedSnap.kind, "repo");
      assert.equal(detachedSnap.branch, "HEAD");

      // Override stripping test (M23): set GIT_DIR & GIT_WORK_TREE to realRepo, run on nonRepo -> not-repo!
      process.env.GIT_DIR = join(realRepo, ".git");
      process.env.GIT_WORK_TREE = realRepo;
      process.env.GIT_CONFIG_COUNT = "1";
      const overrideSnap = await readGitSnapshot(nonRepo);
      assert.equal(
        overrideSnap.kind,
        "not-repo",
        "T8 / M23: inherited GIT_DIR/GIT_WORK_TREE/GIT_CONFIG_* must be stripped",
      );

      // 2. git missing from PATH -> git-missing (M68)
      process.env.PATH = pathWithoutGit(dir);
      const missingSnap = await readGitSnapshot(nonRepo);
      assert.equal(
        missingSnap.kind,
        "git-missing",
        "T8 / M68: spawn ENOENT must map to git-missing",
      );

      // 3. Step 1 non-"true" non-empty output -> not-repo (M22)
      const binNonTrue = makeFakeGit(join(dir, "nontrue"), `echo "maybe"; exit 0`);
      process.env.PATH = `${binNonTrue}${delimiter}${prevPath}`;
      assert.equal(
        (await readGitSnapshot(nonRepo)).kind,
        "not-repo",
        "T8 / M22: only exact trimmed 'true' means repo",
      );

      // 4. Env & stdin check (M23, M45, M46) + malformed rev-list (M24) + step 2 failure -> branch ""
      const envLog = join(dir, "env.log");
      const binEnv = makeFakeGit(
        join(dir, "envcheck"),
        `if [ "$1" = "rev-parse" ] && [ "$2" = "--is-inside-work-tree" ]; then
  stdin_state="eof"
  if read -r _line; then stdin_state="data"; fi
  printf "PROMPT=%s\\nGIT_DIR=%s\\nGIT_CONFIG_COUNT=%s\\nSTDIN=%s\\n" "$GIT_TERMINAL_PROMPT" "$GIT_DIR" "$GIT_CONFIG_COUNT" "$stdin_state" > "${envLog}"
  echo true; exit 0
fi
if [ "$1" = "rev-parse" ] && [ "$2" = "--abbrev-ref" ]; then exit 1; fi
if [ "$1" = "log" ]; then printf "  abc123 \\n\\n def456 \\n ghi789 \\n"; exit 0; fi
if [ "$1" = "rev-list" ]; then echo "1 bad"; exit 0; fi`,
      );
      process.env.PATH = `${binEnv}${delimiter}${prevPath}`;
      const envSnap = await readGitSnapshot(nonRepo);
      assert.equal(envSnap.kind, "repo");
      assert.equal(envSnap.branch, "", "step 2 error -> empty branch");
      assert.deepEqual(envSnap.hashes, ["abc123", "def456"]);
      assert.equal(envSnap.ahead, null, "T8 / M24: malformed rev-list keeps ahead null");
      assert.equal(envSnap.behind, null, "T8 / M24: malformed rev-list keeps behind null");
      const envText = readFileSync(envLog, "utf8");
      assert.match(envText, /^PROMPT=0$/m, "T8 / M45: GIT_TERMINAL_PROMPT=0 required");
      assert.match(envText, /^GIT_DIR=$/m, "T8 / M23: GIT_DIR must be stripped");
      assert.match(envText, /^GIT_CONFIG_COUNT=$/m, "T8 / M23: GIT_CONFIG_* must be stripped");
      assert.match(envText, /^STDIN=eof$/m, "T8 / M46: stdin must be ignored (EOF)");

      // 5. Timeout at step 3 -> git-timeout and step 4 never runs
      const logS3 = join(dir, "s3.log");
      const binS3 = makeFakeGit(
        join(dir, "step3to"),
        `echo "$*" >> "${logS3}"
if [ "$1" = "rev-parse" ] && [ "$2" = "--is-inside-work-tree" ]; then echo true; exit 0; fi
if [ "$1" = "rev-parse" ] && [ "$2" = "--abbrev-ref" ]; then echo main; exit 0; fi
if [ "$1" = "log" ]; then exec sleep 10; fi
if [ "$1" = "rev-list" ]; then echo "1 1"; exit 0; fi`,
      );
      process.env.PATH = `${binS3}${delimiter}${prevPath}`;
      const s3Snap = await readGitSnapshot(nonRepo, { timeoutMs: 250 });
      assert.equal(s3Snap.kind, "git-timeout");
      assert.equal(
        readFileSync(logS3, "utf8").trim().split("\n").length,
        3,
        "step 4 must not run after step 3 timeout",
      );

      // 6. Output over maxBuffer (1 MiB) -> command settled as error/null, NOT git-timeout and NOT parsed (M47, M69)
      const binBuf = makeFakeGit(
        join(dir, "maxbuf"),
        `if [ "$1" = "rev-parse" ] && [ "$2" = "--is-inside-work-tree" ]; then echo true; exit 0; fi
if [ "$1" = "rev-parse" ] && [ "$2" = "--abbrev-ref" ]; then echo main; exit 0; fi
if [ "$1" = "log" ]; then node -e 'process.stdout.write("abc123\\n" + "x".repeat(1024*1024 + 64))'; exit 0; fi
if [ "$1" = "rev-list" ]; then echo "2 1"; exit 0; fi`,
      );
      process.env.PATH = `${binBuf}${delimiter}${prevPath}`;
      const bufSnap = await readGitSnapshot(nonRepo);
      assert.equal(
        bufSnap.kind,
        "repo",
        "T8 / M69: maxBuffer overflow must NOT map to git-timeout",
      );
      assert.deepEqual(
        bufSnap.hashes,
        [],
        "T8 / M47: over-maxBuffer output must settle as null, never parsed",
      );
      if (process.versions.bun === undefined) {
        // Bun 1.3.11 drops the next child's stdout after an over-cap SIGKILL; Node asserts step 4 too.
        assert.equal(bufSnap.ahead, 2);
        assert.equal(bufSnap.behind, 1);
      }
    } finally {
      process.env.PATH = prevPath;
      if (prevGitDir === undefined) delete process.env.GIT_DIR;
      else process.env.GIT_DIR = prevGitDir;
      if (prevGitWork === undefined) delete process.env.GIT_WORK_TREE;
      else process.env.GIT_WORK_TREE = prevGitWork;
      if (prevGitCfg === undefined) delete process.env.GIT_CONFIG_COUNT;
      else process.env.GIT_CONFIG_COUNT = prevGitCfg;
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("T9: quit (Ctrl-D, SIGINT, SIGTERM) and dispose() kill in-flight git child; git failures never touch sessionCodes or stdio", {
    timeout: 60_000,
  }, async () => {
    const dir = mkdtempSync(join(tmpdir(), "madc-d756-t9-"));
    const prevPath = process.env.PATH ?? "";
    try {
      const quitModes = ["ctrl-d", "sigint", "sigterm", "dispose"] as const;
      for (const mode of quitModes) {
        const sub = join(dir, mode);
        const home = join(sub, "home");
        const cwd = join(sub, "work");
        mkdirSync(home, { recursive: true });
        mkdirSync(cwd, { recursive: true });
        const pidFile = join(sub, "git.pid");
        const bin = makeFakeGit(
          sub,
          `echo "$$" > "${pidFile}.tmp" && mv "${pidFile}.tmp" "${pidFile}"
exec sleep 20`,
        );
        process.env.PATH = `${bin}${delimiter}${prevPath}`;
        let exitCode: number | null = null;
        const stdout = new RecordingOut();
        const stderr = new RecordingOut();
        const tty = new VirtualTty(110, 32);
        const app = createApp(tty, {
          io: makeIo(home, cwd, { stdout, stderr }),
          home,
          turnIdleMs: 600_000,
          firstPrompt: null,
          banner: makeBanner(home, cwd),
          onExit: (c) => {
            exitCode = c;
          },
        });
        const startP = app.start();
        await until(
          () => existsSync(pidFile) && Number(readFileSync(pidFile, "utf8").trim()) > 0,
          `git child spawned for ${mode}`,
        );
        const gitPid = Number(readFileSync(pidFile, "utf8").trim());
        assert.ok(gitPid > 0 && isPidAlive(gitPid));

        const tQuit = Date.now();
        if (mode === "ctrl-d") tty.key("ctrl-d");
        else if (mode === "sigint") app.onSigint();
        else if (mode === "sigterm") app.onSigterm();
        else await app.dispose();

        await until(
          () => !isPidAlive(gitPid),
          `T9 / M25 / M48 (${mode}): git child must be killed immediately on teardown`,
          600,
        );
        assert.ok(
          Date.now() - tQuit < 800,
          `T9 / M25 / M48 (${mode}): git child must be killed by quit/dispose, not the 1500 ms timeout`,
        );
        await startP;
        if (mode !== "dispose") {
          await until(() => exitCode !== null, `exit for ${mode}`);
          const expected = mode === "ctrl-d" ? 0 : mode === "sigint" ? 130 : 143;
          assert.equal(exitCode, expected);
        }
        assert.equal(
          app.sessionCodes.length,
          0,
          `T9 (${mode}): git activity never adds sessionCodes`,
        );
        assert.equal(stdout.text(), "", `T9 (${mode}): git writes nothing to stdout`);
        await app.dispose();
      }

      // Git missing & timeout never add sessionCodes or write stdout/stderr (M26)
      const subFail = join(dir, "gitfail");
      const homeF = join(subFail, "home");
      const cwdF = join(subFail, "work");
      mkdirSync(homeF, { recursive: true });
      mkdirSync(cwdF, { recursive: true });
      process.env.PATH = pathWithoutGit(subFail);
      const outF = new RecordingOut();
      const errF = new RecordingOut();
      const ttyF = new VirtualTty(110, 32);
      const appF = createApp(ttyF, {
        io: makeIo(homeF, cwdF, { stdout: outF, stderr: errF }),
        home: homeF,
        turnIdleMs: 600_000,
        firstPrompt: null,
        banner: makeBanner(homeF, cwdF),
      });
      await appF.start();
      assert.equal(appF.sessionCodes.length, 0, "T9 / M26: git-missing must not add sessionCodes");
      assert.equal(outF.text(), "");
      assert.equal(errF.text(), "");
      await appF.dispose();
    } finally {
      process.env.PATH = prevPath;
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("T10: turn-end refresh failure/timeout shows failure instead of keeping last good snapshot; cancel keeps previous snapshot", {
    timeout: 60_000,
  }, async () => {
    const dir = mkdtempSync(join(tmpdir(), "madc-d756-t10-"));
    const home = join(dir, "home");
    const cwd = join(dir, "work");
    mkdirSync(home, { recursive: true });
    mkdirSync(cwd, { recursive: true });
    const modeFile = join(dir, "git.mode");
    writeFileSync(modeFile, "repo", "utf8");
    const fakeBin = makeFakeGit(
      dir,
      `mode=$(cat "${modeFile}")
if [ "$mode" = "timeout" ]; then exec sleep 10; fi
if [ "$1" = "rev-parse" ] && [ "$2" = "--is-inside-work-tree" ]; then echo true; exit 0; fi
if [ "$1" = "rev-parse" ] && [ "$2" = "--abbrev-ref" ]; then echo main; exit 0; fi
if [ "$1" = "log" ]; then printf "a1b2c3\\nd4e5f6\\n"; exit 0; fi
if [ "$1" = "rev-list" ]; then echo "1 0"; exit 0; fi`,
    );
    const prevPath = process.env.PATH ?? "";
    process.env.PATH = `${fakeBin}${delimiter}${prevPath}`;
    const tty = new VirtualTty(110, 32);
    const app = createApp(tty, {
      io: makeIo(home, cwd),
      home,
      turnIdleMs: 600_000,
      firstPrompt: null,
      banner: makeBanner(home, cwd),
    });
    try {
      await app.start();
      const startFrame = stripAnsi(tty.lastFrame().join("\n"));
      assert.match(startFrame, /branch\s+main/);
      assert.match(startFrame, /a1b2c3/);

      // (a) Turn-end refresh times out -> shows git timed / out, no branch or startup hash (kills M70)
      writeFileSync(modeFile, "timeout", "utf8");
      await app.triggerGitRefreshForTest();
      const timeoutFrame = stripAnsi(tty.lastFrame().join("\n"));
      assert.match(timeoutFrame, /git timed/);
      assert.match(timeoutFrame, /out/);
      assert.doesNotMatch(
        timeoutFrame,
        /branch\s+main/,
        "T10(a) / M70: timeout must not keep old branch",
      );
      assert.doesNotMatch(timeoutFrame, /a1b2c3/, "T10(a) / M70: timeout must not keep old hash");

      // (c) Restore repo -> repo panel returns
      writeFileSync(modeFile, "repo", "utf8");
      await app.triggerGitRefreshForTest();
      assert.match(stripAnsi(tty.lastFrame().join("\n")), /branch\s+main/);

      // (b) git removed from PATH -> git not / available, no branch or hash (kills M70)
      process.env.PATH = pathWithoutGit(dir);
      await app.triggerGitRefreshForTest();
      const missingFrame = stripAnsi(tty.lastFrame().join("\n"));
      assert.match(missingFrame, /git not/);
      assert.match(missingFrame, /available/);
      assert.doesNotMatch(
        missingFrame,
        /branch\s+main/,
        "T10(b) / M70: missing git must not keep old branch",
      );
      assert.doesNotMatch(
        missingFrame,
        /a1b2c3/,
        "T10(b) / M70: missing git must not keep old hash",
      );

      // Restore repo, then cancel an in-flight turn-end refresh -> keeps previous snapshot (kills M71)
      process.env.PATH = `${fakeBin}${delimiter}${prevPath}`;
      await app.triggerGitRefreshForTest();
      assert.match(stripAnsi(tty.lastFrame().join("\n")), /branch\s+main/);

      writeFileSync(modeFile, "timeout", "utf8");
      const pSlow = app.triggerGitRefreshForTest();
      await new Promise((r) => setTimeout(r, 30));
      // Cancelling via dispose/new trigger or new turn: trigger a fast cancel by starting a new turn via app.onDoctorFinished + send:
      process.env.MADC_TEST_APP_TURNS = JSON.stringify([{ kind: "hold" }]);
      app.onDoctorFinished(1);
      sendPrompt(tty, "cancel it");
      await pSlow;
      const afterCancel = stripAnsi(tty.lastFrame().join("\n"));
      assert.match(
        afterCancel,
        /branch\s+main/,
        "T10 / M71: cancelled refresh must keep previous snapshot",
      );
      assert.doesNotMatch(afterCancel, /git timed/);
      assert.doesNotMatch(afterCancel, /git not/);
    } finally {
      await app.dispose();
      process.env.PATH = prevPath;
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("T11: gitPanelRows exact words, placement, role dim, and ASCII parity for git-missing and git-timeout (I-6, I-11)", () => {
    for (const ascii of [false, true]) {
      const g = glyphsFor(ascii);
      const notRepo = gitPanelRows({ kind: "not-repo" }, g);
      const missing = gitPanelRows({ kind: "git-missing" }, g);
      const timedOut = gitPanelRows({ kind: "git-timeout" }, g);

      assert.equal(missing.length, 7);
      assert.equal(timedOut.length, 7);
      // Top and bottom borders match not-repo exactly.
      assert.deepEqual(missing[0], notRepo[0]);
      assert.deepEqual(missing[6], notRepo[6]);
      assert.deepEqual(timedOut[0], notRepo[0]);
      assert.deepEqual(timedOut[6], notRepo[6]);

      const contentOf = (rows: ReturnType<typeof gitPanelRows>) =>
        rows.slice(1, 6).map((parts) => {
          const line = parts.map((p) => p.text).join("");
          return line.slice(2, line.length - 2).trimEnd();
        });
      const rolesOf = (rows: ReturnType<typeof gitPanelRows>) =>
        rows
          .slice(1, 6)
          .flatMap((parts) =>
            parts
              .filter((p) => p.text.trim() !== "" && p.text.trim() !== g.boxVertical)
              .map((p) => p.role),
          );

      assert.deepEqual(
        contentOf(missing),
        ["git not", "available", "", "", ""],
        "T11 / M72 / M74: exact git-missing rows",
      );
      assert.deepEqual(
        contentOf(timedOut),
        ["git timed", "out", "", "", ""],
        "T11 / M72 / M74: exact git-timeout rows",
      );
      assert.ok(
        rolesOf(missing).length >= 2 && rolesOf(missing).every((r) => r === "dim"),
        "T11 / M73: git-missing role must be dim",
      );
      assert.ok(
        rolesOf(timedOut).length >= 2 && rolesOf(timedOut).every((r) => r === "dim"),
        "T11 / M73: git-timeout role must be dim",
      );
    }
    // ASCII content rows equal UTF-8 content rows byte-for-byte.
    for (const kind of ["git-missing", "git-timeout"] as const) {
      const u = gitPanelRows({ kind }, glyphsFor(false))
        .slice(1, 6)
        .map((r) =>
          r
            .map((p) => p.text)
            .join("")
            .slice(2, -2),
        );
      const a = gitPanelRows({ kind }, glyphsFor(true))
        .slice(1, 6)
        .map((r) =>
          r
            .map((p) => p.text)
            .join("")
            .slice(2, -2),
        );
      assert.deepEqual(a, u);
    }
  });
});
