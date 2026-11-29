# PIN (proposed): M0 Omarchy CLI, D-756 fix: git panel from a stored snapshot (startup + turn end only), turn-end / status words per D-503 and SPEC §6.2, the engine stop on a protocol violation (D-760), and the `-p` torn-tail line (D-761)

*Surface Architect · 2026-11-29 · Venue: `MADVenturesLLC/MADC` · Status: **proposed until the Founder merges this PR**. Per `docs/plan/README.md:5-9` this file is a draft while proposed; once merged it is frozen and changes only by `Amended by` pointer lines and new files. Build pin for a CLI code fix. Binding only from a Founder merge by exact head SHA. Agents do not merge. The builder builds only on Michael's own go (D-756).*

*Revision 2 (2026-11-29): folds Argus's pre-check of `ea10750` (`/workspace/madc-reviews/precheck-d756-pin-ea10750.md`: M1–M5, L1–L9, I1–I7, A-1, A-2), Michael's rulings D-760 and D-761, and Iris's settled answers I-1, I-4, I-5.*

**Read at:** `main` @ **`e3ada808fbeb1756afff2787cfbc0ba56a254719`** (PR #82 merge, M3-A4; re-checked with `git fetch` for this revision). Every `file:line` below is at that SHA unless another SHA is named. `packages/cli/src/app/tokyo.ts` was last changed by `d763070` (2026-10-05); nothing after it touches the CLI files cited here.

**Ledger** (`/workspace/madc-ledger/LEDGER.md`, Clio; box sha256 `2ce96b73ffe4fd4e21b515fd24b91a05c783220c34eb5227da2bc225b3aaeb83` at this revision): **D-756** (ruling, `:265`), **D-760** (ruling, `:267`), **D-761** (ruling, `:268`), **D-762** (interpretation, needs confirmation, `:269`), **D-502** (`:167`), **D-503** (`:168`), **D-506** (`:169`), **D-507** (`:170`), **D-508** (`:171`), **D-510** (`:173`), **D-511** (`:174`), **D-515** (`:176`), section **C27** (`:1056-1063`, resolved by D-756). D-758 / D-759 (`:795-796`) are the open-risk rows that D-760 / D-761 decided.

**Short names:**
- `SPEC` = `docs/plan/sources/DESIGN-SPEC-omarchy-git-panel.md` (Iris Omarchy draft approved 2026-10-05; sha256 `4756f4777646fbf5fe9deb65fe4ad8705347ec529f325f073c25a3f2b6234ad5`, verified at `e3ada80`).
- `OMARCHY` = `docs/plan/PIN-madc-M0-design-omarchy-git-panel.md` (merged by PR #56 at `49d4c17`; sha256 `73346b12…3b75` at `e3ada80`). OMARCHY line numbers below are `e3ada80`'s; this PR inserts two lines after `OMARCHY:3` (a blank line and the pointer), so on this PR's head every OMARCHY line from `:4` on is two lines lower.
- `REV62` = `docs/plan/sources/DESIGN-SPEC-witness-rev6.2.md` (sha256 `9b575b87…b462fd`; same bytes as Iris's on-box `/workspace/madc-design/DESIGN-SPEC.md`).
- `ERR1` = `docs/plan/PIN-madc-M0-cli-erratum-1.md`.
- `tokyo` = `packages/cli/src/app/tokyo.ts`; `app` = `packages/cli/src/app/app.ts`; `launch` = `packages/cli/src/app/launch.ts`; `oneshot` = `packages/cli/src/oneshot.ts`.

**Authority:**
- **D-756** (Michael, Clio 1:1 2026-11-28 10:13 PM ET, msg t44u, own word **"Fix"**): fix the code to match D-502 and D-503; do not supersede them. Owed: this Surface CLI pin, then a build once Michael gives the go himself.
- **D-760** (Michael, Clio 1:1 2026-11-29 12:12 PM ET, "i agre with surface"): in this act the app stops the engine on a protocol violation, reusing the existing engine-stop teardown, bounded, with failure rows, a test and a mutation (§3.5).
- **D-761** (same message): in this act `madc -p` shows a torn tail separately in the human line only; `--json` `session.chain` stays `"failed"`; any `--json` change needs its own ruling (§3.6).
- **D-502**: "git refresh once at startup and once at each turn end (after the verdict line); never on paint, never mid-stream, no keypress refresh in this look." Same text: SPEC:159, OMARCHY:61.
- **D-503**: status-bar center `unverified` (yellow) for UNVERIFIED / torn tail / verify-timeout; `interrupted` (yellow) for an answered interrupt; `error` (red) for seat / protocol / `error` items and any failed turn that isn't `chain failed`. Turn-end lines keep SPEC §6.2; interrupt glyph `▲ interrupted` (yellow). `NOT STARTED` / `UNKNOWN` / `INPROGRESS` verbatim in the exit receipt only. Same text: SPEC:285, OMARCHY:63-75.
- **Iris, settled answers** (PR Issues room, 2026-11-29 ~12:15 PM ET, answering this pin's I-1..I-6 at `ea10750`; checked against the approved Omarchy draft sha256 `4756f477…34ad5`; recorded by Clio in D-762 `:269` as "I-1, I-4, I-5 she says are settled by the approved Omarchy draft"): **I-1** a failed turn with no error body draws `✗ error` in red with status `error` (the SPEC §6.2 error shape with both optional parts omitted); **I-4** the app engine-gone line is the exact SPEC:294 line `✗ engine exited · turn not recorded as ended`, not the stored cause; **I-5** no panel state before the startup read; keep the held first paint. Folded in §3.1, §2.3.
- Iris's I-2, I-3 and I-6 proposals are **not** folded: D-762 records them as waiting on Michael's okay in Iris's chat. Those rows stay unbuilt (§9).
- Apart from Iris's settled answers above, this pin makes **no design call**. Rows not settled by D-503 / SPEC §6.2 / Iris are marked **IRIS** and listed in §9.

**Vehicle:** new file. It amends OMARCHY only by adding the turn-end words I-1 settles that SPEC §6.2 does not spell out (`✗ error` with both optional parts omitted, §3.1 row 7) and the violation line for a turn whose end the chain did record (§3.1 row E4). So this PR adds one `Amended by` pointer line under `OMARCHY:3` (README:5-9, COPILOT-PATTERNS 20; Argus A-1). `OMARCHY:3` itself is not edited. The PR also touches `docs/plan/README.md` (one new index row, and the OMARCHY row's status, §8).

---

## 1. What is wrong on `main` today (verified at `e3ada80`)

| Ledger | Rule | Code at `e3ada80` |
| --- | --- | --- |
| D-506 | D-502: never on paint | `app:331` calls `readGitPanel(this.#banner.cwd, this.#now())` inside `#frame()` (`app:269-346`), and `paint()` (`app:348-360`) calls `#frame()`. `paint()` runs on the 200 ms tick (`app:440-450`), on every key and on every engine event. `readGitPanel` (`tokyo:94-101`) caches for 200 ms (`tokyo:95`, cache object `tokyo:37-41`), then runs `readGitPanelNow` (`tokyo:104-127`): up to four synchronous `execFileSync("git", …)` calls (`tokyo:77`), each with `timeout: 1500` (`tokyo:80`) and the default kill signal (SIGTERM), waiting for the child to exit. A slow repo or a held git lock blocks the event loop (input, signals, engine messages) up to about 6 s per refresh, and a child that ignores SIGTERM blocks it with no bound. |
| D-508 | D-503: `error` for a failed turn that isn't `chain failed` | `tokyo:415` returns `✗ chain FAILED` for a failed turn with no `error` item. `oneshot:920-921` prints `✗ chain FAILED` for every `-p` verdict that falls through (turn failed, chain not failed). |
| D-507 | D-503 + SPEC §6.2 | `oneshot:917-918` prints `✗ engine exited · turn not recorded as ended` for **every** nonzero `-p` exit that is not a turn or chain failure (`oneShotVerdict`, `oneshot:929-938`, maps all of them to `kind: "exit"`, `oneshot:937`), including usage (2), provider (4), session `-32009` (5), and an engine that exited **after** the turn was recorded as ended (`oneshot:707-719`). The line drops the error code and cause and can be false. |
| D-503 (status) | `unverified` / `interrupted` / `error` words | `statusCenter` (`tokyo:547-580`) returns **no word** (`null`) for: phase `torn-tail` (`tokyo:559-560`); and, in the idle default branch (`tokyo:561-578`), a last turn that is revoked, `failed`, `unknown`, `interrupted`, or has `unverified !== null` (`tokyo:564-571`), and for a completed turn with no passing verify (`tokyo:577`). A seat error on `thread/start` is stored in `seatError` (`app:982`) but never drawn, so the bar says `ready` (`tokyo:563`). |
| D-503 (glyph) | `▲ interrupted` | `tokyo:438` returns the bare word `interrupted` with no glyph. For an answered in-app interrupt the app sets `turn.unverified = "interrupted"` (`app:1324`), so a passing verify reaches `tokyo:430-436` first and draws `▲ seq <S> · head <12> · UNVERIFIED: interrupted`. |
| SPEC:295 (idle timeout) | `✗ timeout: no engine message for <ms> ms`, red, status `engine stopped` | The idle deadline (`app:1045-1055`) records exit 3 and `turn.unverified = "timeout: …"`, then soft-interrupts. If the engine answers, `#interruptFlow` overwrites `status` / `unverified` with `"interrupted"` (`app:1322-1324`), the engine is **not** stopped, and the phase settles to `idle` (`app:833-836`): the turn draws `▲ seq … UNVERIFIED: interrupted`. REV62:1034 (IQW-3) already requires the stop (`turn/interrupt`, 2 s grace, stdin closed, kill after 1 s, verify after exit, then `engine stopped`). If the engine does not answer, `app:1314-1315` overwrites the timeout reason with the unanswered-interrupt reason. |
| D-760 / SPEC:298 (violation) | engine stops; drawn "same as engine exited"; status `error` | Both violation exits of `#runTurn` (`app:1244-1247`, `app:1267-1271`) return `"violation"` after `cancelWaiters()` (`app:1243`) without stopping the engine. `turn.status` stays `"running"`; `verdictOf` returns `null` (`tokyo:392`), so no line is drawn; the phase settles to `idle`. |
| D-761 / SPEC:293 (`-p` torn tail) | torn tail is yellow, not chain FAILED | `verifyThread` (`oneshot:965-994`) maps every failed verify to `chain: "failed"` (`oneshot:973-974`) and drops `v.kind`, so the `-p` line draws `✗ chain FAILED line N: …` for a torn tail. |
| I-4 (engine gone) | exact SPEC:294 line | `tokyo:393-396` draws `✗ ${turn.unverified}`; `#engineGone` always stores a cause (`app:963`, e.g. `engine exited (code 1)` from `app:726`), so the exact SPEC line is almost never drawn. |

D-510 (the merged #54 body says Q1/Q10 "not implemented") is historical. Clio marks D-510 resolved only when a merged build PR removes the Q1 (200 ms refresh) and Q10 (placeholder words) items.

---

## 2. Scope

### 2.1 Git snapshot (D-502 / D-506)

1. The app keeps **one in-memory git snapshot** (`GitSnapshot`, shape unchanged, `tokyo:20-28`).
2. The snapshot is refreshed **only** at:
   - **startup**: once, in `WitnessApp.start()` (`app:436-453`), and `start()` resolves only after it settles (§2.3);
   - **turn end**: once per `turn/start` the app sent, after that turn's verdict line is painted (§2.4).
   No other event refreshes it. Not paint, not the 200 ms tick, not a key (including `Ctrl-B`, `Tab`, `Esc`, typing, `Enter`), not a resize (`app:1571-1573`), not `/new` (`app:645-660`), not an engine restart (`app:691-708`), not `/doctor`, not a seat error or a session-start failure (no `turn/start` was sent, so no turn end). The rulings name no other refresh event.
3. **Paint only reads the snapshot.** `#frame()` passes the stored snapshot as `TokyoFrameInput.git` (`tokyo:595`). Nothing reached from `paint()` / `#frame()` / `renderTokyoFrame` (`tokyo:603-689`) / `gitPanelRows` (`tokyo:201-262`) may spawn a process or touch the filesystem.
4. The git reader moves out of `tokyo.ts` into its own module (suggested `packages/cli/src/app/git-snapshot.ts`). After the change `tokyo.ts` imports nothing from `node:child_process` or `node:fs` (today `tokyo:8`).
5. The reader runs git **asynchronously** (`execFile` / `spawn`, never `execFileSync` / `spawnSync`), so input, signals and engine messages keep flowing while git runs.

### 2.2 Order of reads in one refresh (kept)

Every existing step of `readGitPanelNow` (`tokyo:104-127`) is kept, in the same order, with the same arguments and parsing:

| # | Step | Kept from |
| --- | --- | --- |
| 1 | `git rev-parse --is-inside-work-tree`; anything but the exact trimmed output `true` → `{ kind: "not-repo" }`, and the refresh stops (no further commands) | `tokyo:105-106` |
| 2 | `git rev-parse --abbrev-ref HEAD`; `null` → `""` | `tokyo:107` |
| 3 | `git log -2 --abbrev=6 --format=%h`; split on `\n`, trim, drop empty, keep at most 2 | `tokyo:108-113` |
| 4 | `git rev-list --left-right --count HEAD...@{upstream}`; split on whitespace; both parts finite numbers → `ahead` / `behind`, else both `null` | `tokyo:114-125` |
| 5 | result `{ kind: "repo", branch, hashes, ahead, behind }` | `tokyo:126` |

Every command keeps: `cwd` = `this.#banner.cwd` (`app:331`); the child environment from `panelGitEnv()` (`tokyo:66-73`), i.e. the ambient environment minus every key in `GIT_REPO_OVERRIDE_KEYS` (`tokyo:51-64`) and every `GIT_CONFIG_*` key, plus `GIT_TERMINAL_PROMPT=0` (`tokyo:68`); stdin ignored, stdout piped, stderr ignored (`tokyo:81`); output trimmed (`tokyo:83`); UTF-8 decoding (`tokyo:79`); any error → `null` (`tokyo:84-86`). The timeout stays 1500 ms per command, but how it ends a command changes (§4.1, §5 Changed).

Rendering is unchanged: `gitPanelRows` (`tokyo:201-262`) including the not-repo sentence (`tokyo:220-228`) and the Q2 4-column branch clip (`tokyo:229-232`, Q2 still open).

### 2.3 Startup

Order inside `start()` (existing steps `app:437-452` listed, new steps marked):

1. Enter the alternate screen, hide the cursor (`app:437`). Kept.
2. Raw mode on (`app:438`). Kept.
3. `bannerExpanded` from the row count (`app:439`). Kept.
4. **New:** run the startup refresh and **await it** (result or §4.1 deadline). Until it settles, `paint()` writes nothing. Keys (wired before `start()` at `launch:270-271`), signals and the quit flow keep working in that window; state they change is drawn by the first paint.
5. Start the 200 ms tick (`app:440-451`). Kept. Its body is unchanged; its `paint()` reads the snapshot only.
6. First paint (`app:452`). Kept.
7. `start()` resolves. **Pinned:** it resolves only after step 4 settled and step 6 ran, as it does today (today the synchronous read runs inside the first paint, before `start()` returns).

Why this order:
- The launch doctor, and with it the `madc "<text>"` first prompt, start only when `start()` resolves (`launch:272-288`: `app.start().then(() => collectDoctor(…).then(… app.onFirstPrompt()))`). Sends are gated by `#doctorRunning` (set `true` at `app:227`, checked by `onFirstPrompt` at `app:539` and by `#onEnter` at `app:550`), not by a paint. Awaiting the refresh inside `start()` keeps today's order: doctor and first prompt after the first git read. So the startup refresh can never overlap a turn and never runs mid-stream.
- Iris I-5 (settled): no panel state before the startup read lands; the held first paint keeps the look and today's worst case, without blocking the event loop.

### 2.4 Turn end

The post-turn block of `#send` (`app:796-839`), every existing step in order, new step marked:

1. `await this.#runTurn(...)` (`app:796`). Kept. (The engine stops of §3.5 and §3.7 run inside `#runTurn`, before it returns.)
2. `if (this.#quit !== null) return;` (`app:797`). Kept. A quit owns the rest: **no** turn-end refresh.
3. `turn.endTime = this.#now()` (`app:798`). Kept.
4. Outcome → `turn.status` / `turn.exitCode` (`app:799-812`). Kept.
5. `phase = "verifying"`; paint (`app:814-816`). Kept.
6. Read-only verify and `#applyVerify` (`app:817-825`). Kept.
7. Phase settle: chain-failed / torn-tail stand, else engine-stopped after an in-turn engine stop, else idle (`app:830-837`). Kept; the flag it reads (`#engineStoppedAfterInterrupt`, `app:833`) is now also set by the §3.5 and §3.7 stops (the builder may rename it, e.g. `#engineStoppedInTurn`; every reader keeps its meaning: `app:833`, `app:1419`, reset at `app:704`).
8. `#streamSeconds = null`; paint (`app:838-839`). Kept. This paint draws the verdict line.
9. **New:** start the turn-end refresh. Fire-and-forget from `#send`'s point of view; `#send` returns without awaiting it. When it settles with an applicable result (§4.4) the snapshot is replaced and the app paints once.

This runs for every outcome that reaches step 8: `completed`, `failed`, `interrupted`, `timeout`, `violation`, `engine-gone`, and after a chain-failed or torn-tail verify. Exactly one refresh per turn end.

### 2.5 Words and engine stops (D-503 / D-507 / D-508 / D-760 / D-761)

The words come from SPEC §6.1 (`SPEC:268-281`), SPEC §6.2 (`SPEC:283-306`) and Iris's settled I-1 / I-4. §3 lists every row this pin changes; every other row stays byte-for-byte as it is. The one kept divergence from SPEC §6.2 is listed (§3.1 row 10, §9 I-7).

---

## 3. Words and stops

`g.check` / `g.warn` / `g.cross` are `✓` / `▲` / `✗`, or `v` / `!` / `x` in ASCII mode (`packages/cli/src/app/style.ts:164-166`, `:193-195`). Colours by role: `ok` green, `warn` yellow, `err` red. "Exact" means the whole line, glyph included.

### 3.0 New per-turn field: `stopCause`

`TurnRecord` (`packages/cli/src/app/state.ts:20-46`) gains `stopCause`, initially `null`, set once and never cleared or overwritten for that turn (first writer wins):

| Value | Set at | Meaning |
| --- | --- | --- |
| `{ kind: "idle-timeout", ms }` | the idle deadline, `app:1045-1055`, before `softInterrupt` (`ms` = the configured `deadline`, as in `app:1050`) | the app's idle deadline fired |
| `{ kind: "interrupt-unanswered" }` | the unanswered-grace branch, `app:1303-1320`, before the close at `app:1317` | the 2 s interrupt grace ran out |
| `{ kind: "violation", message }` | both violation exits of `#runTurn`: `app:1244-1247` (`message` = `err.message`, as stored at `app:1246`) and `app:1267-1271` (`message` = `this.#errorMessage(err)`, as recorded at `app:1269`) | a protocol violation ended the turn |

Why a new field: `turn.unverified` is rewritten by `#interruptFlow` (`app:1315`, `app:1324`) and by `#applyVerify` (`app:857`, `:872`, `:883`, `:937`, `:952`), so it cannot carry the cause to the turn-end line (Argus M2, M3). Every existing write to `turn.unverified` is **kept** (the receipt and existing tests read it, e.g. `packages/cli/src/app/app.test.ts:1803`, `:1966`). `stopCause` is display state only: it is not in the receipt, `--json` or any exit code.

### 3.1 App turn-end line: `verdictOf` (`tokyo:387-440`)

New order of the branches. Every existing branch is listed:

| # | Condition | Line | Role | vs `e3ada80` |
| --- | --- | --- | --- | --- |
| 1 | `turn.revoked` | `${g.cross} ${turn.unverified ?? "chain FAILED"}` | err | Kept (`tokyo:388-391`). Revoked redraw is Q4, open; not touched. **Known exception:** an earlier turn revoked by R-b (`app:879-882`) keeps `unverified = null` from its clean verify (`app:937`), so it draws a bare `✗ chain FAILED`. These are kept words; any other words for it are Q4 / §9 I-8. |
| 2 | `status === "running"` and the turn has not ended | none | — | Kept (`tokyo:392`). |
| E | `turn.stopCause !== null` | sub-rows E1–E5, first match wins | — | **New** (replaces the ea10750 row 2a). |
| E1 | … and verify failed, `failureKind === "torn-tail"` | `${g.warn} torn tail at line <N>: crash residue, not tamper` | warn | Same words as row 4 (SPEC:293 yellow). |
| E2 | … and verify failed | `${g.cross} chain FAILED line <N>: <reason>` | err | Same words as row 5. |
| E3 | … and `kind === "idle-timeout"` | `${g.cross} timeout: no engine message for <ms> ms` | err | **New**, SPEC:295 exact. Today `▲ seq … UNVERIFIED: interrupted` (answered) or the unanswered line (not answered). Idle timeout wins over the unanswered-interrupt line because the timeout caused that interrupt (REV62:1034 IQW-3: "It then shows `╳ timeout …`"). |
| E4 | … and `kind === "interrupt-unanswered"` | `${g.cross} interrupt not answered in 2 s · engine stopped` | err | Kept words (today drawn through `turn.unverified`, `app:1315`, `tokyo:393-396`); SPEC:296 exact. |
| E5 | … and `kind === "violation"` and the chain recorded this turn's end (`verify.kind === "verified"` and `unverified === null`, which `#applyVerify` sets only when the last `turn.end` names this turn, `app:937`; otherwise `app:951-953` leaves it non-null) | `${g.cross} ${stopCause.message}` | err | **New.** "turn not recorded as ended" would be false here (Argus M3 b). Uses the existing stored-cause pattern of `tokyo:394`. Amends OMARCHY (see Vehicle); Iris may refine (§9 I-9). |
| E6 | … and `kind === "violation"` otherwise | `${g.cross} engine exited · turn not recorded as ended` | err | **New**; SPEC:298 "same as engine exited" → SPEC:294 exact. True after the §3.5 stop. |
| 3 | `status === "unknown"` (engine gone, `#engineGone`, `app:961-964`) | `${g.cross} engine exited · turn not recorded as ended` | err | **Changed** from `${g.cross} ${turn.unverified ?? …}` (`tokyo:393-396`); Iris I-4 settled: the exact SPEC:294 line, not the stored cause. The cause stays in `sessionCodes` (`app:966`) and the exit receipt. |
| 4 | verify failed, `failureKind === "torn-tail"` | `${g.warn} torn tail at line <N>: crash residue, not tamper` | warn | Kept (`tokyo:397-402`). |
| 5 | verify failed | `${g.cross} chain FAILED line <N>: <reason>` | err | Kept (`tokyo:403-408`). |
| 6 | `status === "failed"` or an `error` item, with an `error` item | `${g.cross} error[ <code>] <message>` (code omitted when absent) | err | Kept (`tokyo:410-413`). |
| 7 | `status === "failed"` with **no** `error` item | `${g.cross} error` | err | **Changed** from `${g.cross} chain FAILED` (`tokyo:415`, D-508). Iris I-1 settled: the §6.2 error shape with code and message both omitted. Unreachable from a valid wire today (`packages/cli/src/app/wire.ts:124`; `app:1223-1233`; `app:1253-1265`). |
| 8 | `verify === null` and verifying | `${g.warn} seq ? · UNVERIFIED yet` | warn | Kept (`tokyo:417-419`). |
| 9 | `status === "interrupted"` | `${g.warn} interrupted` | warn | **Changed + moved up.** Today `tokyo:438` (bare word, no glyph), shadowed by `tokyo:430-436` because `app:1324` sets `unverified = "interrupted"`. D-503: `▲ interrupted`. Below rows E, 4, 5 (a stop cause or a failed chain wins; an idle-timeout turn is never drawn as a user interrupt). Interaction with a verify that hit the 30 000 ms bound: **IRIS I-3** (D-762). |
| 10 | `verify.kind === "interrupted"` (verify deadline) | `${g.warn} UNVERIFIED: verify interrupted` | warn | Kept (`tokyo:420-422`). **Kept divergence:** SPEC:292 gives `▲ UNVERIFIED: verify did not finish in 30000 ms` for a per-turn verify and keeps `verify interrupted` for the final verify. Not decided here: **IRIS I-7**. |
| 11 | verified, `unverified === null`, `status === "completed"` | `${g.check} seq <S> · head <12 hex> · chain VERIFIED` | ok | Kept (`tokyo:423-429`). |
| 12 | verified, `unverified !== null` | `${g.warn} seq <S> · head <12 hex> · UNVERIFIED: <why>` | warn | Kept (`tokyo:430-436`). |
| 13 | otherwise | none | — | Kept (`tokyo:439`). |

### 3.2 App status-bar center: `statusCenter` (`tokyo:547-580`)

Explicit phases first (kept unless marked):

| Phase | Word | Role | vs `e3ada80` |
| --- | --- | --- | --- |
| `turn` | `streaming` | accent | Kept (`tokyo:549-550`) |
| `verifying` | `verifying…` | dim (muted) | Kept (`tokyo:551-552`) |
| `chain-failed` | `chain failed` | err | Kept (`tokyo:553-554`) |
| `engine-stopped`, last turn `stopCause.kind === "violation"` | `error` | err | **New**; SPEC:298 / D-503 "protocol … errors" |
| `engine-stopped`, otherwise | `engine stopped` | err | Kept (`tokyo:555-556`); SPEC:294-296 (engine exited, idle timeout, unanswered interrupt) |
| `session-start-failed` | `session start failed` | err | Kept (`tokyo:557-558`) |
| `torn-tail` | `unverified` | warn | **Changed** from no word (`tokyo:559-560`); D-503 |

Phases `idle` and `launching` (the default branch, `tokyo:561-578`) use this precedence, first match wins. The function never returns `null` for these phases:

| # | Condition | Word | Role | vs `e3ada80` |
| --- | --- | --- | --- | --- |
| 1 | a seat error from `thread/start` is pending (§3.4) | `error` | err | **New** (today `ready`, `tokyo:563`); D-503 "seat … errors", SPEC:300 |
| 2 | no turns | `ready` | accent | Kept (`tokyo:563`) |
| 3 | last turn `revoked` | `chain failed` | err | **Changed** from no word. A revoked last turn exists only with phase `chain-failed` (`app:876-884`); defensive. |
| 4 | last turn `stopCause` is `violation` | `error` | err | **New**, defensive (after §3.5 such a turn is in phase `engine-stopped`) |
| 5 | last turn `stopCause` is `idle-timeout` or `interrupt-unanswered` | `engine stopped` | err | **New**, defensive (after §3.5/§3.7 such a turn is in phase `engine-stopped`) |
| 6 | last turn `failed`, `unknown`, or `running` after it ended | `error` | err | **Changed** from no word; D-503 "any failed turn that isn't chain failed", SPEC:302 `UNKNOWN` → `error` |
| 7 | last turn `interrupted` | `interrupted` | warn | **Changed** from no word; D-503 |
| 8 | last turn verified, `status === "completed"`, `unverified === null` | `ready` | accent | Kept (`tokyo:573-575`), now gated on `unverified === null` explicitly |
| 9 | otherwise (UNVERIFIED reason set, verify deadline, or verify could not run) | `unverified` | warn | **Changed** from no word; D-503 |

The old `if (last.status === "running") return streaming` (`tokyo:576`) is dropped: in `idle` / `launching` a `running` last turn has ended (row 6); a live turn is phase `turn`.

### 3.3 `madc -p` one-line verdict: `oneShotVerdictLine` (`oneshot:889-925`)

Drawn only on tier W with stderr a TTY (`oneshot:857-863`), above the receipt. **The receipt bytes, `--json`, non-TTY output and every exit code stay unchanged**: the receipt's `error` and `exit` rows already carry the class, code and cause (`oneshot:847-866`). Rows in order, first match wins:

| # | Condition | Line | Role | vs `e3ada80` |
| --- | --- | --- | --- | --- |
| 1 | `completed`, chain verified, seq and head present | `${g.check} seq <S> · head <12> · chain VERIFIED` | ok | Kept (`oneshot:899-906`) |
| 2t | `session.chain === "failed"` and the verify failure kind is `torn-tail` (§3.6) | `${g.warn} torn tail at line <N>: crash residue, not tamper` | warn | **New**, D-761; same words as the app (`tokyo:397-399`), SPEC:293 |
| 2 | `session.chain === "failed"` | `${g.cross} chain FAILED line <N>: <reason>` | err | Kept (`oneshot:907-909`) |
| 3 | exit 0 and row 1 did not match | `${g.warn} seq <S> · head <12> · UNVERIFIED: <why>` or `${g.warn} UNVERIFIED: <why>` (`why` = the session reason, else `UNVERIFIED`, `oneshot:911`) | warn | Kept (`oneshot:910-916`). Also covers the unreachable "exit 0, verified, completed, empty head" case that today falls to `oneshot:920-921` (Argus I6). |
| 4 | the idle deadline fired (`idleTimedOut`, set at `oneshot:265-278`) | `${g.cross} timeout: no engine message for <ms> ms` (`<ms>` = the configured value, ERR1:174) | err | **New**; SPEC:295 exact |
| 5 | `finalTurn.status === "interrupted"` **and** `error.class === "interrupted"` | `${g.warn} interrupted` | warn | **New**; D-503 glyph. Gated on the class, so a protocol violation found after an answered interrupt (class `engine`, exit 3, `oneshot:720-758`) falls to row 7, red (SPEC:298) (Argus L2) |
| 6 | `error.class` is `turn`, `provider`, `session` or `usage` | `${g.cross} error[ <code>] <message>` from `ErrorOut` (`oneshot:75`): code omitted when `null`, message through `stripControls` | err | **New**; SPEC:299-300. Replaces `oneshot:921` (`chain FAILED`, D-508) for a failed turn and `oneshot:918` (D-507) for usage / provider / session |
| 7 | `error.class === "engine"` and the chain does not name this turn as ended (`session` is `null` or `session.chain !== "verified"`) | `${g.cross} engine exited · turn not recorded as ended` | err | Kept words (`oneshot:918`), now only where they are true; SPEC:294, SPEC:298 |
| 8 | `error.class === "engine"` and `session.chain === "verified"` (the engine failed **after** the turn was recorded as ended, e.g. `oneshot:707-719`) | **IRIS I-2a** (D-762) | err | §6.2 has no row. Must not say "turn not recorded as ended" |
| 9 | `error.class === "interrupted"` (signal exit 130/143) and row 5 did not match | **IRIS I-2b** (D-762) | — | §6.2 has no `-p` signal row |

The `Verdict` type (`packages/cli/src/app/verdict.ts:12-17`) and `cardTitle` stay as they are; `oneShotVerdict` (`oneshot:929-938`) may be replaced by the table above. Row 6 and row 7 keep D-507's "code and cause" on the line where §6.2 has a slot for them, and in the receipt everywhere.

### 3.4 Seat error on `thread/start` (app)

SPEC:300: `✗ error <code> <message>`, no thread, input re-enabled, the next send retries; status `error` (red). Today `#sessionStartFailed` stores only a formatted string (`app:982`) that nothing draws.

- Store `{ code: number | null, message: string }`, the message sanitised as at `app:977`.
- Draw it as one note line `${g.cross} error[ <code>] <message>`, role err, the same way the session-start-failed note is drawn (`app:298-304`).
- Clear it at the start of the next `#send` (`app:711`). The exit-code record (`app:981`) is unchanged.

### 3.5 Engine stop on a protocol violation (D-760)

On both violation exits of `#runTurn` (`app:1244-1247` and `app:1267-1271`), after the existing `cancelWaiters()` (`app:1243`) and the existing `sessionCodes` push (`app:1245`, `app:1267-1270`), and before `return "violation"`:

1. Set `turn.stopCause = { kind: "violation", message }` (§3.0).
2. Detach the client: `const c = this.#client; this.#client = null; this.#stoppingClient = c;`. Detaching first keeps the engine-exit watcher (`app:724-727`, which fires only while `this.#client === c`) from calling `#engineGone` for this planned stop, so the stop adds **no** second `sessionCodes` entry and does not overwrite the turn. (`turn.status` stays `"running"`, so the receipt's turn word, `INPROGRESS` via `app-receipt.ts:9-22`, is byte-unchanged.)
3. Stop it with the existing bounded engine stop, the same call as the unanswered-interrupt branch (`app:1317`): `await c?.close(KILL_AFTER_MS).catch(() => null)` (`KILL_AFTER_MS` = 1000, `app:60`; `EngineClient.close` closes stdin, sends SIGKILL after the timeout and awaits exit, `packages/engine/src/client.ts:284-292`). Then `this.#stoppingClient = null`.
4. Set the in-turn stop flag (§2.4 step 7), `this.phase = "engine-stopped"`, `this.#streamSeconds = null` (as `app:1316-1319`).
5. `return "violation"` (kept). `#send` then runs its kept steps: verify after the exit, settle in `engine-stopped`, verdict paint (row E5/E6), turn-end refresh. `Enter` restarts the engine with a new thread, as for any engine stop (`app:563`, `app:691-708`).

`#finish` (`app:1410-1424`), `dispose` (`app:1545-1560`) and `#restartEngine` (`app:691-708`) also close `#stoppingClient` when it is set (`close` on an exited child returns at once). Failure rows: §4.8.

### 3.6 `-p` torn-tail kind without changing `--json` (D-761)

- `verifyThread` (`oneshot:965-994`) keeps returning the same `SessionOut` object, byte-identical when serialised. It additionally hands back the failure kind **outside** that object, e.g. `{ session: SessionOut, failureKind: SessionFailureKind | null }` (`SessionFailureKind` = `"torn-tail" | "integrity"`, `packages/engine/src/session-store.ts:1129`, taken from `v.kind` of the existing `verifySessionFile` call at `oneshot:972`). No new property is added to `SessionOut` or to any object that reaches `JSON.stringify` (`oneshot:802-819`) or the receipt (`oneshot:847-866`).
- The caller (`oneshot:771`) keeps `session` as today and passes `failureKind` only to `oneShotVerdictLine` (§3.3 row 2t).
- Unchanged: `--json` `session.chain` stays `"failed"` with the same `line` / `reason`; the exit-5 rule (`oneshot:774-783`) and the receipt's `chain FAILED line N: …` text stay; non-TTY and tier A output stay. Only the tier-W human line changes.

### 3.7 Idle timeout in the app (SPEC:295, REV62:1034)

- The idle deadline (`app:1045-1055`) keeps its `sessionCodes` record (`app:1046-1052`) and its `turn.unverified` write (`app:1053`), and additionally sets `turn.stopCause = { kind: "idle-timeout", ms: deadline }` before `softInterrupt` (`app:1054`).
- Unanswered grace (`app:1303-1320`): kept as is (its own stop, `app:1317`). `stopCause` stays `idle-timeout` (first writer wins), so row E3 draws the timeout line, not the unanswered line.
- **Answered grace** (`app:1322-1325`) when `stopCause.kind === "idle-timeout"`: the status / `unverified` writes stay as they are (receipt bytes unchanged), but they **must not** change what is drawn: the line comes from row E3, the status word from §3.2 (`engine stopped`), never `interrupted`. And the engine is stopped with the §3.5 steps 2–4 (detach, `close(KILL_AFTER_MS)`, in-turn stop flag, `engine-stopped`), as REV62:1034 IQW-3 requires ("`turn/interrupt`, 2 s grace, stdin closed, kill after 1 s, verify after exit … enters engine stopped"). A user-initiated interrupt (`stopCause === null`) is unchanged.
- Exit code unchanged: 3, from the existing `app:1046-1052` record.

---

## 4. Failure behavior

### 4.1 Every wait and its terminal condition

| Wait | Bound | Terminal condition |
| --- | --- | --- |
| One git command | **1500 ms** (kept value, `tokyo:80`), measured from spawn | The reader's own timer settles the command as `null` at 1500 ms whether or not the child has exited or closed its pipes, and sends `SIGKILL` to the child. A child that ignores SIGTERM, or a grandchild that keeps stdout open, therefore cannot hold the refresh. `exit` / `close` / `error` before the timer settles it normally. |
| One refresh | at most 4 commands in sequence → **≤ 6000 ms** plus kill slack | Settles after the last command or after step 1 says not-repo. |
| Startup (§2.3 step 4) | the refresh bound | `start()` continues as soon as the refresh settles. A quit during it runs the normal quit flow (§4.5). |
| Output size | `maxBuffer` 1 MiB per command (Node default, stated explicitly) | Exceeding it settles that command as `null`. |
| Engine stop (§3.5, §3.7) | `KILL_AFTER_MS` = 1000 ms, then SIGKILL, then the exit is awaited | SIGKILL cannot be ignored by the direct child, so the stop settles about 1 s after it starts. |

Nothing else waits on git. `#send`, the verify, the tick and the quit flow never await a refresh.

### 4.2 What the snapshot holds per case

These mappings are today's mappings (`tokyo:104-127`), kept. The words drawn for them are `gitPanelRows` as today. Every case marked Q2 or **IRIS** is a look question this pin does not answer.

| Case | Result | Note |
| --- | --- | --- |
| Not a repo (`rev-parse` prints `false` or exits nonzero) | `not-repo` | Decided, SPEC:160 |
| `git` not installed (spawn `ENOENT`) | `not-repo` | Today's mapping (`tokyo:84-86`, `:106`). **IRIS I-6** (D-762) |
| Step 1 times out | `not-repo` | Today's mapping. **IRIS I-6** (D-762) |
| Detached HEAD | `repo`, `branch: "HEAD"` (git's own output) | Q2 open |
| Step 2 fails or times out | `repo`, `branch: ""` | Today's mapping |
| No commits / one commit | `hashes: []` / `[h]` | Q2 open |
| No upstream, or step 4 fails / times out | `ahead: null, behind: null` (row hidden) | Q2 open |
| Malformed step 4 output (not two finite numbers) | `ahead: null, behind: null` | Kept, `tokyo:118-124` |
| Malformed step 3 output | used after trim/split, at most 2 entries, clipped by the panel | Kept, `tokyo:109-113`, `:195-196` |
| Non-UTF-8 bytes | decoded as UTF-8 (U+FFFD for bad bytes), as today | Kept, `tokyo:79` |

A refresh result replaces the whole snapshot, as every read does today. Whether a failed or timed-out **turn-end** refresh should keep the last good snapshot instead is **IRIS I-6** (D-762).

### 4.3 Malformed input

Git output is the only input and is handled by §4.2. The env stripping (`tokyo:51-73`, from `d763070`) stays, so an inherited `GIT_DIR` (e.g. from a git hook) cannot retarget the read; T8 now tests it directly.

### 4.4 Concurrency

- **At most one git child at a time.** Refreshes run one after another, never in parallel.
- **Generation counter.** Each trigger takes the next generation number. A result is applied only if its generation is still the latest **and** no turn has been sent since its trigger. Any other result is dropped without a paint.
- **Never mid-stream.** The cancel point is in `#send`, right after the turn record is created and the phase flips to `turn` (`app:789-791`), which is before `#runTurn` (`app:796`) and so before the `turn/start` request (`app:1081`). There, an in-flight turn-end refresh is cancelled synchronously: its child gets SIGKILL, it spawns no further command, and its result is dropped. The panel keeps the previous snapshot until the next turn end. (The killed child may take a few ms to be reaped by the OS; no git process is **started** after the cancel point.) The startup refresh cannot overlap a turn (§2.3: sends start only after `start()` resolves).
- **Paint vs refresh.** Paint reads the snapshot reference once per frame. The snapshot is replaced as a whole (no field-by-field update), so a frame never mixes two refreshes.
- **Event loop.** No refresh step blocks the event loop. Keys, `SIGINT` / `SIGTERM` / `SIGHUP`, the engine reader and the tick keep running during a refresh.

### 4.5 Crash, quit and exit

- The snapshot lives in memory only. Nothing is written to disk, nothing is cached across runs, and nothing survives a crash.
- Every quit and teardown path that clears the tick (`#restore`, `app:1562-1569`; `dispose`, `app:1545-1560`) also cancels an in-flight refresh and sends SIGKILL to its direct git child. **Limit:** SIGKILL does not reach grandchildren (e.g. a git fsmonitor or a hook-started process); those may outlive the app until they exit. They hold no madc state. SIGKILL of the app itself can leave the direct git child running until its own exit.
- Git failures never change an exit code, never add a `sessionCodes` entry, never write to stdout or stderr (stderr stays ignored, `tokyo:81`), and never change the receipt.

### 4.6 Exit and error codes

Unchanged in every case: the CLI §4 table and the app worst-code ladder (SPEC §6.3, `SPEC:308-334`). The word changes in §3 are display only. `--json` objects, non-TTY bytes, receipt bytes and the `madc -p` exit codes are byte-identical before and after. The §3.5 / §3.7 stops add no exit record: a violation stays one `EXIT.engine` entry (`app:1245` / `app:1267-1270`), an idle timeout stays the `app:1046-1052` entry.

### 4.7 Platforms

Linux and macOS are covered by the existing CI suites. On Windows, `execFile("git")` needs `git.exe` on `PATH`, and the kill-on-timeout path uses `child.kill()`; both are **unverified** without Windows CI, and the PR body must say so.

### 4.8 Engine stop failure rows (D-760, §3.5; also §3.7)

| Case | Behavior |
| --- | --- |
| Stop timeout | `close(KILL_AFTER_MS)` sends SIGKILL after 1000 ms and awaits the exit; the direct child cannot ignore SIGKILL, so the stop settles. `close` rejecting is caught (`.catch(() => null)`), and the stop still settles in `engine-stopped`. |
| Engine already gone | `close` on an exited child returns the recorded exit at once (`client.ts:288` awaits the already-settled `exited`); the timer is cleared. No `#engineGone` call (the client was detached in step 2), so no second `sessionCodes` entry. |
| Engine exits on its own during the stop | Same as above: the watcher at `app:724-727` sees `this.#client !== c` and does nothing. |
| Quit racing the stop | `#quit` is set while `close` is pending: `#finish` (`app:1410-1424`) also closes `#stoppingClient` with `KILL_AFTER_MS`; both `close` calls settle on the same `exited`. `#send` returns at `app:797` (quit owns the rest; no verdict paint, no turn-end refresh). The exit code is the quit flow's, from the recorded codes, unchanged. |
| Second violation during the stop | Not possible: waiters were cancelled (`app:1243`) and the turn has returned; `stopCause` is first-writer-wins. |
| Exit code | Unchanged: `EXIT.engine` (3), recorded once by the existing push. |

---

## 5. Kept, changed and dropped

**Kept** (each with its cite above): the `GitSnapshot` shape; the four git commands, their order, arguments and parsing; the 1500 ms per-command timeout value; `panelGitEnv` and `GIT_REPO_OVERRIDE_KEYS`; `GIT_TERMINAL_PROMPT=0`; stdio; UTF-8; `null` on any error; `gitPanelRows` and its Q2 clip; the not-repo sentence; every `verdictOf` branch not marked changed in §3.1; every `statusCenter` phase not marked changed in §3.2; `oneShotVerdictLine` rows 1–3 and the `engine exited · turn not recorded as ended` words where true; every existing write to `turn.unverified`; the receipt, `--json`, non-TTY bytes and exit codes; the `start()` and `#send` steps listed in §2.3 and §2.4; the 200 ms tick (it still paints the elapsed time); the unanswered-interrupt stop (`app:1303-1320`).

**Changed:**

| What | Where | From → to |
| --- | --- | --- |
| How a git command's timeout ends it | `tokyo:77-80` | SIGTERM (the `execFileSync` default) and wait for the child to exit → SIGKILL plus settling on the reader's own 1500 ms timer (§4.1). A child that ignores SIGTERM can no longer block. |
| When `start()` resolves | `app:436-453` | after a synchronous read inside the first paint → after the awaited async startup refresh and the first paint (same order, §2.3) |
| `verdictOf` row 3 words | `tokyo:393-396` | stored cause → exact SPEC:294 line (Iris I-4) |
| Violation exits of `#runTurn` | `app:1244-1247`, `app:1267-1271` | return without a stop → bounded engine stop (§3.5, D-760) |
| Answered idle-timeout interrupt | `app:1322-1325` | engine left running, phase `idle`, drawn as interrupted → bounded engine stop, phase `engine-stopped`, timeout line (§3.7) |
| `verifyThread` return | `oneshot:965-994` | `SessionOut` only → `SessionOut` plus a failure kind outside it (§3.6, D-761) |

**Dropped:**

| What | Where | Why |
| --- | --- | --- |
| `readGitPanel` and its 200 ms cache | `tokyo:37-41`, `:89-101` | It existed only to serve paint-time reads, which D-502 forbids. `readGitPanelNow`'s logic moves to the async reader. |
| `execFileSync` in the panel read | `tokyo:8`, `:77` | Blocks the event loop (D-506). Replaced by an async spawn with the same arguments. |
| The `readGitPanel(…)` call in `#frame()` | `app:331` | Replaced by the stored snapshot. |
| `✗ chain FAILED` for a failed turn | `tokyo:415`, `oneshot:920-921` | D-508 / D-503 / Iris I-1. |
| The bare `interrupted` word | `tokyo:438` | D-503 `▲ interrupted`. |
| `engine exited · turn not recorded as ended` for usage / provider / session / after-turn exits | `oneshot:917-918` | D-507: false or cause-dropping in those cases. |
| `return null` for torn tail and the idle failure states; `running` → `streaming` in idle | `tokyo:559-560`, `:564-571`, `:576-577` | D-503 words. |
| The unused string `seatError` | `app:982`, `:995` | Replaced by the structured pending seat error (§3.4). |

---

## 6. Required tests

Each test names the mutations it must kill. The PR body lists every mutation with the test that killed it and the failing assertion (COPILOT-PATTERNS 17). "Fake git" means an executable named `git` placed first on the test's `PATH`, which logs each invocation (argv, env, stdin state) to a file.

| Id | Test | Kills |
| --- | --- | --- |
| T1 | **Static render path** (a source-text guard; behaviour is covered by T2). `tokyo.ts` has no import from `node:child_process` or `node:fs`. The source of `WitnessApp.#frame`, `paint`, `renderTokyoFrame`, `gitPanelRows`, `transcriptLines`, `verdictOf` and `statusCenter` contains no `execFile`, `execFileSync`, `spawn`, `spawnSync`, `readFileSync`, `statSync`, or call into the git-snapshot module. | **M1** re-add `readGitPanel(...)` (or the new reader) inside `#frame`; **M2** re-add `import { execFileSync }` to `tokyo.ts` |
| T2 | **Paint does not run git.** After the startup refresh: 50 `paint()` calls, 25 tick periods, a resize and 20 keys (`Ctrl-B`, `Tab`, `Esc`, letters, `Enter` on empty input, `/new`) leave **both** the count through the injected runner (test seam on `AppOptions`) **and** the fake-git invocation log unchanged. | **M3** refresh on every paint; **M4** refresh on the tick; **M5** refresh on `Ctrl-B` (or any key); **M41** a paint-path `execFile("git", …)` that bypasses the seam (caught by the fake-git log) |
| T3 | **Startup.** Exactly one refresh: 4 git calls in a repo, 1 in a non-repo. The first frame written to the TTY already contains that snapshot. No frame is written before the refresh settles. `start()` does not resolve before the refresh settles. | **M6** skip the startup refresh; **M7** first paint before the refresh settles; **M8** run steps 2–4 after a not-repo step 1; **M42** fire-and-forget startup refresh (`start()` resolves first) |
| T3p | **`madc "<text>"` first prompt.** Through `runWitnessApp` (`launch:272-288`) with a first prompt and a fake git that takes 800 ms per command: the engine receives `turn/start` only after the last startup git invocation has exited; no git invocation starts between `turn/start` sent and that turn's verdict paint. | **M42** (as above); **M43** start the launch doctor before `start()` resolves |
| T4 | **Turn end, per outcome.** For `completed`, `failed`, `interrupted`, idle `timeout` (answered and unanswered), protocol `violation` (both paths), `engine-gone`, chain-failed verify and torn-tail verify: exactly one refresh per turn, and the frame with that turn's verdict line is written before that refresh's first git call. A quit during the turn: zero turn-end refreshes. | **M9** refresh before the verify; **M10** refresh before the step-8 paint; **M11** two refreshes per turn; **M12** no refresh on a `failed` (or `engine-gone`) outcome; **M13** refresh after a quit |
| T5 | **Never mid-stream.** No git invocation starts between `turn/start` sent and that turn's verdict paint. A turn-end refresh still in flight when the next send reaches `app:791`: its child gets SIGKILL before `turn/start` is written (`app:1081`), its result is never applied, and the panel shows the older snapshot. | **M14** don't cancel on send; **M15** apply a cancelled result; **M44** cancel after `turn/start` is written |
| T6 | **Serialisation and stale drop.** Two triggers back to back with a slow fake git: never two git children alive at once; only the latest generation's result is applied; exactly one paint per applied result. | **M16** remove the generation check; **M17** allow parallel refreshes |
| T7 | **Timeouts.** (a) A fake git that ignores SIGTERM and never exits; (b) a fake git that starts a background `sleep 30` with inherited stdout and then exits (so `close` never fires). Each command settles at 1500 ms (not before 1500 ms; upper bound 1500 ms plus 1000 ms slack), the direct child is gone afterwards, the snapshot follows §4.2, and a key pressed during the wait is handled before the refresh settles (event loop not blocked). | **M18** go back to `execFileSync`; **M19** remove the reader's own settle timer (wait for `close` only; killed by case b); **M20** kill with SIGTERM only (killed by case a); **M21** timeout 1500 → 3000 |
| T8 | **Mapping table and env.** One case per §4.2 row using temp repos and fake git: not-repo, `git` missing from `PATH`, step-1 timeout, detached HEAD, empty branch output, zero / one commit, no upstream, malformed `rev-list` output (`x y`), output over `maxBuffer`. **Explicit override case:** set `GIT_DIR` and `GIT_WORK_TREE` to a real repo and one `GIT_CONFIG_*` key (e.g. `GIT_CONFIG_COUNT=1`), run the reader on a temp non-repo folder, expect `not-repo`. **Env and stdin case:** the fake-git log shows `GIT_TERMINAL_PROMPT=0`, no inherited `GIT_DIR`, and stdin at EOF. | **M22** treat any non-empty step-1 output as a repo; **M23** drop the override stripping; **M24** keep partial ahead/behind on malformed output; **M45** drop `GIT_TERMINAL_PROMPT=0`; **M46** pipe or inherit stdin instead of ignoring it; **M47** remove the `maxBuffer` limit handling (over-limit output parsed instead of `null`) |
| T9 | **Exit and teardown.** Quit (`Ctrl-D`, SIGINT, SIGTERM) with a refresh in flight: the git child is killed, the exit code and receipt bytes equal the same run without git activity. `dispose()` with a refresh in flight: the git child is killed. Git failures (missing, timeout) never add a `sessionCodes` entry and write nothing to stdout or stderr. | **M25** don't kill the child on `#restore`; **M26** record a git failure in `sessionCodes`; **M48** don't cancel the refresh in `dispose` |
| V1 | **App lines exact.** `verdictOf` for every §3.1 row, both glyph sets (`glyphsFor(false)` and `glyphsFor(true)`), exact string and role. Includes: failed with no error item → `✗ error`; interrupted with a passing verify → `▲ interrupted`; engine gone with a stored cause → exact `✗ engine exited · turn not recorded as ended`; every row E sub-row (E1 torn tail stays yellow on a violated turn; E2; E3 for an answered and an unanswered idle timeout; E4; E5 keeps the violation message when the chain names the turn; E6 otherwise). **Assertion:** no row **other than row 1** draws `chain FAILED` without ` line `; row 1's bare `✗ chain FAILED` for an earlier R-b-revoked turn is asserted as the kept exception. | **M27** restore `tokyo:415`; **M28** restore bare `interrupted`; **M29** move row 9 below row 12 (shadowing returns); **M30** drop row E; **M49** row E5/E6 read `turn.unverified` instead of `stopCause` (E5 loses the message; E1 turns red); **M50** move row E above E1/E2 checks (torn tail drawn red); **M51** restore row 3's stored cause; **M52** answered idle timeout drawn `▲ interrupted` (row 9 before row E) |
| V2 | **App status words exact.** `statusCenter` for every §3.2 row: word and role. Never `null` in `idle` / `launching`; never `ready` when the last turn is not verified-completed-clean or a seat error is pending; `engine-stopped` after a violation says `error`. | **M31** torn-tail → `null`; **M32** failed → `null`; **M33** interrupted → `ready`; **M34** seat error → `ready`; **M53** `engine-stopped` + violation → `engine stopped` |
| V3 | **`-p` line exact.** Fake-engine runs on a tier-W TTY for each §3.3 row 1–7 and 2t, plus: an engine that exits nonzero after a verified turn (`oneshot:707-719`), asserting the line does not contain `turn not recorded as ended`; and an answered interrupt followed by a protocol violation, asserting a red row-7 line, not `▲ interrupted`. In every run: the receipt that follows, `--json` and non-TTY bytes byte-identical to `e3ada80` for the same run; exit codes unchanged. | **M35** restore `oneshot:921`; **M36** restore the `kind: "exit"` → engine-exited mapping for exit 2 / 4 / 5; **M37** row 7 also for `session.chain === "verified"`; **M38** drop the code from row 6; **M54** row 5 not gated on `error.class` |
| V4 | **Seat error.** A seat error on `thread/start` draws `✗ error <code> <message>` and status `error`; a message with C0/C1 controls is drawn with U+FFFD (sanitised); the next send clears both; the exit code record is unchanged. | **M39** never clear; **M40** not drawn; **M55** store the raw unsanitised message |
| V5 | **Violation stop (D-760).** For both paths (`app:1244-1247` via a malformed `turn/completed`; `app:1267-1271` via a non-protocol error): after `#runTurn` returns, the engine child has exited; phase is `engine-stopped`; exactly one new `EXIT.engine` `sessionCodes` entry; `turn.status` stays `running` (receipt word `INPROGRESS` byte-unchanged); `Enter` spawns a fresh engine. Engine that ignores stdin EOF: stopped within `KILL_AFTER_MS` + 1000 ms slack. Engine already exited at violation time: no second entry, no hang. Quit during the stop: the child is killed and the exit code equals the quit flow's. | **M56** skip the stop on the `app:1244` path; **M57** skip the stop on the `app:1267` path; **M58** don't detach before `close` (watcher adds a second `sessionCodes` entry / overwrites the turn); **M59** `close()` with no kill timeout; **M60** `#finish` ignores `#stoppingClient` |
| V6 | **Idle timeout (§3.7).** Answered: line `✗ timeout: no engine message for <ms> ms` red, status `engine stopped`, engine child exited, exit 3. Unanswered: same line (not the unanswered line), status `engine stopped`, exit 3. A user `Ctrl-C` interrupt: unchanged (`▲ interrupted`, engine alive). | **M61** let `app:1324` decide the drawn line (`stopCause` cleared on answer); **M62** no engine stop on an answered idle timeout; **M63** `stopCause` last-writer-wins (unanswered line drawn) |
| V7 | **`-p` torn tail (D-761).** A session file with an unterminated last line: tier-W line exact `▲ torn tail at line <N>: crash residue, not tamper` (yellow; `! …` in ASCII); `--json` output byte-identical to `e3ada80` for the same run (including `session.chain: "failed"`, `line`, `reason`, and no new key); receipt bytes and exit 5 unchanged. An integrity failure still draws `✗ chain FAILED line N: …`. | **M64** drop row 2t; **M65** add `failureKind` (or any new key) to `SessionOut` (JSON byte check fails); **M66** row 2t for every failure kind |

Existing tests: a `git grep` at `e3ada80` finds no existing test that asserts the old Tokyo words (`tokyo:415` bare `chain FAILED`, `tokyo:438` bare `interrupted`, `tokyo:394` stored cause) or the old `-p` line. `packages/cli/src/app/tokyo-night.test.ts:289-300` asserts only `role === "err"` and no `VERIFIED`, and passes unchanged. `packages/cli/src/app/frames.test.ts:477` tests the untouched Witness frames. Tests that read `turn.unverified` (`app.test.ts:1803`, `:1966`) stay valid because every `unverified` write is kept. The line-mode and inline tests that match `UNVERIFIED: protocol violation …` (`app.test.ts:2049`, `:2094`) are outside the Tokyo frame and stay valid. The PR body names any test the build does update. No existing test may be weakened.

---

## 7. Non-goals

- No look change beyond §3: no new panel state, no loading text, no new colour or glyph; new words only where Iris settled them (I-1, I-4) or the stored-cause pattern already exists (row E5).
- No keypress or timed refresh (D-502).
- Q2 (git edge cases), Q4 (revoked-turn redraw), Q5 (`seq` / `head` source), Q13, Q16–Q18 stay open (D-511, OMARCHY §3.2).
- Iris's D-762 proposals (I-2a, I-2b, I-3, I-6) are not built in this act until Michael okays them in Iris's chat and Surface folds them.
- Line mode and inline (`packages/cli/src/app/line-mode.ts`, `inline.ts`) have no git panel and are not touched; their violation handling is not changed by D-760 here (the ruling names the app).
- No change to the receipt, `--json` (D-761 keeps `session.chain: "failed"`; any `--json` change needs its own ruling), exit codes, protocol, engine, or `packages/engine/**`.
- The Witness frames (`packages/cli/src/app/frames.ts`) are not touched.
- D-760 and D-761 are **in** scope (they were D-758 / D-759 at `ea10750`); both stay open in the ledger until a merged build PR delivers them.
- No edit to the text of `OMARCHY:3`, the SPEC source copy, or any merged PR body.

---

## 8. Build, pointer and review notes

- The builder builds only on Michael's own go (D-756). Rows marked **IRIS** (§3.1 row 9's verify-deadline interaction, §3.3 rows 8–9, §4.2 I-6 rows) are built only after Michael okays Iris's D-762 proposal and Surface folds it into this file (same PR, before merge). Until then those rows keep today's code path.
- **Pointer:** one line under `OMARCHY:3` (blank line, then the pointer), naming this file. `OMARCHY:3` is not edited.
- **README:** a new index row for this file; and the OMARCHY row's status becomes "Accepted (Founder merge of PR #56 at `49d4c17`, 2026-10-05)" (Argus A-2; ledger D-515 records the stale status). The PR body says so.
- Argus pre-checks this pin before push, and reviews the build against it.
- PR body: name every changed line with its `e3ada80` cite, the mutation table, and "Windows unverified" (§4.7).

---

## 9. Open items

**For Iris (wording / look; not decided here):**

- **I-1.** Settled by Iris (approved draft): `✗ error`, red, status `error`. Folded (§3.1 row 7).
- **I-2.** `madc -p` line when (a) the engine fails **after** the turn was recorded as ended (§3.3 row 8) and (b) a signal exit where the turn was not an answered interrupt (row 9). Iris has proposed words; **waiting on Michael's okay** (D-762, needs confirmation). Not folded, not built.
- **I-3.** An answered interrupt whose verify then hit the 30 000 ms bound (§3.1 row 9 vs row 10, and the status word). Iris has proposed words; **waiting on Michael's okay** (D-762). Not folded, not built.
- **I-4.** Settled by Iris: the exact SPEC:294 line. Folded (§3.1 row 3). (REV62:371 draws the same words with `╳`; SPEC:294 has `✗`.)
- **I-5.** Settled by Iris: no pre-read panel state; held first paint. Folded (§2.3).
- **I-6.** Git panel words when git is missing or a read times out, and whether a failed turn-end refresh keeps the last good snapshot. Iris has proposed words; **waiting on Michael's okay** (D-762). Not folded, not built.
- **I-7.** Per-turn verify bound: the app keeps `▲ UNVERIFIED: verify interrupted` (§3.1 row 10, `tokyo:420-422`), while SPEC:292 gives `▲ UNVERIFIED: verify did not finish in 30000 ms` for the per-turn verify ("rev 6.2 proposed text") and `verify interrupted` for the final verify. Not decided here. D-762's I-3 proposal uses the SPEC:292 words in a related row.
- **I-8.** Earlier turns revoked by R-b draw the kept bare `✗ chain FAILED` (§3.1 row 1). Part of Q4; any new words are Iris's.
- **I-9.** Row E5 draws the stored violation message when the chain recorded the turn's end. Iris may give other words; until then the existing stored-cause pattern applies.

**For Argus / Clio:**

- **A-1.** Resolved: the pointer line under `OMARCHY:3` is added in this PR (I-1 / row E5 add words SPEC §6.2 does not spell out).
- **A-2.** Resolved for the README row (D-515). `OMARCHY:3`'s own "PROPOSED" text stays; Clio can record it, as D-658 did for an earlier stale line.
- **A-3.** D-760 (app stops the engine on a protocol violation, §3.5) and D-761 (`-p` torn-tail line, §3.6) are ruled and folded; both stay open until a merged build PR delivers them. Line mode and inline violation handling are untouched (§7).
- **A-4.** D-510 stays with Clio (§1).
- **A-5.** §3.7 stops the engine after an **answered** idle timeout. This is REV62:1034 IQW-3's existing pinned behavior, needed for SPEC:295's `engine stopped` to be true; it is not a new ruling. Argus to confirm it reads as D-756 scope.
- **A-6.** The ledger D-756 row and earlier text name Hephaestus as the builder; Michael said on 2026-11-29 (t121u, per Argus) that Gemini-4-Neon is the MADC builder. This pin says "the builder". Clio owns the ledger wording.

---

## 10. Verification record (this revision)

```sh
git fetch origin && git rev-parse origin/main
# → e3ada808fbeb1756afff2787cfbc0ba56a254719
git log --oneline e3ada80 -- packages/cli/src/app/tokyo.ts | head -1
# → d763070 fix(cli): strip repo-override git variables in the Tokyo Night git panel
sha256sum docs/plan/sources/DESIGN-SPEC-omarchy-git-panel.md
# → 4756f4777646fbf5fe9deb65fe4ad8705347ec529f325f073c25a3f2b6234ad5
sha256sum /workspace/madc-ledger/LEDGER.md
# → 2ce96b73ffe4fd4e21b515fd24b91a05c783220c34eb5227da2bc225b3aaeb83
rg -n "readGitPanel|execFileSync" packages/cli/src --glob '!*.test.ts'
# → tokyo.ts:8, :77, :94, :96, :104; app.ts:40, :331 (plus doctor.ts spawnSync, not in the render path)
rg -n "chain FAILED\`|engine exited · turn" packages/cli/src/app/tokyo.ts packages/cli/src/oneshot.ts
# → tokyo.ts:394, :415; oneshot.ts:918, :921
```

Docs only. No code, CI, package, protocol, JSONL, exit-code or `--json` change in this commit.

Role-Id: architect
