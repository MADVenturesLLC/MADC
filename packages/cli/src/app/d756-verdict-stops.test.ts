/**
 * D-756 verdict words, statusCenter, -p verdict table, seat error, D-760 violation stop,
 * D-763 answered idle-timeout stop, and D-761 -p torn-tail line: V1–V7
 * (PIN-madc-M0-omarchy-D756-git-snapshot-verdict-words.md §3, §4.6, §4.8, §6).
 *
 * Kills mutations M27–M40, M49–M66, M75–M98.
 */
import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Readable } from "node:stream";
import { describe, it } from "node:test";
import { EXIT } from "../exit-codes.ts";
import type { CliIO } from "../io.ts";
import { oneShotVerdictLine, runOneShot } from "../oneshot.ts";
import { RecordingOut, VirtualTty } from "../testing/virtual-tty.ts";
import { type AppOptions, type KeyValue, WitnessApp } from "./app.ts";
import type { BannerData } from "./frames.ts";
import type { TurnRecord } from "./state.ts";
import { glyphsFor, Style } from "./style.ts";
import { type StatusInput, statusCenter, verdictOf } from "./tokyo.ts";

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
  // biome-ignore lint/suspicious/noControlCharactersInRegex: stripping ANSI escape sequences for assertions
  return s.replace(/\u001b\[[0-9;?]*[A-Za-z]/g, "");
}

function stripStatusClear(s: string): string {
  const parts = s.split("\r\u001b[K");
  return parts[parts.length - 1] ?? s;
}

