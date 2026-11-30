/**
 * Tokyo Night full-screen chat (CLI look spec, Founder 2026-10-04).
 *
 * Four regions only: conversation, git side panel, status bar, composer.
 * Green and ✓ are painted only for a verified chain line. A failed turn gets
 * the red line and no green. Open §12 items are not given new copy here.
 */
import type { ServedModel } from "./receipt.ts";
import { sanitizeText } from "./sanitize.ts";
import type { TurnRecord } from "./state.ts";
import {
  type Glyphs,
  glyphsFor,
  middleEllipsize,
  type Role,
  type Style,
  wordWrap,
} from "./style.ts";

export type GitSnapshot =
  | { readonly kind: "not-repo" }
  | { readonly kind: "git-missing" }
  | { readonly kind: "git-timeout" }
  | {
      readonly kind: "repo";
      readonly branch: string;
      readonly hashes: readonly string[];
      readonly ahead: number | null;
      readonly behind: number | null;
    };

/** `~/…` form. A cwd whose info-box row would pass 28 columns takes a middle ellipsis. */
export function displayCwd(cwd: string, home: string): string {
  if (home !== "" && cwd === home) return "~";
  if (home !== "" && cwd.startsWith(`${home}/`)) return `~${cwd.slice(home.length)}`;
  return cwd;
}

/**
 * Remove one anchored, case-sensitive leading `protocol violation: ` prefix (SPEC:528, D-766).
 * Leaves causes without the prefix, inner occurrences, and second occurrences untouched.
 */
export function stripViolationPrefix(message: string): string {
  const prefix = "protocol violation: ";
  return message.startsWith(prefix) ? message.slice(prefix.length) : message;
}

/** `/doctor` starts only when the composer begins with `/` (not after a trim). */
export function doctorCommandStarts(raw: string): boolean {
  if (!raw.startsWith("/")) return false;
  const word = raw.trim().split(/\s+/)[0] ?? "";
  return word === "/doctor";
}

type Cell = { ch: string; role: Role | "plain" };

const PANEL_INNER = 12;

function cells(width: number): Cell[] {
  return Array.from({ length: width }, () => ({ ch: " ", role: "plain" as const }));
}

function put(row: Cell[], col: number, text: string, role: Role | "plain"): void {
  let i = 0;
  for (const ch of text) {
    const at = col + i;
    if (at >= 0 && at < row.length) row[at] = { ch, role };
    i += 1;
  }
}

function encode(row: Cell[], style: Style, surface: "screen" | "bar"): string {
  const bg = style.surfaceBg(surface);
  let out = "";
  let i = 0;
  while (i < row.length) {
    const role = row[i]?.role ?? "plain";
    let j = i + 1;
    while (j < row.length && row[j]?.role === role) j += 1;
    const text = row
      .slice(i, j)
      .map((c) => c.ch)
      .join("");
    if (style.depth === "none" || (style.depth === "16" && role === "plain" && bg === null)) {
      out += text;
    } else {
      const parts: string[] = [];
      if (role !== "plain") {
        const fg = style.fgSgr(role);
        if (fg !== null) parts.push(fg);
      }
      if (bg !== null) parts.push(bg);
      out += parts.length === 0 ? text : `\u001b[${parts.join(";")}m${text}\u001b[0m`;
    }
    i = j;
  }
  return out;
}

function boxTop(title: string, g: Glyphs): string {
  const inner = 14;
  const label = ` ${title} `;
  const rest = Math.max(0, inner - label.length);
  const left = Math.floor(rest / 2);
  const right = rest - left;
  return `${g.boxTopLeft}${g.boxHorizontal.repeat(left)}${label}${g.boxHorizontal.repeat(right)}${g.boxTopRight}`;
}

function boxBottom(g: Glyphs): string {
  return `${g.boxBottomLeft}${g.boxHorizontal.repeat(14)}${g.boxBottomRight}`;
}

function boxRow(content: string, g: Glyphs): string {
  const body =
    content.length >= PANEL_INNER ? content.slice(0, PANEL_INNER) : content.padEnd(PANEL_INNER);
  return `${g.boxVertical} ${body} ${g.boxVertical}`;
}