function makeTurn(over: Partial<TurnRecord> & Pick<TurnRecord, "status">): TurnRecord {
  return {
    turnId: "t1",
    realTurnId: "turn_1",
    userText: "hello",
    items: [],
    exitCode: 0,
    inAppInterrupted: false,
    seqStart: null,
    seqEnd: null,
    verify: null,
    unverified: null,
    revoked: false,
    stopCause: null,
    startTime: 0,
    endTime: 1000,
    ...over,
  };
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

function makeIo(home: string, engineEntry: string, over: Partial<CliIO> = {}): CliIO {
  return {
    stdout: new RecordingOut(),
    stderr: new RecordingOut(),
    stdin: Readable.from([]),
    env: { TERM: "xterm-256color", LANG: "en_US.UTF-8", COLORTERM: "truecolor" },
    stdoutIsTTY: true,
    stderrIsTTY: true,
    stdinIsTTY: true,
    columns: 110,
    rows: 32,
    cwd: home,
    engineEntry,
    ...over,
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

/** Shared helper: write a scripted fake engine `.mjs` with configurable behavior. */
function writeScriptedEngine(filePath: string, bodyJs: string): void {
  writeFileSync(
    filePath,
    `import { appendFileSync, mkdirSync, renameSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { join } from "node:path";
import { createInterface } from "node:readline";
const home = process.env.MADC_HOME;
const tid = process.env.MADC_TEST_TID || ("thr_eng" + String(process.pid).padStart(6, "0"));
const sfile = join(home, "sessions", tid + ".jsonl");
const markReady = () => {
  const rf = process.env.MADC_TEST_READY_FILE;
  if (rf) {
    writeFileSync(rf + ".tmp", "ready");
    renameSync(rf + ".tmp", rf);
  }
};
const writePidAtomic = (p) => {
  writeFileSync(p + ".tmp", String(process.pid));
  renameSync(p + ".tmp", p);
};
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
const initSession = () => {
  mkdirSync(join(home, "sessions"), { recursive: true });
  if (seq === 0) {
    app("session.open", { cwd: null, backing: "kimi-code", providerId: "kimi-code", pinnedModel: "kimi-coding/kimi-for-coding" });
  }
};
const rl = createInterface({ input: process.stdin });
${bodyJs}
`,
    "utf8",
  );
}

describe("D-756 verdict words & stops (V1–V7)", () => {
  it("V1: verdictOf exact string and role for every §3.1 row in UTF-8 and ASCII, plus real E5/9a/10 integration", {
    timeout: 60_000,
  }, async () => {
    const verifyOk = { kind: "verified" as const, seq: 4, headHash: "a1b2c3d4e5f69999" };
    const verifyTorn = {
      kind: "failed" as const,
      line: 3,
      reason: "truncated",
      failureKind: "torn-tail" as const,
    };
    const verifyIntegrity = {
      kind: "failed" as const,
      line: 4,
      reason: "hash mismatch",
      failureKind: "integrity" as const,
    };
    const verifyDeadline = { kind: "interrupted" as const };

    for (const ascii of [false, true]) {
      const g = glyphsFor(ascii);
      const nonRow1Results: Array<{ label: string; text: string }> = [];
      const check = (
        label: string,
        turn: TurnRecord,
        verifying: boolean,
        expected: { text: string; role: "ok" | "err" | "warn" } | null,
        isRow1 = false,
      ) => {
        const got = verdictOf(turn, g, verifying);
        assert.deepEqual(got, expected, `V1 (ascii=${ascii}) ${label}`);
        if (!isRow1 && got !== null) nonRow1Results.push({ label, text: got.text });
      };

      // Row 1: revoked (kept exception: bare chain FAILED when unverified is null)
      check(
        "row 1 revoked (kept bare chain FAILED)",
        makeTurn({ status: "completed", revoked: true, unverified: null }),
        false,
        { text: `${g.cross} chain FAILED`, role: "err" },
        true,
      );
      check(
        "row 1 revoked (stored reason)",
        makeTurn({ status: "completed", revoked: true, unverified: "chain FAILED line 2: bad" }),
        false,
        { text: `${g.cross} chain FAILED line 2: bad`, role: "err" },
        true,
      );

      // Row 2: running and not ended
      check("row 2 running", makeTurn({ status: "running", endTime: null }), false, null);

      // Row E1: stopCause + torn-tail stays warn (M50)
      check(
        "row E1 violation + torn tail",
        makeTurn({
          status: "running",
          stopCause: { kind: "violation", message: "protocol violation: bad" },
          verify: verifyTorn,
          unverified: "torn tail at line 3: crash residue, not tamper",
        }),
        false,
        { text: `${g.warn} torn tail at line 3: crash residue, not tamper`, role: "warn" },
      );

      // Row E2: stopCause + integrity failed
      check(
        "row E2 violation + integrity fail",
        makeTurn({
          status: "running",
          stopCause: { kind: "violation", message: "protocol violation: bad" },
          verify: verifyIntegrity,
        }),
        false,
        { text: `${g.cross} chain FAILED line 4: hash mismatch`, role: "err" },
      );

      // Row E3: idle-timeout (both answered with status=interrupted + unverified=interrupted AND unanswered) (M30, M52)
      check(
        "row E3 answered idle-timeout",
        makeTurn({
          status: "interrupted",
          inAppInterrupted: true,
          unverified: "interrupted",
          verify: verifyOk,
          stopCause: { kind: "idle-timeout", ms: 5000 },
        }),
        false,
        { text: `${g.cross} timeout: no engine message for 5000 ms`, role: "err" },
      );
      check(
        "row E3 unanswered idle-timeout",
        makeTurn({
          status: "unknown",
          unverified: "interrupt not answered in 2 s · engine stopped",
          stopCause: { kind: "idle-timeout", ms: 5000 },
        }),
        false,
        { text: `${g.cross} timeout: no engine message for 5000 ms`, role: "err" },
      );

      // Row E4: interrupt-unanswered
      check(
        "row E4 interrupt-unanswered",
        makeTurn({
          status: "unknown",
          unverified: "interrupt not answered in 2 s · engine stopped",
          stopCause: { kind: "interrupt-unanswered" },
        }),
        false,
        { text: `${g.cross} interrupt not answered in 2 s · engine stopped`, role: "err" },
      );

      // Row E5: violation after chain recorded turn end (I-9, D-762, D-766; kills M49, M75, M76, M89, M90, M91)
      check(
        "row E5 prefixed real cause (app:1063)",
        makeTurn({
          status: "running",
          verify: verifyOk,
          unverified: null,
          stopCause: {
            kind: "violation",
            message: "protocol violation: non-JSON line on engine stdout",
          },
        }),
        false,
        {
          text: `${g.cross} protocol violation after the turn ended: non-JSON line on engine stdout`,
          role: "err",
        },
      );
      check(
        "row E5 unprefixed cause (client.ts:183)",
        makeTurn({
          status: "running",
          verify: verifyOk,
          unverified: null,
          stopCause: { kind: "violation", message: "malformed error response" },
        }),
        false,
        {
          text: `${g.cross} protocol violation after the turn ended: malformed error response`,
          role: "err",
        },
      );
      check(
        "row E5 double prefix strips once only (M90)",
        makeTurn({
          status: "running",
          verify: verifyOk,
          unverified: null,
          stopCause: { kind: "violation", message: "protocol violation: protocol violation: x" },
        }),
        false,
        {
          text: `${g.cross} protocol violation after the turn ended: protocol violation: x`,
          role: "err",
        },
      );
      check(
        "row E5 inner prefix untouched (M91)",
        makeTurn({
          status: "running",
          verify: verifyOk,
          unverified: null,
          stopCause: { kind: "violation", message: "x protocol violation: y" },
        }),
        false,
        {
          text: `${g.cross} protocol violation after the turn ended: x protocol violation: y`,
          role: "err",
        },
      );
      check(
        "row E5 case-sensitive prefix untouched (L5)",
        makeTurn({
          status: "running",
          verify: verifyOk,
          unverified: null,
          stopCause: { kind: "violation", message: "Protocol violation: x" },
        }),
        false,
        {
          text: `${g.cross} protocol violation after the turn ended: Protocol violation: x`,
          role: "err",
        },
      );
      check(
        "row E5 C0 control sanitised (M76)",
        makeTurn({
          status: "running",
          verify: verifyOk,
          unverified: null,
          stopCause: { kind: "violation", message: "protocol violation: bad\u0007bell" },
        }),
        false,
        {
          text: `${g.cross} protocol violation after the turn ended: bad\uFFFDbell`,
          role: "err",
        },
      );

      // Row E6: violation without turn end recorded on chain
      check(
        "row E6 violation not recorded on chain",
        makeTurn({
          status: "running",
          verify: verifyOk,
          unverified: "the chain's last turn.end does not name this turn",
          stopCause: { kind: "violation", message: "protocol violation: bad" },
        }),
        false,
        { text: `${g.cross} engine exited · turn not recorded as ended`, role: "err" },
      );

      // Row 3: unknown / engine gone (Iris I-4: exact SPEC:294, NOT stored cause; kills M51)
      check(
        "row 3 engine gone ignores stored cause",
        makeTurn({ status: "unknown", unverified: "engine exited (code 1)" }),
        false,
        { text: `${g.cross} engine exited · turn not recorded as ended`, role: "err" },
      );

      // Row 4: torn tail
      check("row 4 torn tail", makeTurn({ status: "completed", verify: verifyTorn }), false, {
        text: `${g.warn} torn tail at line 3: crash residue, not tamper`,
        role: "warn",
      });

      // Row 5: integrity failed
      check(
        "row 5 integrity failed",
        makeTurn({ status: "completed", verify: verifyIntegrity }),
        false,
        { text: `${g.cross} chain FAILED line 4: hash mismatch`, role: "err" },
      );

      // Row 6: failed with error item (with and without code)
      check(
        "row 6 failed with code",
        makeTurn({
          status: "failed",
          items: [{ id: "e1", kind: "error", status: "completed", code: -32603, message: "boom" }],
        }),
        false,
        { text: `${g.cross} error -32603 boom`, role: "err" },
      );
      check(
        "row 6 failed without code",
        makeTurn({
          status: "failed",
          items: [{ id: "e1", kind: "error", status: "completed", message: "boom" }],
        }),
        false,
        { text: `${g.cross} error boom`, role: "err" },
      );

      // Row 7: failed with NO error item (Iris I-1; kills M27)
      check(
        "row 7 failed no error item",
        makeTurn({ status: "failed", items: [], verify: verifyOk }),
        false,
        { text: `${g.cross} error`, role: "err" },
      );

      // Row 8: verifying
      check("row 8 verifying", makeTurn({ status: "completed", verify: null }), true, {
        text: `${g.warn} seq ? · UNVERIFIED yet`,
        role: "warn",
      });

      // Row 9a: answered interrupt + verify deadline (Iris I-3; kills M77, M78, M79)
      check(
        "row 9a interrupted + verify deadline",
        makeTurn({
          status: "interrupted",
          verify: verifyDeadline,
          unverified: "verify interrupted",
        }),
        false,
        {
          text: `${g.warn} interrupted · UNVERIFIED: verify did not finish in 30000 ms`,
          role: "warn",
        },
      );

      // Row 9: answered interrupt with passing verify (D-503; kills M28, M29)
      check(
        "row 9 interrupted with passing verify",
        makeTurn({ status: "interrupted", verify: verifyOk, unverified: "interrupted" }),
        false,
        { text: `${g.warn} interrupted`, role: "warn" },
      );

      // Row 10: completed turn whose verify hit 30000 ms bound (I-7 / SPEC:292; kills M92)
      check(
        "row 10 verify deadline",
        makeTurn({ status: "completed", verify: verifyDeadline, unverified: "verify interrupted" }),
        false,
        { text: `${g.warn} UNVERIFIED: verify did not finish in 30000 ms`, role: "warn" },
      );

      // Row 11: verified clean completed
      check(
        "row 11 verified",
        makeTurn({ status: "completed", verify: verifyOk, unverified: null }),
        false,
        { text: `${g.check} seq 4 · head a1b2c3d4e5f6 · chain VERIFIED`, role: "ok" },
      );

      // Row 12: verified with unverified reason
      check(
        "row 12 verified unverified",
        makeTurn({ status: "completed", verify: verifyOk, unverified: "late end" }),
        false,
        { text: `${g.warn} seq 4 · head a1b2c3d4e5f6 · UNVERIFIED: late end`, role: "warn" },
      );

      // Row 13: otherwise
      check("row 13 otherwise", makeTurn({ status: "completed", verify: null }), false, null);

      // Pin §6 V1 invariant: no row other than row 1 draws `chain FAILED` without ` line `.
      for (const r of nonRow1Results) {
        if (r.text.includes("chain FAILED")) {
          assert.ok(
            r.text.includes(" line "),
            `V1: non-row-1 verdict '${r.label}' must not draw bare chain FAILED: ${r.text}`,
          );
        }
      }
    }

    // Integration checks for V1: row 9a + row 10 receipt reason ("verify interrupted" kept, kills M93)
    const dir = mkdtempSync(join(tmpdir(), "madc-d756-v1-"));
    try {
      const home = join(dir, "home");
      mkdirSync(home, { recursive: true });
      const eng = join(dir, "eng.mjs");
      writeScriptedEngine(
        eng,
        `let tn = 0;
rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.id === undefined) return;
  if (m.method === "initialize") {
    send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  } else if (m.method === "thread/start") {
    initSession();
    send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } });
  } else if (m.method === "turn/start") {
    tn++;
    const turnId = "turn_v1_" + tn;
    app("turn.start", { turnId, input: [{ type: "text", text: "go" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    const status = tn === 1 ? "interrupted" : "completed";
    app("turn.end", { turnId, status, error: null });
    send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status, items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
      );
      const stderr = new RecordingOut();
      const tty = new VirtualTty(110, 32);
      let exited = false;
      const app = createApp(tty, {
        io: makeIo(home, eng, { stderr }),
        home,
        turnIdleMs: 600_000,
        firstPrompt: null,
        banner: makeBanner(home, home),
        verify: async () => ({ kind: "deadline" }),
        gitSnapshot: () => ({ promise: Promise.resolve({ kind: "not-repo" }), cancel: () => {} }),
        onExit: () => {
          exited = true;
        },
      });
      await app.start();
      app.onDoctorFinished(1);

      // Turn 1: interrupted + verify deadline -> row 9a + status unverified
      sendPrompt(tty, "one");
      await until(() => app.turns.length === 1 && app.phase === "idle", "turn 1 settled");
      const f1 = stripAnsi(tty.lastFrame().join("\n"));
      assert.match(f1, /▲ interrupted · UNVERIFIED: verify did not finish in 30000 ms/);
      assert.match(f1, /\bunverified\b/);

      // Turn 2: completed + verify deadline -> row 10 + receipt keeps "verify interrupted" (kills M93)
      sendPrompt(tty, "two");
      await until(() => app.turns.length === 2 && app.phase === "idle", "turn 2 settled");
      const f2 = stripAnsi(tty.lastFrame().join("\n"));
      assert.match(f2, /▲ UNVERIFIED: verify did not finish in 30000 ms/);
      assert.equal(app.turns[1]?.unverified, "verify interrupted");
      tty.key("ctrl-d");
      await until(() => exited, "exit receipt");
      assert.match(
        stderr.text(),
        /UNVERIFIED: verify interrupted/,
        "V1 / M93: receipt keeps verify interrupted",
      );
      await app.dispose();
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("V2: statusCenter exact word and role for every §3.2 row (never null)", () => {
    const base = (over: Partial<StatusInput>): StatusInput => ({
      seatId: "madc-default",
      phase: "idle",
      turns: [],
      turnSeconds: 0,
      totalSeconds: 1,
      requestedModel: "m",
      servedModel: null,
      ...over,
    });
    const verifyOk = { kind: "verified" as const, seq: 1, headHash: "a1b2c3d4e5f60000" };

    // Explicit phases
    assert.deepEqual(statusCenter(base({ phase: "turn" })), { word: "streaming", role: "accent" });
    assert.deepEqual(statusCenter(base({ phase: "verifying" })), {
      word: "verifying…",
      role: "dim",
    });
    assert.deepEqual(statusCenter(base({ phase: "chain-failed" })), {
      word: "chain failed",
      role: "err",
    });
    assert.deepEqual(
      statusCenter(
        base({
          phase: "engine-stopped",
          turns: [
            makeTurn({
              status: "running",
              verify: verifyOk,
              unverified: null,
              stopCause: { kind: "violation", message: "protocol violation: bad" },
            }),
          ],
        }),
      ),
      { word: "error", role: "err" },
      "V2 / M53: engine-stopped after violation (incl. E5) says error",
    );
    assert.deepEqual(
      statusCenter(
        base({
          phase: "engine-stopped",
          turns: [makeTurn({ status: "unknown", stopCause: { kind: "idle-timeout", ms: 1000 } })],
        }),
      ),
      { word: "engine stopped", role: "err" },
    );
    assert.deepEqual(statusCenter(base({ phase: "session-start-failed" })), {
      word: "session start failed",
      role: "err",
    });
    assert.deepEqual(
      statusCenter(base({ phase: "torn-tail" })),
      { word: "unverified", role: "warn" },
      "V2 / M31: torn-tail says unverified",
    );

    // Default branch (`idle` and `launching`) rows 1–9 + 6a
    for (const phase of ["idle", "launching"] as const) {
      // 1: seat error
      assert.deepEqual(
        statusCenter(base({ phase, seatError: true })),
        { word: "error", role: "err" },
        "V2 / M34: pending seat error says error",
      );
      // 2: no turns
      assert.deepEqual(statusCenter(base({ phase, turns: [] })), { word: "ready", role: "accent" });
      // 3: revoked
      assert.deepEqual(
        statusCenter(base({ phase, turns: [makeTurn({ status: "completed", revoked: true })] })),
        { word: "chain failed", role: "err" },
      );
      // 4: stopCause violation
      assert.deepEqual(
        statusCenter(
          base({
            phase,
            turns: [
              makeTurn({ status: "running", stopCause: { kind: "violation", message: "x" } }),
            ],
          }),
        ),
        { word: "error", role: "err" },
      );
      // 5: stopCause idle-timeout or interrupt-unanswered
      assert.deepEqual(
        statusCenter(
          base({
            phase,
            turns: [
              makeTurn({ status: "interrupted", stopCause: { kind: "idle-timeout", ms: 500 } }),
            ],
          }),
        ),
        { word: "engine stopped", role: "err" },
      );
      assert.deepEqual(
        statusCenter(
          base({
            phase,
            turns: [makeTurn({ status: "unknown", stopCause: { kind: "interrupt-unanswered" } })],
          }),
        ),
        { word: "engine stopped", role: "err" },
      );
      // 6: failed, unknown, or running after end (M32)
      for (const st of ["failed", "unknown", "running"] as const) {
        assert.deepEqual(
          statusCenter(base({ phase, turns: [makeTurn({ status: st })] })),
          { word: "error", role: "err" },
          `V2 / M32: ${st} in ${phase} says error`,
        );
      }
      // 6a: interrupted + verify deadline (M80)
      assert.deepEqual(
        statusCenter(
          base({
            phase,
            turns: [makeTurn({ status: "interrupted", verify: { kind: "interrupted" } })],
          }),
        ),
        { word: "unverified", role: "warn" },
        "V2 / M80: interrupted + verify deadline says unverified",
      );
      // 7: interrupted (M33)
      assert.deepEqual(
        statusCenter(
          base({ phase, turns: [makeTurn({ status: "interrupted", verify: verifyOk })] }),
        ),
        { word: "interrupted", role: "warn" },
        "V2 / M33: interrupted says interrupted",
      );
      // 8: verified + completed + unverified === null
      assert.deepEqual(
        statusCenter(
          base({
            phase,
            turns: [makeTurn({ status: "completed", verify: verifyOk, unverified: null })],
          }),
        ),
        { word: "ready", role: "accent" },
      );
      // 9: otherwise (unverified reason set, verify deadline, or verify null)
      assert.deepEqual(
        statusCenter(
          base({
            phase,
            turns: [makeTurn({ status: "completed", verify: verifyOk, unverified: "late end" })],
          }),
        ),
        { word: "unverified", role: "warn" },
      );
      assert.deepEqual(
        statusCenter(
          base({
            phase,
            turns: [makeTurn({ status: "completed", verify: { kind: "interrupted" } })],
          }),
        ),
        { word: "unverified", role: "warn" },
      );
      assert.deepEqual(
        statusCenter(base({ phase, turns: [makeTurn({ status: "completed", verify: null })] })),
        { word: "unverified", role: "warn" },
      );
    }
  });

  it("V3 (incl. V3a & V3b): madc -p one-line verdict table rows 1–9, 8v, 8k, 8z exact in UTF-8 & ASCII; receipt/--json/non-TTY/exit unchanged", {
    timeout: 60_000,
  }, async () => {
    // Unit check for row 8z (defensive fallback) + ASCII/UTF-8
    for (const ascii of [false, true]) {
      const st = Style.forDepth("true", ascii);
      const g = glyphsFor(ascii);
      const line8z = stripAnsi(
        oneShotVerdictLine(
          {
            exit: EXIT.engine,
            session: {
              path: "/tmp/s.jsonl",
              seq: 2,
              headHash: "a1b2c3d4e5f60000",
              chain: "verified",
            },
            failureKind: null,
            finalTurn: null,
            error: { code: null, message: "strange\u0007err", class: "engine" },
            idleTimedOut: false,
            turnIdleMs: 600_000,
            afterTurnExitCode: null,
            afterTurnKillSignal: null,
            postCloseViolation: false,
          },
          st,
          g,
        ),
      );
      assert.equal(line8z, `${g.cross} error strange\uFFFDerr`);
    }

    const dir = mkdtempSync(join(tmpdir(), "madc-d756-v3-"));
    try {
      type Scenario = {
        readonly name: string;
        readonly engineBody: string;
        readonly turnIdleMs?: number;
        readonly sendSignalOnReady?: "SIGINT" | "SIGTERM";
        readonly expectedExit: number;
        readonly expectedLine: (g: ReturnType<typeof glyphsFor>) => RegExp | string;
        readonly expectedColorRole: "ok" | "warn" | "err";
        readonly checkJson?: (parsed: Record<string, unknown>) => void;
      };

      const scenarios: Scenario[] = [
        {
          name: "row 1 verified",
          engineBody: `rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_1"; app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    const items = [{ id: "m1", kind: "agentMessage", status: "completed", text: "ok" }];
    app("item", { turnId, item: items[0] }); app("turn.end", { turnId, status: "completed", error: null });
    send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "completed", items, error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
          expectedExit: 0,
          expectedLine: (g) =>
            new RegExp(`^${g.check} seq \\d+ · head [0-9a-f]{12} · chain VERIFIED$`),
          expectedColorRole: "ok",
        },
        {
          name: "row 3 exit 0 unverified (late-end)",
          engineBody: `rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_1"; app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    app("turn.end", { turnId: "turn_other", status: "completed", error: null });
    send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "completed", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
          expectedExit: 0,
          expectedLine: (g) =>
            new RegExp(
              `^${g.warn} seq \\d+ · head [0-9a-f]{12} · UNVERIFIED: the chain's last turn\\.end does not name this turn$`,
            ),
          expectedColorRole: "warn",
        },
        {
          name: "row 4 idle deadline",
          turnIdleMs: 120,
          engineBody: `rl.on("close", () => process.exit(0));
let cur = null;
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    cur = "turn_1"; app("turn.start", { turnId: cur, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: cur, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
  } else if (m.method === "turn/interrupt") {
    send({ id: m.id, result: {} });
    app("turn.end", { turnId: cur, status: "interrupted", error: null });
    send({ method: "turn/completed", params: { turn: { id: cur, threadId: tid, status: "interrupted", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
          expectedExit: 3,
          expectedLine: (g) => `${g.cross} timeout: no engine message for 120 ms`,
          expectedColorRole: "err",
        },
        {
          name: "row 5 V3a without violation (unsolicited interrupted, exit 1)",
          engineBody: `rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_1"; app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    app("turn.end", { turnId, status: "interrupted", error: null });
    send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "interrupted", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
          expectedExit: 1,
          expectedLine: (g) => `${g.warn} interrupted`,
          expectedColorRole: "warn",
        },
        {
          name: "row 8v V3a with violation (unsolicited interrupted + non-JSON -> row 8v, red, exit 3; kills M54)",
          engineBody: `rl.on("close", () => { process.stdout.write("not json\\n"); process.exit(0); });
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_1"; app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    app("turn.end", { turnId, status: "interrupted", error: null });
    send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "interrupted", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
          expectedExit: 3,
          expectedLine: (g) =>
            `${g.cross} protocol violation after the turn ended: non-JSON line on engine stdout`,
          expectedColorRole: "err",
        },
        {
          name: "row 5 V3b (user SIGINT answered + non-JSON -> row 5 interrupted, yellow, exit 130)",
          sendSignalOnReady: "SIGINT",
          engineBody: `rl.on("close", () => { process.stdout.write("not json\\n"); process.exit(0); });
let cur = null;
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    cur = "turn_1"; app("turn.start", { turnId: cur, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: cur, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    markReady();
  } else if (m.method === "turn/interrupt") {
    send({ id: m.id, result: {} });
    app("turn.end", { turnId: cur, status: "interrupted", error: null });
    send({ method: "turn/completed", params: { turn: { id: cur, threadId: tid, status: "interrupted", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
          expectedExit: 130,
          expectedLine: (g) => `${g.warn} interrupted`,
          expectedColorRole: "warn",
        },
        {
          name: "row 6 turn failed (kills M35, M38)",
          engineBody: `rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_1"; app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    const err = { code: -32603, message: "model failed" };
    app("turn.end", { turnId, status: "failed", error: err });
    send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "failed", items: [], error: err, startedAt: 1, completedAt: 2 } } });
  }
});`,
          expectedExit: 1,
          expectedLine: (g) => `${g.cross} error -32603 model failed`,
          expectedColorRole: "err",
        },
        {
          name: "row 6 provider error exit 4 (kills M36)",
          engineBody: `rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    send({ id: m.id, error: { code: -32007, message: "no credentials" } });
  }
});`,
          expectedExit: 4,
          expectedLine: (g) => `${g.cross} error -32007 no credentials`,
          expectedColorRole: "err",
        },
        {
          name: "row 6 usage error exit 2 (kills M36)",
          engineBody: `rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    send({ id: m.id, error: { code: -32005, message: "seat not found" } });
  }
});`,
          expectedExit: 2,
          expectedLine: (g) => `${g.cross} error -32005 seat not found`,
          expectedColorRole: "err",
        },
        {
          name: "row 6 session error exit 5 (kills M36)",
          engineBody: `rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    send({ id: m.id, error: { code: -32009, message: "session locked" } });
  }
});`,
          expectedExit: 5,
          expectedLine: (g) => `${g.cross} error -32009 session locked`,
          expectedColorRole: "err",
        },
        {
          name: "row 7 engine exits mid-turn before turn.end",
          engineBody: `rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_1"; app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    setTimeout(() => process.exit(7), 20);
  }
});`,
          expectedExit: 3,
          expectedLine: (g) => `${g.cross} engine exited · turn not recorded as ended`,
          expectedColorRole: "err",
        },
        {
          name: "row 8 engine exits code 7 after verified turn (kills M37, M81, M83, M85)",
          engineBody: `rl.on("close", () => process.exit(7));
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_1"; app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    app("turn.end", { turnId, status: "completed", error: null });
    send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "completed", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
          expectedExit: 3,
          expectedLine: (g) => `${g.cross} engine exited after the turn ended · code 7`,
          expectedColorRole: "err",
          checkJson: (parsed) => {
            const err = parsed.error as Record<string, unknown>;
            const sess = parsed.session as Record<string, unknown>;
            assert.deepEqual(
              Object.keys(err).sort(),
              ["class", "code", "message"],
              "M85: no extra keys in error",
            );
            assert.deepEqual(
              Object.keys(sess).sort(),
              ["chain", "headHash", "path", "seq"],
              "M85: no extra keys in session",
            );
          },
        },
        {
          name: "row 8v engine exits code 7 + non-JSON line after verified turn (kills M82, M88, M94)",
          engineBody: `rl.on("close", () => { process.stdout.write("not json\\n"); process.exit(7); });
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_1"; app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    app("turn.end", { turnId, status: "completed", error: null });
    send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "completed", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
          expectedExit: 3,
          expectedLine: (g) =>
            `${g.cross} protocol violation after the turn ended: non-JSON line on engine stdout`,
          expectedColorRole: "err",
        },
        {
          name: "row 8k killed by close SIGKILL after verified turn (kills M88)",
          engineBody: `rl.on("close", () => { setInterval(() => {}, 1000); });
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_1"; app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    app("turn.end", { turnId, status: "completed", error: null });
    send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "completed", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
          expectedExit: 3,
          expectedLine: (g) => `${g.cross} engine killed after the turn ended · SIGKILL`,
          expectedColorRole: "err",
        },
        {
          name: "row 8k killed by outside SIGTERM after verified turn (kills M95)",
          engineBody: `rl.on("close", () => { process.kill(process.pid, "SIGTERM"); });
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_1"; app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    app("turn.end", { turnId, status: "completed", error: null });
    send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "completed", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
          expectedExit: 3,
          expectedLine: (g) => `${g.cross} engine killed after the turn ended · SIGTERM`,
          expectedColorRole: "err",
        },
        {
          name: "row 9 SIGINT unanswered (kills M84)",
          sendSignalOnReady: "SIGINT",
          engineBody: `rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_1"; app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    markReady();
  }
});`,
          expectedExit: 130,
          expectedLine: (g) => `${g.warn} interrupted (SIGINT)`,
          expectedColorRole: "warn",
        },
        {
          name: "row 9 SIGTERM (kills M84)",
          sendSignalOnReady: "SIGTERM",
          engineBody: `rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_1"; app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    markReady();
  }
});`,
          expectedExit: 143,
          expectedLine: (g) => `${g.warn} interrupted (SIGTERM)`,
          expectedColorRole: "warn",
        },
      ];

      for (const sc of scenarios) {
        const sub = join(dir, sc.name.replace(/[^a-z0-9]+/gi, "_"));
        const eng = join(sub, "eng.mjs");
        mkdirSync(sub, { recursive: true });
        writeScriptedEngine(eng, sc.engineBody);

        // Run both UTF-8 and ASCII tier-W TTY
        for (const ascii of [false, true]) {
          // For close-timeout SIGKILL (5 s wait), run UTF-8 + unit check ASCII to keep suite brisk, OR run both (5 s is fine — only 1 scenario has 5 s close!).
          const home = join(sub, ascii ? "h_ascii" : "h_utf8");
          mkdirSync(home, { recursive: true });
          const stdout = new RecordingOut();
          const stderr = new RecordingOut();
          const env: Record<string, string> = ascii
            ? { TERM: "xterm-256color", LANG: "C", COLORTERM: "truecolor" }
            : { TERM: "xterm-256color", LANG: "en_US.UTF-8", COLORTERM: "truecolor" };
          const readyFile =
            sc.sendSignalOnReady !== undefined ? join(home, "ready.flag") : undefined;
          if (readyFile !== undefined) {
            process.env.MADC_TEST_READY_FILE = readyFile;
          }
          let sigPoll: ReturnType<typeof setInterval> | undefined;
          let sigDelay: ReturnType<typeof setTimeout> | undefined;
          if (sc.sendSignalOnReady !== undefined && readyFile !== undefined) {
            const signal = sc.sendSignalOnReady;
            sigPoll = setInterval(() => {
              if (!existsSync(readyFile)) return;
              if (sigPoll !== undefined) {
                clearInterval(sigPoll);
                sigPoll = undefined;
              }
              sigDelay = setTimeout(() => {
                process.emit(signal);
              }, 25);
            }, 10);
          }
          let code: number;
          try {
            code = await runOneShot(makeIo(home, eng, { stdout, stderr, env, stdinIsTTY: false }), {
              prompt: "hi",
              seatId: undefined,
              json: false,
              home,
              turnIdleMs: sc.turnIdleMs ?? 600_000,
            });
          } finally {
            if (sigPoll !== undefined) clearInterval(sigPoll);
            if (sigDelay !== undefined) clearTimeout(sigDelay);
            delete process.env.MADC_TEST_READY_FILE;
          }
          assert.equal(code, sc.expectedExit, `V3 (${sc.name}, ascii=${ascii}) exit code`);
          const g = glyphsFor(ascii);
          const raw = stderr.text();
          // Strip status clears (\r\x1b[K) and split lines; first line before ─ receipt is the verdict line
          const cleaned = stripStatusClear(raw);
          const rawFirstLine = cleaned.split("\n")[0] ?? "";
          const firstLine = stripAnsi(rawFirstLine);
          const expected = sc.expectedLine(g);
          if (typeof expected === "string") {
            assert.equal(firstLine, expected, `V3 (${sc.name}, ascii=${ascii}) exact verdict line`);
          } else {
            assert.match(firstLine, expected, `V3 (${sc.name}, ascii=${ascii}) verdict line match`);
          }
          const style = Style.forDepth("true", ascii);
          const expectedSgr = style.fgSgr(sc.expectedColorRole);
          assert.ok(
            expectedSgr !== null && rawFirstLine.includes(expectedSgr),
            `V3 (${sc.name}, ascii=${ascii}) role=${sc.expectedColorRole}`,
          );
          // Receipt follows unchanged
          const plainAll = stripAnsi(cleaned);
          assert.match(plainAll, /─ receipt ─+/, `V3 (${sc.name}): receipt follows`);
          assert.match(
            plainAll,
            new RegExp(`exit {5}${sc.expectedExit}`),
            `V3 (${sc.name}): receipt exit row`,
          );
        }

        // JSON check when specified (verifies zero extra keys in error/session: M85)
        if (sc.checkJson !== undefined) {
          const homeJ = join(sub, "h_json");
          mkdirSync(homeJ, { recursive: true });
          const outJ = new RecordingOut();
          const errJ = new RecordingOut();
          const codeJ = await runOneShot(
            makeIo(homeJ, eng, { stdout: outJ, stderr: errJ, stdinIsTTY: false }),
            {
              prompt: "hi",
              seatId: undefined,
              json: true,
              home: homeJ,
              turnIdleMs: sc.turnIdleMs ?? 600_000,
            },
          );
          assert.equal(codeJ, sc.expectedExit);
          assert.equal(errJ.text(), "");
          const parsed = JSON.parse(outJ.text().trim()) as Record<string, unknown>;
          sc.checkJson(parsed);
        }
      }

      // L4: exact normalised pre-change (origin/main 794ac78) byte-for-byte parity in --json,
      // non-TTY, and tier-W receipt modes for verified, after-turn exit 7, and after-turn non-JSON.
      const l4Cases: ReadonlyArray<{
        readonly id: string;
        readonly engineBody: string;
        readonly exit: number;
        readonly jsonStdout: string;
        readonly nonTtyStdout: string;
        readonly nonTtyStderr: string;
        readonly tierWStdout: string;
        readonly tierWReceipt: string;
      }> = [
        {
          id: "verified",
          engineBody: `rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_1"; app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    const items = [{ id: "m1", kind: "agentMessage", status: "completed", text: "ok" }];
    app("item", { turnId, item: items[0] }); app("turn.end", { turnId, status: "completed", error: null });
    send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "completed", items, error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
          exit: 0,
          jsonStdout:
            '{"ok":true,"exitCode":0,"madcVersion":"0.0.0","protocolVersion":"madc-m1/1","seatId":"madc-default","threadId":"thr_l4det001","turn":{"id":"turn_1","status":"completed","error":null,"durationMs":1},"text":"ok","servedModel":null,"session":{"path":"<HOME>/sessions/thr_l4det001.jsonl","seq":3,"headHash":"c80e8b0ea4499257676f32af0dbe36e9e590aa974ab7ab41913fb8ac3e462750","chain":"verified"},"error":null}\n',
          nonTtyStdout: "ok\n",
          nonTtyStderr:
            "─ receipt ─────────────────────────────────────────────\n turn     COMPLETED            turn_1          0.0s\n model    NO RECEIPT\n session  <HOME>/sessions/thr_l4det001.jsonl\n          seq 3 · head c80e8b0ea449 · chain VERIFIED\n exit     0\n",
          tierWStdout: "ok\n",
          tierWReceipt:
            "─ receipt ─────────────────────────────────────────────\n turn     \u001b[1;32mCOMPLETED\u001b[0m            turn_1          0.0s\n model    \u001b[1;33mNO RECEIPT\u001b[0m\n session  <HOME>/sessions/thr_l4det001.jsonl\n          seq 3 · head \u001b[36mc80e8b0ea449\u001b[0m · \u001b[32mchain VERIFIED\u001b[0m\n exit     \u001b[32m0\u001b[0m\n",
        },
        {
          id: "after_turn_exit_7",
          engineBody: `rl.on("close", () => process.exit(7));
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_1"; app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    const items = [{ id: "m1", kind: "agentMessage", status: "completed", text: "done" }];
    app("item", { turnId, item: items[0] }); app("turn.end", { turnId, status: "completed", error: null });
    send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "completed", items, error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
          exit: 3,
          jsonStdout:
            '{"ok":false,"exitCode":3,"madcVersion":"0.0.0","protocolVersion":"madc-m1/1","seatId":"madc-default","threadId":"thr_l4det001","turn":{"id":"turn_1","status":"completed","error":null,"durationMs":1},"text":"done","servedModel":null,"session":{"path":"<HOME>/sessions/thr_l4det001.jsonl","seq":3,"headHash":"bb44dff62f93f123bbad3cfe064b475256bce606d543757c993721edaba853b2","chain":"verified"},"error":{"code":null,"message":"engine exited with code 7 after the turn","class":"engine"}}\n',
          nonTtyStdout: "done\n",
          nonTtyStderr:
            "─ receipt ─────────────────────────────────────────────\n turn     COMPLETED            turn_1          0.0s\n model    NO RECEIPT\n session  <HOME>/sessions/thr_l4det001.jsonl\n          seq 3 · head bb44dff62f93 · chain VERIFIED\n error    engine: engine exited with code 7 after the turn\n exit     3\n",
          tierWStdout: "done\n",
          tierWReceipt:
            "─ receipt ─────────────────────────────────────────────\n turn     \u001b[33mCOMPLETED\u001b[0m            turn_1          0.0s\n model    \u001b[1;33mNO RECEIPT\u001b[0m\n session  <HOME>/sessions/thr_l4det001.jsonl\n          seq 3 · head \u001b[36mbb44dff62f93\u001b[0m · \u001b[32mchain VERIFIED\u001b[0m\n\u001b[31m error    engine: engine exited with code 7 after the turn\u001b[0m\n exit     \u001b[1;31m3\u001b[0m\n",
        },
        {
          id: "after_turn_non_json",
          engineBody: `rl.on("close", () => { process.stdout.write("not json\\n"); process.exit(7); });
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_1"; app("turn.start", { turnId, input: [{ type: "text", text: "hi" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    const items = [{ id: "m1", kind: "agentMessage", status: "completed", text: "done" }];
    app("item", { turnId, item: items[0] }); app("turn.end", { turnId, status: "completed", error: null });
    send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "completed", items, error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
          exit: 3,
          jsonStdout:
            '{"ok":false,"exitCode":3,"madcVersion":"0.0.0","protocolVersion":"madc-m1/1","seatId":"madc-default","threadId":"thr_l4det001","turn":{"id":"turn_1","status":"completed","error":null,"durationMs":1},"text":"done","servedModel":null,"session":{"path":"<HOME>/sessions/thr_l4det001.jsonl","seq":3,"headHash":"bb44dff62f93f123bbad3cfe064b475256bce606d543757c993721edaba853b2","chain":"verified"},"error":{"code":null,"message":"protocol violation: non-JSON line on engine stdout","class":"engine"}}\n',
          nonTtyStdout: "done\n",
          nonTtyStderr:
            "─ receipt ─────────────────────────────────────────────\n turn     COMPLETED            turn_1          0.0s\n model    NO RECEIPT\n session  <HOME>/sessions/thr_l4det001.jsonl\n          seq 3 · head bb44dff62f93 · chain VERIFIED\n error    engine: protocol violation: non-JSON line on engine stdout\n exit     3\n",
          tierWStdout: "done\n",
          tierWReceipt:
            "─ receipt ─────────────────────────────────────────────\n turn     \u001b[33mCOMPLETED\u001b[0m            turn_1          0.0s\n model    \u001b[1;33mNO RECEIPT\u001b[0m\n session  <HOME>/sessions/thr_l4det001.jsonl\n          seq 3 · head \u001b[36mbb44dff62f93\u001b[0m · \u001b[32mchain VERIFIED\u001b[0m\n\u001b[31m error    engine: protocol violation: non-JSON line on engine stdout\u001b[0m\n exit     \u001b[1;31m3\u001b[0m\n",
        },
      ];
      process.env.MADC_TEST_TID = "thr_l4det001";
      try {
        for (const c of l4Cases) {
          const sub = join(dir, `l4_${c.id}`);
          const eng = join(sub, "eng.mjs");
          mkdirSync(sub, { recursive: true });
          writeScriptedEngine(eng, c.engineBody);

          // --json
          const hJ = join(sub, "j");
          mkdirSync(hJ, { recursive: true });
          const outJ = new RecordingOut();
          const errJ = new RecordingOut();
          const codeJ = await runOneShot(
            makeIo(hJ, eng, { stdout: outJ, stderr: errJ, stdinIsTTY: false }),
            { prompt: "hi", seatId: undefined, json: true, home: hJ, turnIdleMs: 600_000 },
          );
          assert.equal(codeJ, c.exit, `L4 (${c.id} --json) exit`);
          assert.equal(errJ.text(), "", `L4 (${c.id} --json) stderr empty`);
          assert.equal(
            outJ.text().replaceAll(hJ, "<HOME>"),
            c.jsonStdout,
            `L4 (${c.id} --json) byte-identical to main`,
          );

          // non-TTY
          const hN = join(sub, "n");
          mkdirSync(hN, { recursive: true });
          const outN = new RecordingOut();
          const errN = new RecordingOut();
          const codeN = await runOneShot(
            makeIo(hN, eng, {
              stdout: outN,
              stderr: errN,
              stdoutIsTTY: false,
              stderrIsTTY: false,
              stdinIsTTY: false,
              env: { TERM: "dumb", LANG: "en_US.UTF-8" },
            }),
            { prompt: "hi", seatId: undefined, json: false, home: hN, turnIdleMs: 600_000 },
          );
          assert.equal(codeN, c.exit, `L4 (${c.id} non-TTY) exit`);
          assert.equal(outN.text(), c.nonTtyStdout, `L4 (${c.id} non-TTY) stdout`);
          assert.equal(
            errN.text().replaceAll(hN, "<HOME>"),
            c.nonTtyStderr,
            `L4 (${c.id} non-TTY) stderr byte-identical to main`,
          );

          // tier-W receipt bytes (after the verdict line)
          const hW = join(sub, "w");
          mkdirSync(hW, { recursive: true });
          const outW = new RecordingOut();
          const errW = new RecordingOut();
          const codeW = await runOneShot(
            makeIo(hW, eng, { stdout: outW, stderr: errW, stdinIsTTY: false }),
            { prompt: "hi", seatId: undefined, json: false, home: hW, turnIdleMs: 600_000 },
          );
          assert.equal(codeW, c.exit, `L4 (${c.id} tier-W) exit`);
          assert.equal(outW.text(), c.tierWStdout, `L4 (${c.id} tier-W) stdout`);
          const errWNorm = errW.text().replaceAll(hW, "<HOME>");
          const rIdx = errWNorm.indexOf("─ receipt ");
          assert.ok(rIdx >= 0, `L4 (${c.id} tier-W) receipt present`);
          assert.equal(
            errWNorm.slice(rIdx),
            c.tierWReceipt,
            `L4 (${c.id} tier-W) receipt bytes identical to main`,
          );
        }
      } finally {
        delete process.env.MADC_TEST_TID;
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("V4: seat error on thread/start draws sanitised line & error status, clears on next send, exit code unchanged", {
    timeout: 60_000,
  }, async () => {
    const dir = mkdtempSync(join(tmpdir(), "madc-d756-v4-"));
    const home = join(dir, "home");
    mkdirSync(home, { recursive: true });
    const eng = join(dir, "eng.mjs");
    writeScriptedEngine(
      eng,
      `let tsCalls = 0;
rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") {
    tsCalls++;
    if (tsCalls === 1) {
      send({ id: m.id, error: { code: -32005, message: "seat bad\\u001b[31mred\\u0007bell" } });
    } else {
      initSession();
      send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } });
    }
  } else if (m.method === "turn/start") {
    const turnId = "turn_ok"; app("turn.start", { turnId, input: [{ type: "text", text: "go" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    app("turn.end", { turnId, status: "completed", error: null });
    send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "completed", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
    );
    const tty = new VirtualTty(110, 32);
    const app = createApp(tty, {
      io: makeIo(home, eng),
      home,
      turnIdleMs: 600_000,
      firstPrompt: null,
      banner: makeBanner(home, home),
      gitSnapshot: () => ({ promise: Promise.resolve({ kind: "not-repo" }), cancel: () => {} }),
    });
    try {
      await app.start();
      app.onDoctorFinished(1);
      sendPrompt(tty, "first");
      await until(() => app.seatError !== null, "seatError set");
      const frame1 = stripAnsi(tty.lastFrame().join("\n"));
      assert.match(
        frame1,
        /✗ error -32005 seat bad\uFFFD\[31mred\uFFFDbell/,
        "V4 / M40 / M55: seat error must be drawn and sanitised with U+FFFD",
      );
      assert.match(frame1, /\berror\b/, "V4: status center says error");
      assert.equal(app.sessionCodes.length, 1);
      assert.equal(app.sessionCodes[0]?.code, EXIT.usage);

      // Next send clears seatError and retries thread/start (kills M39)
      sendPrompt(tty, "retry");
      await until(() => app.turns.length === 1 && app.phase === "idle", "retry succeeded");
      assert.equal(app.seatError, null, "V4 / M39: next send must clear seatError");
      const frame2 = stripAnsi(tty.lastFrame().join("\n"));
      assert.doesNotMatch(frame2, /seat bad/, "V4 / M39: cleared seat error no longer drawn");
      assert.match(frame2, /\bready\b/);
    } finally {
      await app.dispose();
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("V5: D-760 violation stop on both paths (app:1244 & app:1267), EOF-ignoring kill bound, already-exited, quit/dispose/restart during stop", {
    timeout: 60_000,
  }, async () => {
    const dir = mkdtempSync(join(tmpdir(), "madc-d756-v5-"));
    try {
      // (a) Protocol violation (app:1244) with EOF-ignoring engine -> killed within KILL_AFTER_MS + 1000 ms,
      //     phase engine-stopped, 1 EXIT.engine entry, turn.status="running" (receipt INPROGRESS), Enter restarts fresh engine.
      const subA = join(dir, "proto");
      const homeA = join(subA, "home");
      mkdirSync(homeA, { recursive: true });
      const pidFileA = join(subA, "eng.pids");
      const engA = join(subA, "eng.mjs");
      writeScriptedEngine(
        engA,
        `appendFileSync(${JSON.stringify(pidFileA)}, String(process.pid) + "\\n");
rl.on("close", () => { setInterval(() => {}, 1000); });
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_v5"; app("turn.start", { turnId, input: [{ type: "text", text: "go" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    send({ method: "turn/completed", params: { turn: { id: "wrong", threadId: tid, status: "completed", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
      );
      const stderrA = new RecordingOut();
      const ttyA = new VirtualTty(110, 32);
      const appA = createApp(ttyA, {
        io: makeIo(homeA, engA, { stderr: stderrA }),
        home: homeA,
        turnIdleMs: 600_000,
        firstPrompt: null,
        banner: makeBanner(homeA, homeA),
        gitSnapshot: () => ({ promise: Promise.resolve({ kind: "not-repo" }), cancel: () => {} }),
      });
      await appA.start();
      appA.onDoctorFinished(1);
      const t0A = Date.now();
      sendPrompt(ttyA, "trigger");
      await until(() => appA.phase === "engine-stopped", "V5(a): phase engine-stopped", 5_000);
      const stopElapsedA = Date.now() - t0A;
      assert.ok(
        stopElapsedA <= 2_500,
        `V5(a) / M59: EOF-ignoring engine must be killed within KILL_AFTER_MS+slack (${stopElapsedA} ms)`,
      );
      const pidsA = readFileSync(pidFileA, "utf8").trim().split("\n").map(Number);
      const pid1 = pidsA[0] ?? 0;
      assert.ok(
        pid1 > 0 && !isPidAlive(pid1),
        "V5(a) / M56: engine child must have exited after violation",
      );
      assert.equal(
        appA.sessionCodes.filter((s) => s.code === EXIT.engine).length,
        1,
        "V5(a) / M58: detach before close prevents duplicate EXIT.engine entry",
      );
      assert.equal(
        appA.turns[0]?.status,
        "running",
        "V5(a): turn.status stays running (INPROGRESS in receipt)",
      );
      // Enter restarts with fresh engine
      ttyA.key("enter");
      await until(() => appA.phase === "idle", "V5(a): Enter restarted to idle");
      sendPrompt(ttyA, "second");
      await until(
        () => readFileSync(pidFileA, "utf8").trim().split("\n").length >= 2,
        "fresh engine spawned",
      );
      await appA.dispose();

      // (b) Non-protocol error path (app:1267-1271) with EOF-ignoring engine (kills M57)
      const subB = join(dir, "nonproto");
      const homeB = join(subB, "home");
      mkdirSync(homeB, { recursive: true });
      const pidFileB = join(subB, "eng.pid");
      const engB = join(subB, "eng.mjs");
      writeScriptedEngine(
        engB,
        `writePidAtomic(${JSON.stringify(pidFileB)});
rl.on("close", () => { setInterval(() => {}, 1000); });
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
});`,
      );
      let stdinReadCount = 0;
      const ioB = makeIo(homeB, engB);
      Object.defineProperty(ioB, "stdinIsTTY", {
        get() {
          stdinReadCount += 1;
          // #runTurn reads this.#io.stdinIsTTY when building turn/start mode claim -> throws plain Error!
          if (stdinReadCount >= 1) throw new Error("unexpected non-protocol error");
          return true;
        },
        enumerable: true,
      });
      const ttyB = new VirtualTty(110, 32);
      const appB = createApp(ttyB, {
        io: ioB,
        home: homeB,
        turnIdleMs: 600_000,
        firstPrompt: null,
        banner: makeBanner(homeB, homeB),
        gitSnapshot: () => ({ promise: Promise.resolve({ kind: "not-repo" }), cancel: () => {} }),
      });
      await appB.start();
      appB.onDoctorFinished(1);
      sendPrompt(ttyB, "boom");
      await until(
        () => appB.phase === "engine-stopped",
        "V5(b): non-protocol error stops engine",
        5_000,
      );
      const pidB = Number(readFileSync(pidFileB, "utf8").trim());
      assert.ok(
        !isPidAlive(pidB),
        "V5(b) / M57: non-protocol violation path must stop engine child",
      );
      assert.equal(appB.sessionCodes.filter((s) => s.code === EXIT.engine).length, 1);
      assert.equal(appB.turns[0]?.status, "running");
      await appB.dispose();

      // (c) Engine already exited at violation time -> no hang, 1 EXIT.engine entry
      const subC = join(dir, "already");
      const homeC = join(subC, "home");
      mkdirSync(homeC, { recursive: true });
      const engC = join(subC, "eng.mjs");
      writeScriptedEngine(
        engC,
        `rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    send({ id: m.id, result: { turn: { id: "bad", threadId: "wrong", status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    process.exit(0);
  }
});`,
      );
      const ttyC = new VirtualTty(110, 32);
      const appC = createApp(ttyC, {
        io: makeIo(homeC, engC),
        home: homeC,
        turnIdleMs: 600_000,
        firstPrompt: null,
        banner: makeBanner(homeC, homeC),
        gitSnapshot: () => ({ promise: Promise.resolve({ kind: "not-repo" }), cancel: () => {} }),
      });
      await appC.start();
      appC.onDoctorFinished(1);
      sendPrompt(ttyC, "go");
      await until(() => appC.phase === "engine-stopped", "V5(c): already-exited violation settles");
      assert.equal(appC.sessionCodes.filter((s) => s.code === EXIT.engine).length, 1);
      await appC.dispose();

      // (d) Quit during stop (M60), dispose() during stop (M86), and Enter restart during stop (M87)
      // All three use an EOF-ignoring engine that stays alive for KILL_AFTER_MS during #stoppingClient close.
      for (const action of ["quit", "dispose", "restart"] as const) {
        const subD = join(dir, `during_${action}`);
        const homeD = join(subD, "home");
        mkdirSync(homeD, { recursive: true });
        const pidFileD = join(subD, "eng.pids");
        const eofFileD = join(subD, "eof.seen");
        const engD = join(subD, "eng.mjs");
        writeScriptedEngine(
          engD,
          `appendFileSync(${JSON.stringify(pidFileD)}, String(process.pid) + "\\n");
rl.on("close", () => {
  writePidAtomic(${JSON.stringify(eofFileD)});
  setInterval(() => {}, 1000);
});
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_d"; app("turn.start", { turnId, input: [{ type: "text", text: "go" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    send({ method: "turn/completed", params: { turn: { id: "wrong", threadId: tid, status: "completed", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
        );
        let exitCodeD: number | null = null;
        const stderrD = new RecordingOut();
        const ttyD = new VirtualTty(110, 32);
        const appD = createApp(ttyD, {
          io: makeIo(homeD, engD, { stderr: stderrD }),
          home: homeD,
          turnIdleMs: 600_000,
          firstPrompt: null,
          banner: makeBanner(homeD, homeD),
          verify: async () => ({ kind: "deadline" }),
          gitSnapshot: () => ({ promise: Promise.resolve({ kind: "not-repo" }), cancel: () => {} }),
          onExit: (c) => {
            exitCodeD = c;
          },
        });
        await appD.start();
        appD.onDoctorFinished(1);
        sendPrompt(ttyD, "violate");
        // Wait until the engine received stdin EOF (meaning #stopEngineForViolation is mid-close on #stoppingClient!)
        await until(
          () => existsSync(eofFileD) && Number(readFileSync(eofFileD, "utf8").trim()) > 0,
          `V5(${action}): stop in flight`,
        );
        const pidOld = Number(readFileSync(eofFileD, "utf8").trim());
        assert.ok(
          pidOld > 0 && isPidAlive(pidOld),
          `V5(${action}): old engine still alive during KILL_AFTER_MS window`,
        );

        if (action === "quit") {
          ttyD.key("ctrl-d");
          await until(() => exitCodeD !== null, "V5(quit): finish completed");
          assert.ok(
            !isPidAlive(pidOld),
            "V5 / M60: #finish must wait for #stoppingClient to exit before completing",
          );
          assert.equal(exitCodeD, EXIT.engine);
          assert.match(stderrD.text(), /turn {5}RUNNING/);
        } else if (action === "dispose") {
          await appD.dispose();
          assert.ok(
            !isPidAlive(pidOld),
            "V5 / M86: dispose() during stop must close #stoppingClient before resolving",
          );
        } else {
          // Force phase to engine-stopped as if Enter raced right into restart while #stoppingClient is closing
          appD.phase = "engine-stopped";
          ttyD.key("enter");
          await until(() => appD.phase === "idle", "V5(restart): restart finished");
          assert.ok(
            !isPidAlive(pidOld),
            "V5 / M87: #restartEngine must close #stoppingClient so old child is gone before new spawn",
          );
        }
        await appD.dispose();
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("V6: D-763 idle timeout (answered, quit-during-stop with instant verify, unanswered, and user Ctrl-C)", {
    timeout: 60_000,
  }, async () => {
    const dir = mkdtempSync(join(tmpdir(), "madc-d756-v6-"));
    try {
      // (a) Answered idle timeout: timeout line (red), status engine stopped, engine exited, exit 3,
      //     Enter spawns fresh engine & clears turns/threadId/sessionPath, exactly 1 EXIT.engine entry (kills M61, M62, M96).
      const subA = join(dir, "answered");
      const homeA = join(subA, "home");
      mkdirSync(homeA, { recursive: true });
      const pidFileA = join(subA, "eng.pids");
      const engA = join(subA, "eng.mjs");
      writeScriptedEngine(
        engA,
        `appendFileSync(${JSON.stringify(pidFileA)}, String(process.pid) + "\\n");
rl.on("close", () => process.exit(0));
let cur = null;
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    cur = "turn_idle"; app("turn.start", { turnId: cur, input: [{ type: "text", text: "go" }] });
    send({ id: m.id, result: { turn: { id: cur, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
  } else if (m.method === "turn/interrupt") {
    send({ id: m.id, result: {} });
    app("turn.end", { turnId: cur, status: "interrupted", error: null });
    send({ method: "turn/completed", params: { turn: { id: cur, threadId: tid, status: "interrupted", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
      );
      const ttyA = new VirtualTty(110, 32);
      let exitCodeA: number | null = null;
      const appA = createApp(ttyA, {
        io: makeIo(homeA, engA),
        home: homeA,
        turnIdleMs: 100,
        firstPrompt: null,
        banner: makeBanner(homeA, homeA),
        gitSnapshot: () => ({ promise: Promise.resolve({ kind: "not-repo" }), cancel: () => {} }),
        onExit: (c) => {
          exitCodeA = c;
        },
      });
      await appA.start();
      appA.onDoctorFinished(1);
      sendPrompt(ttyA, "wait");
      await until(
        () => appA.phase === "engine-stopped",
        "V6(a) / M62: answered idle timeout stops engine",
        5_000,
      );
      const pid1 = Number(readFileSync(pidFileA, "utf8").trim().split("\n")[0]);
      assert.ok(!isPidAlive(pid1), "V6(a) / M62: engine child must have exited");
      const fA = stripAnsi(ttyA.lastFrame().join("\n"));
      assert.match(
        fA,
        /✗ timeout: no engine message for 100 ms/,
        "V6(a) / M61: timeout line drawn (not interrupted)",
      );
      assert.match(fA, /engine stopped/, "V6(a): status center says engine stopped");
      assert.equal(
        appA.sessionCodes.filter((s) => s.code === EXIT.engine).length,
        1,
        "V6(a) / M96: detach before close prevents watcher from pushing a second EXIT.engine entry",
      );
      assert.ok(
        !(appA.turns[0]?.unverified ?? "").includes("engine exited"),
        "V6(a) / M96: watcher must not overwrite turn.unverified with engine exited",
      );
      // Enter restarts fresh engine and clears turns, threadId, sessionPath
      ttyA.key("enter");
      await until(() => appA.phase === "idle", "V6(a): restart to idle");
      assert.equal(appA.turns.length, 0);
      assert.equal(appA.threadId, null);
      assert.equal(appA.sessionPath, null);
      ttyA.key("ctrl-d");
      await until(() => exitCodeA !== null, "V6(a): exit");
      assert.equal(exitCodeA, EXIT.engine);
      await appA.dispose();

      // (b) Quit during the answered D-763 stop with `opts.verify` resolving AT ONCE (kills M97 & M98!):
      //     Engine answers interrupt, then ignores stdin EOF so close() waits up to KILL_AFTER_MS.
      //     Quit arrives inside that window -> receipt turn word MUST be INTERRUPTED (never INPROGRESS),
      //     1 EXIT.engine entry, exit 3, child exited.
      const subB = join(dir, "quit_during_stop");
      const homeB = join(subB, "home");
      mkdirSync(homeB, { recursive: true });
      const eofFileB = join(subB, "eof.seen");
      const engB = join(subB, "eng.mjs");
      writeScriptedEngine(
        engB,
        `rl.on("close", () => {
  writePidAtomic(${JSON.stringify(eofFileB)});
  setInterval(() => {}, 1000);
});
let cur = null;
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    cur = "turn_qds"; app("turn.start", { turnId: cur, input: [{ type: "text", text: "go" }] });
    send({ id: m.id, result: { turn: { id: cur, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
  } else if (m.method === "turn/interrupt") {
    send({ id: m.id, result: {} });
    app("turn.end", { turnId: cur, status: "interrupted", error: null });
    send({ method: "turn/completed", params: { turn: { id: cur, threadId: tid, status: "interrupted", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
      );
      const stderrB = new RecordingOut();
      const ttyB = new VirtualTty(110, 32);
      let exitCodeB: number | null = null;
      const appB = createApp(ttyB, {
        io: makeIo(homeB, engB, { stderr: stderrB }),
        home: homeB,
        turnIdleMs: 100,
        firstPrompt: null,
        banner: makeBanner(homeB, homeB),
        // Pin §6 V6: instant-resolving verify seam (NOT the default worker verify!) so M97 & M98 are killed!
        verify: async () => ({
          kind: "result",
          result: {
            ok: true,
            events: [
              {
                v: 1,
                seq: 0,
                ts: 1,
                type: "turn.end",
                threadId: "thr_x",
                seatId: "madc-default",
                prevHash: "0".repeat(64),
                hash: "a".repeat(64),
                payload: { turnId: "turn_qds", status: "interrupted", error: null },
              },
            ],
            nextSeq: 1,
            lastHash: "a".repeat(64),
          },
        }),
        gitSnapshot: () => ({ promise: Promise.resolve({ kind: "not-repo" }), cancel: () => {} }),
        onExit: (c) => {
          exitCodeB = c;
        },
      });
      await appB.start();
      appB.onDoctorFinished(1);
      sendPrompt(ttyB, "go");
      await until(
        () => existsSync(eofFileB) && Number(readFileSync(eofFileB, "utf8").trim()) > 0,
        "V6(b): D-763 stop in flight",
      );
      const pidB = Number(readFileSync(eofFileB, "utf8").trim());
      assert.ok(pidB > 0 && isPidAlive(pidB), "engine alive inside KILL_AFTER_MS window");
      // Quit during the D-763 stop window!
      ttyB.key("ctrl-d");
      await until(() => exitCodeB !== null, "V6(b): quit finished", 5_000);
      assert.equal(exitCodeB, EXIT.engine);
      assert.ok(!isPidAlive(pidB), "V6(b): child exited");
      assert.equal(appB.sessionCodes.filter((s) => s.code === EXIT.engine).length, 1);
      assert.match(
        stderrB.text(),
        /turn {5}INTERRUPTED/,
        "V6(b) / M97 / M98: quit during D-763 stop must write INTERRUPTED (never INPROGRESS)",
      );
      assert.doesNotMatch(stderrB.text(), /turn {5}INPROGRESS/);
      await appB.dispose();

      // (c) Unanswered idle timeout: timeout line (NOT unanswered line; kills M63), engine stopped, exit 3
      const subC = join(dir, "unanswered");
      const homeC = join(subC, "home");
      mkdirSync(homeC, { recursive: true });
      const engC = join(subC, "eng.mjs");
      writeScriptedEngine(
        engC,
        `rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_un"; app("turn.start", { turnId, input: [{ type: "text", text: "go" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
  }
});`,
      );
      const ttyC = new VirtualTty(110, 32);
      const appC = createApp(ttyC, {
        io: makeIo(homeC, engC),
        home: homeC,
        turnIdleMs: 100,
        firstPrompt: null,
        banner: makeBanner(homeC, homeC),
        gitSnapshot: () => ({ promise: Promise.resolve({ kind: "not-repo" }), cancel: () => {} }),
      });
      await appC.start();
      appC.onDoctorFinished(1);
      sendPrompt(ttyC, "hang");
      await until(
        () => appC.phase === "engine-stopped",
        "V6(c): unanswered idle timeout settles",
        6_000,
      );
      const fC = stripAnsi(ttyC.lastFrame().join("\n"));
      assert.match(
        fC,
        /✗ timeout: no engine message for 100 ms/,
        "V6(c) / M63: first-writer-wins keeps timeout line",
      );
      assert.doesNotMatch(fC, /interrupt not answered in 2 s/);
      assert.match(fC, /engine stopped/);
      await appC.dispose();

      // (d) User Ctrl-C interrupt: unchanged (▲ interrupted, engine stays alive)
      const subD = join(dir, "user_ctrlc");
      const homeD = join(subD, "home");
      mkdirSync(homeD, { recursive: true });
      const pidFileD = join(subD, "eng.pid");
      const engD = join(subD, "eng.mjs");
      writeScriptedEngine(
        engD,
        `writePidAtomic(${JSON.stringify(pidFileD)});
rl.on("close", () => process.exit(0));
let cur = null;
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    cur = "turn_u"; app("turn.start", { turnId: cur, input: [{ type: "text", text: "go" }] });
    send({ id: m.id, result: { turn: { id: cur, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
  } else if (m.method === "turn/interrupt") {
    send({ id: m.id, result: {} });
    app("turn.end", { turnId: cur, status: "interrupted", error: null });
    send({ method: "turn/completed", params: { turn: { id: cur, threadId: tid, status: "interrupted", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
      );
      const ttyD = new VirtualTty(110, 32);
      const appD = createApp(ttyD, {
        io: makeIo(homeD, engD),
        home: homeD,
        turnIdleMs: 600_000,
        firstPrompt: null,
        banner: makeBanner(homeD, homeD),
        gitSnapshot: () => ({ promise: Promise.resolve({ kind: "not-repo" }), cancel: () => {} }),
      });
      await appD.start();
      appD.onDoctorFinished(1);
      sendPrompt(ttyD, "hold");
      await until(
        () => existsSync(pidFileD) && appD.turns[0]?.realTurnId !== undefined,
        "turn started",
      );
      ttyD.key("ctrl-c");
      await until(() => appD.phase === "idle", "V6(d): user Ctrl-C settles to idle");
      const pidD = Number(readFileSync(pidFileD, "utf8").trim());
      assert.ok(isPidAlive(pidD), "V6(d): user Ctrl-C keeps engine alive");
      assert.match(stripAnsi(ttyD.lastFrame().join("\n")), /▲ interrupted/);
      await appD.dispose();
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("V7: D-761 -p torn-tail line exact (yellow, UTF-8 & ASCII); --json byte-identical (no failureKind key); integrity stays chain FAILED", {
    timeout: 60_000,
  }, async () => {
    const dir = mkdtempSync(join(tmpdir(), "madc-d756-v7-"));
    try {
      const mkEng = (file: string, suffix: string) =>
        writeScriptedEngine(
          file,
          `rl.on("close", () => process.exit(0));
rl.on("line", (line) => {
  const m = JSON.parse(line); if (m.id === undefined) return;
  if (m.method === "initialize") send({ id: m.id, result: { serverInfo: { name: "madc-engine", version: "0.0.0" }, protocolVersion: "madc-m1/1" } });
  else if (m.method === "thread/start") { initSession(); send({ id: m.id, result: { thread: { id: tid, seatId: "madc-default", cwd: null, createdAt: 1, updatedAt: 1, status: "active", preview: "" } } }); }
  else if (m.method === "turn/start") {
    const turnId = "turn_v7"; app("turn.start", { turnId, input: [{ type: "text", text: "go" }] });
    send({ id: m.id, result: { turn: { id: turnId, threadId: tid, status: "inProgress", items: [], error: null, startedAt: 1, completedAt: null } } });
    app("turn.end", { turnId, status: "completed", error: null });
    appendFileSync(sfile, ${JSON.stringify(suffix)});
    send({ method: "turn/completed", params: { turn: { id: turnId, threadId: tid, status: "completed", items: [], error: null, startedAt: 1, completedAt: 2 } } });
  }
});`,
        );

      const engTorn = join(dir, "torn.mjs");
      const engBad = join(dir, "bad.mjs");
      mkEng(engTorn, '{"partial":true'); // unterminated last line -> torn-tail at line 4
      mkEng(engBad, '{"bad":true}\n'); // terminated invalid chain line -> integrity failure at line 4

      // (a) Torn tail: tier-W UTF-8 and ASCII (kills M64)
      for (const ascii of [false, true]) {
        const home = join(dir, ascii ? "torn_ascii" : "torn_utf8");
        mkdirSync(home, { recursive: true });
        const stdout = new RecordingOut();
        const stderr = new RecordingOut();
        const env: Record<string, string> = ascii
          ? { TERM: "xterm-256color", LANG: "C", COLORTERM: "truecolor" }
          : { TERM: "xterm-256color", LANG: "en_US.UTF-8", COLORTERM: "truecolor" };
        const code = await runOneShot(
          makeIo(home, engTorn, { stdout, stderr, env, stdinIsTTY: false }),
          {
            prompt: "hi",
            seatId: undefined,
            json: false,
            home,
            turnIdleMs: 600_000,
          },
        );
        assert.equal(code, EXIT.session);
        const g = glyphsFor(ascii);
        const raw = stripStatusClear(stderr.text());
        const rawFirst = raw.split("\n")[0] ?? "";
        const first = stripAnsi(rawFirst);
        assert.equal(
          first,
          `${g.warn} torn tail at line 4: crash residue, not tamper`,
          `V7 / M64 (ascii=${ascii}): exact torn-tail line`,
        );
        const warnSgr = Style.forDepth("true", ascii).fgSgr("warn");
        assert.ok(
          warnSgr !== null && rawFirst.includes(warnSgr),
          "V7: torn-tail line is warn (yellow)",
        );
        // Receipt below keeps chain FAILED line 4 verbatim
        assert.match(stripAnsi(raw), /chain FAILED line 4:/);
      }

      // (b) Torn tail --json, non-TTY, and tier-W receipt byte-identical to pre-change main (L4, kills M65)
      process.env.MADC_TEST_TID = "thr_l4det001";
      try {
        const homeJ = join(dir, "torn_json");
        mkdirSync(homeJ, { recursive: true });
        const outJ = new RecordingOut();
        const errJ = new RecordingOut();
        const codeJ = await runOneShot(
          makeIo(homeJ, engTorn, { stdout: outJ, stderr: errJ, stdinIsTTY: false }),
          { prompt: "hi", seatId: undefined, json: true, home: homeJ, turnIdleMs: 600_000 },
        );
        assert.equal(codeJ, EXIT.session);
        assert.equal(errJ.text(), "");
        assert.equal(
          outJ.text().replaceAll(homeJ, "<HOME>"),
          '{"ok":false,"exitCode":5,"madcVersion":"0.0.0","protocolVersion":"madc-m1/1","seatId":"madc-default","threadId":"thr_l4det001","turn":{"id":"turn_v7","status":"completed","error":null,"durationMs":1},"text":"","servedModel":null,"session":{"path":"<HOME>/sessions/thr_l4det001.jsonl","seq":null,"headHash":null,"chain":"failed","line":4,"reason":"unterminated last line"},"error":{"code":null,"message":"chain FAILED line 4: unterminated last line","class":"session"}}\n',
          "V7 / L4 / M65: torn-tail --json must be byte-identical to main (no failureKind key)",
        );
        const parsed = JSON.parse(outJ.text().trim()) as {
          session: Record<string, unknown>;
        };
        assert.deepEqual(
          Object.keys(parsed.session).sort(),
          ["chain", "headHash", "line", "path", "reason", "seq"],
          "V7 / M65: SessionOut in --json must NOT contain failureKind or any new key",
        );

        // Torn tail non-TTY byte-identical to main
        const homeN = join(dir, "torn_nontty");
        mkdirSync(homeN, { recursive: true });
        const outN = new RecordingOut();
        const errN = new RecordingOut();
        const codeN = await runOneShot(
          makeIo(homeN, engTorn, {
            stdout: outN,
            stderr: errN,
            stdoutIsTTY: false,
            stderrIsTTY: false,
            stdinIsTTY: false,
            env: { TERM: "dumb", LANG: "en_US.UTF-8" },
          }),
          { prompt: "hi", seatId: undefined, json: false, home: homeN, turnIdleMs: 600_000 },
        );
        assert.equal(codeN, EXIT.session);
        assert.equal(outN.text(), "");
        assert.equal(
          errN.text().replaceAll(homeN, "<HOME>"),
          "─ receipt ─────────────────────────────────────────────\n turn     COMPLETED            turn_v7         0.0s\n model    NO RECEIPT\n session  <HOME>/sessions/thr_l4det001.jsonl\n          chain FAILED line 4: unterminated last line\n error    session: chain FAILED line 4: unterminated last line\n exit     5\n",
          "V7 / L4: torn-tail non-TTY stderr byte-identical to main",
        );

        // Torn tail tier-W receipt bytes identical to main
        const homeW = join(dir, "torn_tierw");
        mkdirSync(homeW, { recursive: true });
        const outW = new RecordingOut();
        const errW = new RecordingOut();
        const codeW = await runOneShot(
          makeIo(homeW, engTorn, { stdout: outW, stderr: errW, stdinIsTTY: false }),
          { prompt: "hi", seatId: undefined, json: false, home: homeW, turnIdleMs: 600_000 },
        );
        assert.equal(codeW, EXIT.session);
        assert.equal(outW.text(), "");
        const errWNorm = errW.text().replaceAll(homeW, "<HOME>");
        const rIdx = errWNorm.indexOf("─ receipt ");
        assert.ok(rIdx >= 0);
        assert.equal(
          errWNorm.slice(rIdx),
          "─ receipt ─────────────────────────────────────────────\n turn     \u001b[33mCOMPLETED\u001b[0m            turn_v7         0.0s\n model    \u001b[1;33mNO RECEIPT\u001b[0m\n session  <HOME>/sessions/thr_l4det001.jsonl\n          \u001b[1;31mchain FAILED\u001b[0;31m line 4: unterminated last line\u001b[0m\n\u001b[31m error    session: \u001b[1;31mchain FAILED\u001b[0;31m line 4: unterminated last line\u001b[0m\n exit     \u001b[1;31m5\u001b[0m\n",
          "V7 / L4: torn-tail tier-W receipt bytes identical to main",
        );
      } finally {
        delete process.env.MADC_TEST_TID;
      }

      // (c) Integrity failure stays red `✗ chain FAILED line 4: ...` (kills M66)
      const homeBad = join(dir, "bad_utf8");
      mkdirSync(homeBad, { recursive: true });
      const outB = new RecordingOut();
      const errB = new RecordingOut();
      const codeB = await runOneShot(
        makeIo(homeBad, engBad, { stdout: outB, stderr: errB, stdinIsTTY: false }),
        { prompt: "hi", seatId: undefined, json: false, home: homeBad, turnIdleMs: 600_000 },
      );
      assert.equal(codeB, EXIT.session);
      const rawB = stripStatusClear(errB.text());
      const firstB = stripAnsi(rawB.split("\n")[0] ?? "");
      assert.match(
        firstB,
        /^✗ chain FAILED line 4: /,
        "V7 / M66: integrity failure must stay chain FAILED",
      );
      const errSgr = Style.forDepth("true", false).fgSgr("err");
      assert.ok(errSgr !== null && (rawB.split("\n")[0] ?? "").includes(errSgr));
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