/** The 7-row git panel. Not-a-repo keeps the box and says the folder isn't a repo. */
export function gitPanelRows(snap: GitSnapshot, g: Glyphs): { text: string; role: Role }[][] {
  const top = boxTop("git", g);
  const bottom = boxBottom(g);
  const rows: { text: string; role: Role }[][] = [];
  const pushPlain = (line: string, marks: { at: number; len: number; role: Role }[]): void => {
    const parts: { text: string; role: Role }[] = [];
    let i = 0;
    const sorted = [...marks].sort((a, b) => a.at - b.at);
    for (const m of sorted) {
      if (m.at > i) parts.push({ text: line.slice(i, m.at), role: "border" });
      parts.push({ text: line.slice(m.at, m.at + m.len), role: m.role });
      i = m.at + m.len;
    }
    if (i < line.length) parts.push({ text: line.slice(i), role: "border" });
    rows.push(parts);
  };
  // Title word sits inside the top rule. Colour the word accent, the rule border.
  const titleAt = top.indexOf("git");
  pushPlain(top, [{ at: titleAt, len: 3, role: "accent" }]);
  if (snap.kind === "not-repo" || snap.kind === "git-missing" || snap.kind === "git-timeout") {
    // Decided sentence (not-repo) and Iris I-6 / I-11 (SPEC:513-514, SPEC:526), wrapped at spaces
    // in the 12-column content area with muted (`dim`) role and blank rows to panel height.
    const phrase =
      snap.kind === "not-repo"
        ? ["the folder", "isn't a", "repo", "", ""]
        : snap.kind === "git-missing"
          ? ["git not", "available", "", "", ""]
          : ["git timed", "out", "", "", ""];
    for (const line of phrase) {
      pushPlain(boxRow(line, g), [{ at: 2, len: line.length, role: "dim" }]);
    }
    pushPlain(bottom, []);
    return rows;
  }
  const branch = snap.branch;
  const branchRoom = 4;
  // Q2 (long branch) is open: clip to the 4-column value, no ellipsis design.
  const branchShown = branch.length <= branchRoom ? branch : branch.slice(0, branchRoom);
  const branchLine = boxRow(`branch  ${branchShown}`, g);
  pushPlain(branchLine, [
    { at: 2, len: 6, role: "dim" },
    { at: 10, len: branchShown.length, role: "bright" },
  ]);
  const hashRows = [snap.hashes[0] ?? "", snap.hashes[1] ?? ""];
  const graph = g.boxVertical;
  const body = [
    hashRows[0] === "" ? "" : `* ${hashRows[0]}`,
    hashRows[0] !== "" && hashRows[1] !== "" ? graph : "",
    hashRows[1] === "" ? "" : `* ${hashRows[1]}`,
    snap.ahead === null || snap.behind === null ? "" : `↑${snap.ahead} ↓${snap.behind}`,
  ];
  body.forEach((line, idx) => {
    const boxed = boxRow(line, g);
    const marks: { at: number; len: number; role: Role }[] = [];
    if (line.startsWith("* ")) {
      marks.push({ at: 2, len: 1, role: "accent" });
      marks.push({ at: 4, len: line.length - 2, role: "fg" });
    } else if (line === graph) {
      marks.push({ at: 2, len: 1, role: "dim" });
    } else if (line.startsWith("↑")) {
      marks.push({ at: 2, len: line.length, role: "dim" });
    }
    void idx;
    pushPlain(boxed, marks);
  });
  pushPlain(bottom, []);
  return rows;
}

function paintParts(
  row: Cell[],
  col: number,
  parts: readonly { text: string; role: Role }[],
): void {
  let at = col;
  for (const p of parts) {
    put(row, at, p.text, p.role);
    at += p.text.length;
  }
}

export type StartupInfo = {
  readonly version: string;
  readonly protocol: string;
  readonly seatId: string;
  readonly model: string;
  readonly cwd: string;
  readonly userHome: string;
  readonly tools: readonly string[];
  readonly skills: readonly string[];
};

function startupLines(
  info: StartupInfo,
  g: Glyphs,
): { parts: { text: string; role: Role }[]; col: number }[] {
  const cwdFull = displayCwd(info.cwd, info.userHome);
  const cwd = cwdFull.length > 18 ? middleEllipsize(cwdFull, 18) : cwdFull;
  const rows: [string, string, Role][] = [
    ["version", `madc ${info.version}`, "bright"],
    ["protocol", info.protocol, "accent"],
    ["seat", info.seatId, "bright"],
    ["model", info.model, "bright"],
    ["cwd", cwd, "bright"],
  ];
  const inner = 30;
  const contentW = 28;
  const topLabel = " madc ";
  const dash = inner - topLabel.length;
  const left = Math.floor(dash / 2);
  const right = dash - left;
  const lines: { parts: { text: string; role: Role }[]; col: number }[] = [];
  lines.push({
    col: 2,
    parts: [
      { text: g.boxTopLeft + g.boxHorizontal.repeat(left), role: "border" },
      { text: topLabel, role: "accent" },
      { text: g.boxHorizontal.repeat(right) + g.boxTopRight, role: "border" },
    ],
  });
  for (const [key, value, role] of rows) {
    const body = `${key.padEnd(8)}  ${value}`.padEnd(contentW).slice(0, contentW);
    const keyEnd = Math.min(8, body.length);
    lines.push({
      col: 2,
      parts: [
        { text: `${g.boxVertical} `, role: "border" },
        { text: body.slice(0, keyEnd), role: "dim" },
        { text: body.slice(keyEnd, 10), role: "dim" },
        { text: body.slice(10), role },
        { text: ` ${g.boxVertical}`, role: "border" },
      ],
    });
  }
  lines.push({
    col: 2,
    parts: [
      {
        text: `${g.boxBottomLeft}${g.boxHorizontal.repeat(inner)}${g.boxBottomRight}`,
        role: "border",
      },
    ],
  });
  lines.push({ col: 2, parts: [] });
  lines.push({
    col: 2,
    parts: [
      { text: g.diamond, role: "accent" },
      { text: " Tools", role: "accent" },
    ],
  });
  for (const tool of info.tools) {
    lines.push({ col: 4, parts: [{ text: tool, role: "dim" }] });
  }
  lines.push({
    col: 2,
    parts: [
      { text: g.hollow, role: "dim" },
      { text: " Skills", role: "dim" },
    ],
  });
  for (const skill of info.skills) {
    lines.push({ col: 4, parts: [{ text: skill, role: "dim" }] });
  }
  return lines;
}

function toolArgument(argument: string): string {
  if (argument === "") return "";
  try {
    const parsed: unknown = JSON.parse(argument);
    if (typeof parsed === "string") return parsed;
    if (parsed !== null && typeof parsed === "object") {
      const values = Object.values(parsed as Record<string, unknown>)
        .filter((v): v is string => typeof v === "string")
        .join(" ");
      if (values !== "") return values;
    }
    return argument;
  } catch {
    return argument;
  }
}

export type VerdictPaint = { readonly text: string; readonly role: "ok" | "err" | "warn" };

/**
 * One verdict line for a settled turn (D-503, D-508, D-756 §3.1, SPEC §6.2, §13, §13.1).
 * Green only when the verify passed, the last turn.end named this turn, and the turn is not a
 * failure. A failed turn returns only red. Revoked turns keep the red text already stored on them
 * (Q4's redraw was not redesigned).
 */
export function verdictOf(turn: TurnRecord, g: Glyphs, verifying: boolean): VerdictPaint | null {
  // Row 1: revoked
  if (turn.revoked) {
    const stored = turn.unverified ?? "chain FAILED";
    return { text: `${g.cross} ${stored}`, role: "err" };
  }
  // Row 2: status === "running" and the turn has not ended
  if (turn.status === "running" && turn.endTime === null) return null;
  // Row E: turn.stopCause !== null (sub-rows E1–E6, first match wins)
  const cause = turn.stopCause ?? null;
  if (cause !== null) {
    // E1
    if (turn.verify?.kind === "failed" && turn.verify.failureKind === "torn-tail") {
      return {
        text: `${g.warn} torn tail at line ${turn.verify.line}: crash residue, not tamper`,
        role: "warn",
      };
    }
    // E2
    if (turn.verify?.kind === "failed") {
      return {
        text: `${g.cross} chain FAILED line ${turn.verify.line}: ${turn.verify.reason}`,
        role: "err",
      };
    }
    // E3
    if (cause.kind === "idle-timeout") {
      return {
        text: `${g.cross} timeout: no engine message for ${cause.ms} ms`,
        role: "err",
      };
    }
    // E4
    if (cause.kind === "interrupt-unanswered") {
      return {
        text: `${g.cross} interrupt not answered in 2 s · engine stopped`,
        role: "err",
      };
    }
    // E5: violation after the chain recorded this turn's end (Iris I-9, SPEC:516, SPEC:528, D-766)
    if (turn.verify?.kind === "verified" && turn.unverified === null) {
      const msg = sanitizeText(stripViolationPrefix(cause.message));
      return {
        text: `${g.cross} protocol violation after the turn ended: ${msg}`,
        role: "err",
      };
    }
    // E6: violation otherwise (SPEC:298 / SPEC:294)
    return {
      text: `${g.cross} engine exited · turn not recorded as ended`,
      role: "err",
    };
  }
  // Row 3: engine gone (Iris I-4 settled: exact SPEC:294 line, not the stored cause)
  if (turn.status === "unknown") {
    return { text: `${g.cross} engine exited · turn not recorded as ended`, role: "err" };
  }
  // Row 4: verify failed, torn tail
  if (turn.verify?.kind === "failed" && turn.verify.failureKind === "torn-tail") {
    return {
      text: `${g.warn} torn tail at line ${turn.verify.line}: crash residue, not tamper`,
      role: "warn",
    };
  }
  // Row 5: verify failed (integrity)
  if (turn.verify?.kind === "failed") {
    return {
      text: `${g.cross} chain FAILED line ${turn.verify.line}: ${turn.verify.reason}`,
      role: "err",
    };
  }
  // Rows 6 & 7: failed turn or error item (Iris I-1 settled: `✗ error` when no error item)
  const errorItem = turn.items.find((i) => i.kind === "error");
  if (turn.status === "failed" || errorItem !== undefined) {
    if (errorItem !== undefined && errorItem.kind === "error") {
      const code = errorItem.code === undefined ? "" : ` ${errorItem.code}`;
      return { text: `${g.cross} error${code} ${errorItem.message}`, role: "err" };
    }
    return { text: `${g.cross} error`, role: "err" };
  }
  // Row 8: verifying
  if (turn.verify === null && verifying) {
    return { text: `${g.warn} seq ? · UNVERIFIED yet`, role: "warn" };
  }
  // Row 9a: answered interrupt whose per-turn verify hit 30000 ms bound (Iris I-3, SPEC:510)
  if (turn.status === "interrupted" && turn.verify?.kind === "interrupted") {
    return {
      text: `${g.warn} interrupted · UNVERIFIED: verify did not finish in 30000 ms`,
      role: "warn",
    };
  }
  // Row 9: answered interrupt (D-503)
  if (turn.status === "interrupted") {
    return { text: `${g.warn} interrupted`, role: "warn" };
  }
  // Row 10: per-turn verify hit 30000 ms bound (Iris I-7, SPEC:292, SPEC:530)
  if (turn.verify?.kind === "interrupted") {
    return { text: `${g.warn} UNVERIFIED: verify did not finish in 30000 ms`, role: "warn" };
  }
  // Row 11: verified, clean, completed
  if (turn.verify?.kind === "verified" && turn.unverified === null && turn.status === "completed") {
    const head = turn.verify.headHash.slice(0, 12);
    return {
      text: `${g.check} seq ${turn.verify.seq} · head ${head} · chain VERIFIED`,
      role: "ok",
    };
  }
  // Row 12: verified, unverified reason set
  if (turn.verify?.kind === "verified" && turn.unverified !== null) {
    const head = turn.verify.headHash.slice(0, 12);
    return {
      text: `${g.warn} seq ${turn.verify.seq} · head ${head} · UNVERIFIED: ${turn.unverified}`,
      role: "warn",
    };
  }
  // Row 13: otherwise
  return null;
}

type Rich = { parts: { text: string; role: Role }[]; col: number };

function transcriptLines(
  turns: readonly TurnRecord[],
  g: Glyphs,
  wrap: number,
  verifying: boolean,
): Rich[] {
  const lines: Rich[] = [];
  turns.forEach((turn, index) => {
    if (index > 0) {
      lines.push({ col: 2, parts: [{ text: g.boxHorizontal.repeat(3), role: "dim" }] });
    }
    const user = turn.userText ?? "";
    if (user !== "") {
      const wrapped = wordWrap(user, Math.max(8, wrap));
      wrapped.forEach((text, i) => {
        lines.push({
          col: i === 0 ? 2 : 4,
          parts:
            i === 0
              ? [
                  { text: g.prompt, role: "accent" },
                  { text: " ", role: "fg" },
                  { text, role: "fg" },
                ]
              : [{ text, role: "fg" }],
        });
      });
      lines.push({ col: 2, parts: [] });
    }
    const agent = turn.items.find((i) => i.kind === "agentMessage");
    const agentText =
      agent !== undefined && agent.kind === "agentMessage"
        ? agent.text
        : turn.status === "running"
          ? (turn.deltaText ?? "")
          : "";
    if (agentText !== "") {
      const wrapped = wordWrap(agentText, Math.max(8, wrap));
      wrapped.forEach((text, i) => {
        lines.push({
          col: i === 0 ? 2 : 4,
          parts:
            i === 0
              ? [
                  { text: g.hollow, role: "dim" },
                  { text: " ", role: "fg" },
                  { text, role: "fg" },
                ]
              : [{ text, role: "fg" }],
        });
      });
    }
    for (const item of turn.items) {
      if (item.kind !== "toolCall") continue;
      const arg = toolArgument(JSON.stringify(item.arguments ?? ""));
      const failed = turn.items.some(
        (r) => r.kind === "toolResult" && r.callId === item.id && r.isError,
      );
      const role: Role = failed ? "err" : "fg";
      const text = `${item.name}${arg === "" ? "" : ` ${arg}`}`;
      lines.push({
        col: 6,
        parts: [
          { text: g.boxVertical, role },
          { text: " ", role },
          { text, role },
        ],
      });
    }
    const verdict = verdictOf(turn, g, verifying && index === turns.length - 1);
    if (verdict !== null) {
      lines.push({ col: 2, parts: [] });
      const wrapped = wordWrap(verdict.text, Math.max(8, wrap));
      wrapped.forEach((text, i) => {
        lines.push({
          col: i === 0 ? 2 : 4,
          parts: [{ text, role: verdict.role }],
        });
      });
    }
  });
  return lines;
}

export type StatusInput = {
  readonly seatId: string;
  readonly phase:
    | "launching"
    | "idle"
    | "turn"
    | "verifying"
    | "chain-failed"
    | "torn-tail"
    | "engine-stopped"
    | "session-start-failed";
  readonly turns: readonly TurnRecord[];
  readonly turnSeconds: number;
  readonly totalSeconds: number;
  readonly requestedModel: string | null;
  readonly servedModel: string | null;
  /** True when a seat error from `thread/start` is pending (§3.2 row 1, §3.4). */
  readonly seatError?: boolean;
};

/** Status center (D-503, D-514, D-756 §3.2). `ready` is accent, never green. Never returns null. */
export function statusCenter(input: StatusInput): { word: string; role: Role } {
  switch (input.phase) {
    case "turn":
      return { word: "streaming", role: "accent" };
    case "verifying":
      return { word: "verifying…", role: "dim" };
    case "chain-failed":
      return { word: "chain failed", role: "err" };
    case "engine-stopped": {
      const last = input.turns[input.turns.length - 1];
      if (last?.stopCause?.kind === "violation") return { word: "error", role: "err" };
      return { word: "engine stopped", role: "err" };
    }
    case "session-start-failed":
      return { word: "session start failed", role: "err" };
    case "torn-tail":
      return { word: "unverified", role: "warn" };
    default: {
      // 1: pending seat error from thread/start
      if (input.seatError === true) return { word: "error", role: "err" };
      // 2: no turns
      const last = input.turns[input.turns.length - 1];
      if (last === undefined) return { word: "ready", role: "accent" };
      // 3: revoked
      if (last.revoked) return { word: "chain failed", role: "err" };
      // 4: stopCause violation
      if (last.stopCause?.kind === "violation") return { word: "error", role: "err" };
      // 5: stopCause idle-timeout or interrupt-unanswered
      if (
        last.stopCause?.kind === "idle-timeout" ||
        last.stopCause?.kind === "interrupt-unanswered"
      ) {
        return { word: "engine stopped", role: "err" };
      }
      // 6: failed, unknown, or running after end
      if (last.status === "failed" || last.status === "unknown" || last.status === "running") {
        return { word: "error", role: "err" };
      }
      // 6a: interrupted with verify deadline (Iris I-3, SPEC:510)
      if (last.status === "interrupted" && last.verify?.kind === "interrupted") {
        return { word: "unverified", role: "warn" };
      }
      // 7: interrupted
      if (last.status === "interrupted") return { word: "interrupted", role: "warn" };
      // 8: verified, completed, unverified === null
      if (
        last.verify?.kind === "verified" &&
        last.status === "completed" &&
        last.unverified === null
      ) {
        return { word: "ready", role: "accent" };
      }
      // 9: otherwise (unverified reason set, verify deadline, or verify could not run)
      return { word: "unverified", role: "warn" };
    }
  }
}

/** Model slot. Requested is labeled until a servedModel receipt exists. */
export function modelSlot(requested: string | null, served: string | null): string {
  if (served !== null && served !== "") return served;
  if (requested !== null && requested !== "") return `requested ${requested}`;
  return "";
}

export type TokyoFrameInput = {
  readonly width: number;
  readonly height: number;
  readonly startup: StartupInfo | null;
  readonly turns: readonly TurnRecord[];
  readonly verifying: boolean;
  readonly git: GitSnapshot;
  readonly status: StatusInput;
  readonly composer: string;
  readonly composerRole: Role;
  readonly notes: readonly Rich[];
  readonly style: Style;
};

export function renderTokyoFrame(input: TokyoFrameInput): string[] {
  const width = input.width;
  const height = input.height;
  if (width < 80 || height < 24) {
    const msg = `terminal too small · need 80×24 · now ${width}×${height}`;
    const pad = Math.max(0, Math.floor((Math.max(width, msg.length) - msg.length) / 2));
    const grid = Array.from({ length: Math.max(height, 1) }, () =>
      cells(Math.max(width, msg.length)),
    );
    const mid = Math.floor((grid.length - 1) / 2);
    const row = grid[mid];
    if (row !== undefined) put(row, pad, msg, "warn");
    return grid.map((r) => encode(r, input.style, "screen"));
  }
  const g = glyphsFor(input.style.ascii);
  const grid: Cell[][] = Array.from({ length: height }, () => cells(width));
  const convRight = width - 22;
  const wrap = width - 26;
  const content: Rich[] = [];
  if (input.startup !== null) content.push(...startupLines(input.startup, g));
  content.push(...transcriptLines(input.turns, g, wrap, input.verifying));
  content.push(...input.notes);
  const viewH = height - 3;
  let visible: Rich[] = [];
  if (input.startup !== null && input.turns.length > 0) {
    const startup = startupLines(input.startup, g);
    const rest = content.slice(startup.length);
    const room = Math.max(0, viewH - startup.length);
    const tail = rest.length > room ? rest.slice(rest.length - room) : rest;
    visible = [...startup.slice(0, viewH), ...tail];
  } else if (content.length > viewH) {
    visible = content.slice(content.length - viewH);
  } else {
    visible = content;
  }
  visible.forEach((line, i) => {
    const row = grid[i + 1];
    if (row === undefined) return;
    let col = line.col;
    for (const p of line.parts) {
      const room = convRight - col;
      if (room <= 0) break;
      const text = p.text.length > room ? p.text.slice(0, room) : p.text;
      put(row, col, text, p.role);
      col += text.length;
    }
  });
  const panel = gitPanelRows(input.git, g);
  for (let i = 0; i < panel.length && i < 7; i++) {
    const row = grid[i + 1];
    const parts = panel[i];
    if (row === undefined || parts === undefined) continue;
    paintParts(row, width - 20, parts);
  }
  const bar = grid[height - 2];
  const composer = grid[height - 1];
  if (bar !== undefined) {
    for (const c of bar) c.role = "plain";
    const center = statusCenter(input.status);
    put(bar, 2, "seat", "dim");
    put(bar, 8, input.status.seatId, "fg");
    const leftUsed = 8 + input.status.seatId.length;
    const time = `${input.status.turnSeconds.toFixed(1)}s / ${input.status.totalSeconds.toFixed(1)}s`;
    const word = center?.word ?? "";
    const end = width - 2;
    let model = modelSlot(input.status.requestedModel, input.status.servedModel);
    const reserved = leftUsed + 2 + word.length + 2 + time.length + 2;
    const modelRoom = Math.max(0, end - reserved);
    if (model.length > modelRoom) model = modelRoom === 0 ? "" : model.slice(0, modelRoom);
    const right = model === "" ? time : `${time}  ${model}`;
    const rightAt = Math.max(leftUsed + 1, end - right.length);
    put(bar, rightAt, right, "fg");
    if (center !== null && word !== "") {
      const freeStart = leftUsed + 1;
      const freeEnd = rightAt - 1;
      let at = Math.floor((width - word.length) / 2);
      if (at < freeStart) at = freeStart;
      if (at + word.length > freeEnd) at = Math.max(freeStart, freeEnd - word.length);
      if (at >= freeStart && at + word.length <= freeEnd) put(bar, at, word, center.role);
    }
  }
  if (composer !== undefined) {
    put(composer, 2, g.prompt, "accent");
    put(composer, 4, input.composer, input.composerRole);
  }
  return grid.map((row, i) => encode(row, input.style, i === height - 2 ? "bar" : "screen"));
}

export type { Rich, ServedModel };
