# PIN (proposed): M0 Omarchy CLI, D-756 fix: git panel from a stored snapshot (startup + turn end only), and turn-end / status words per D-503 and SPEC §6.2

*Surface Architect · 2026-11-29 · Venue: `MADVenturesLLC/MADC` · Status: **proposed until the Founder merges this PR**. Per `docs/plan/README.md:5-9` this file is a draft while proposed; once merged it is frozen and changes only by `Amended by` pointer lines and new files. Build pin for a CLI code fix. Binding only from a Founder merge by exact head SHA. Agents do not merge. Hephaestus builds only on Michael's own go (D-756).*

**Read at:** `main` @ **`e3ada808fbeb1756afff2787cfbc0ba56a254719`** (PR #82 merge, M3-A4). Every `file:line` below is at that SHA unless another SHA is named. `packages/cli/src/app/tokyo.ts` was last changed by `d763070` (2026-10-05); nothing after it touches the three CLI files cited here.

**Ledger** (`/workspace/madc-ledger/LEDGER.md`, Clio; box sha256 `95dedf40683b406ad7cbff99974e8e4680507fb22233d661e833a296581c2b66` at this draft): **D-756** (ruling, `:264`), **D-502** (`:166`), **D-503** (`:167`), **D-506** (`:168`), **D-507** (`:169`), **D-508** (`:170`), **D-510** (`:172`), **D-511** (`:173`), section **C27** (`:1050-1056`, resolved by D-756).

**Short names:**
- `SPEC` = `docs/plan/sources/DESIGN-SPEC-omarchy-git-panel.md` (Iris Omarchy draft approved 2026-10-05; sha256 `4756f4777646fbf5fe9deb65fe4ad8705347ec529f325f073c25a3f2b6234ad5`, verified at `e3ada80`).
- `OMARCHY` = `docs/plan/PIN-madc-M0-design-omarchy-git-panel.md` (merged by PR #56 at `49d4c17`; sha256 `73346b12…3b75` at `e3ada80`).
- `REV62` = `docs/plan/sources/DESIGN-SPEC-witness-rev6.2.md` (sha256 `9b575b87…b462fd`; same bytes as Iris's on-box `/workspace/madc-design/DESIGN-SPEC.md`).
- `ERR1` = `docs/plan/PIN-madc-M0-cli-erratum-1.md`.
- `tokyo` = `packages/cli/src/app/tokyo.ts`; `app` = `packages/cli/src/app/app.ts`; `oneshot` = `packages/cli/src/oneshot.ts`.

**Authority:**
- **D-756** (Michael, Clio 1:1 2026-11-28 10:13 PM ET, msg t44u, own word **"Fix"**): fix the code to match D-502 and D-503; do not supersede them. Owed: this Surface CLI pin, then a Hephaestus build once Michael gives the go himself.
- **D-502**: "git refresh once at startup and once at each turn end (after the verdict line); never on paint, never mid-stream, no keypress refresh in this look." Same text: SPEC:159, OMARCHY:61.
- **D-503**: status-bar center `unverified` (yellow) for UNVERIFIED / torn tail / verify-timeout; `interrupted` (yellow) for an answered interrupt; `error` (red) for seat / protocol / `error` items and any failed turn that isn't `chain failed`. Turn-end lines keep SPEC §6.2; interrupt glyph `▲ interrupted` (yellow). `NOT STARTED` / `UNKNOWN` / `INPROGRESS` verbatim in the exit receipt only. Same text: SPEC:285, OMARCHY:63-75.
- This pin makes **no design call**. Where D-503 / SPEC §6.2 do not settle a word or a look, the row is marked **IRIS** and listed in §9.

**Vehicle:** new file. It does not amend OMARCHY. OMARCHY §1.3/§1.4 already state the rules, and OMARCHY:110 says the #54 gaps (D-506…D-508) stay carried for follow-up. This pin is that follow-up. No pointer line is added to OMARCHY (see §9 A-1). The only other file this PR touches is `docs/plan/README.md` (one index row).

---

## 1. What is wrong on `main` today (verified at `e3ada80`)

| Ledger | Rule | Code at `e3ada80` |
| --- | --- | --- |
| D-506 | D-502: never on paint | `app:331` calls `readGitPanel(this.#banner.cwd, this.#now())` inside `#frame()` (`app:269-346`), and `paint()` (`app:348-360`) calls `#frame()`. `paint()` runs on the 200 ms tick (`app:440-450`), on every key and on every engine event. `readGitPanel` (`tokyo:94-101`) caches for 200 ms (`tokyo:95`, cache object `tokyo:37-41`), then runs `readGitPanelNow` (`tokyo:104-127`): up to four synchronous `execFileSync("git", …)` calls (`tokyo:77`), each with `timeout: 1500` (`tokyo:80`). A slow repo or a held git lock blocks the event loop (input, signals, engine messages) up to about 6 s per refresh. |
| D-508 | D-503: `error` for a failed turn that isn't `chain failed` | `tokyo:415` returns `✗ chain FAILED` for a failed turn with no `error` item. `oneshot:920-921` prints `✗ chain FAILED` for every `-p` verdict that falls through (turn failed, chain not failed). |
| D-507 | D-503 + SPEC §6.2 | `oneshot:917-918` prints `✗ engine exited · turn not recorded as ended` for **every** nonzero `-p` exit that is not a turn or chain failure (`oneShotVerdict`, `oneshot:927-938`, maps all of them to `kind: "exit"`), including usage (2), provider (4), session `-32009` (5), and an engine that exited **after** the turn was recorded as ended (`oneshot:707-719`). The line drops the error code and cause and can be false. |
| D-503 (status) | `unverified` / `interrupted` / `error` words | `statusCenter` (`tokyo:547-580`) returns **no word** (`null`) for: phase `torn-tail` (`tokyo:559-560`); and, in the idle default branch (`tokyo:561-578`), a last turn that is revoked, `failed`, `unknown`, `interrupted`, or has `unverified !== null` (`tokyo:564-571`), and for a completed turn with no passing verify (`tokyo:577`). A seat error on `thread/start` is stored in `seatError` (`app:982`) but never drawn, so the bar says `ready` (`tokyo:563`). |
| D-503 (glyph) | `▲ interrupted` | `tokyo:438` returns the bare word `interrupted` with no glyph. For an answered in-app interrupt the app sets `turn.unverified = "interrupted"` (`app:1324`), so a passing verify reaches `tokyo:430-436` first and draws `▲ seq <S> · head <12> · UNVERIFIED: interrupted`. |

Ledger D-510 (the #54 body says Q1/Q10 "not implemented") is historical; this pin does not edit any merged PR body. It is closed by the record once the build merges.

---

## 2. Scope

### 2.1 Git snapshot (D-502 / D-506)

1. The app keeps **one in-memory git snapshot** (`GitSnapshot`, shape unchanged, `tokyo:20-28`).
2. The snapshot is refreshed **only** at:
   - **startup**: once, in `WitnessApp.start()` (`app:436-453`), before the first frame is drawn (§2.3);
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

Every command keeps: `cwd` = `this.#banner.cwd` (`app:331`); the child environment from `panelGitEnv()` (`tokyo:66-73`), i.e. the ambient environment minus every key in `GIT_REPO_OVERRIDE_KEYS` (`tokyo:51-64`) and every `GIT_CONFIG_*` key, plus `GIT_TERMINAL_PROMPT=0` (`tokyo:68`); stdin ignored, stdout piped, stderr ignored (`tokyo:81`); output trimmed (`tokyo:83`); any error → `null` (`tokyo:84-86`).

Rendering is unchanged: `gitPanelRows` (`tokyo:201-262`) including the not-repo sentence (`tokyo:220-228`) and the Q2 4-column branch clip (`tokyo:229-232`, Q2 still open).

### 2.3 Startup

Order inside `start()` (existing steps `app:437-452` listed, new step marked):

1. Enter the alternate screen, hide the cursor (`app:437`). Kept.
2. Raw mode on (`app:438`). Kept.
3. `bannerExpanded` from the row count (`app:439`). Kept.
4. **New:** start the startup refresh. Until it settles (result or §4 deadline), `paint()` writes nothing. Keys, signals and the quit flow keep working in that window; state they change is drawn by the first paint.
5. Start the 200 ms tick (`app:440-451`). Kept. Its body is unchanged; its `paint()` reads the snapshot only.
6. First paint (`app:452`), after step 4 settled. Kept.

Why the paint gate: today the first frame already waits for a synchronous read (up to the same worst case) and always shows real git data. The gate keeps that look (no new "loading" panel state, which would be a design call; §9 I-5) and the same worst case, but no longer blocks the event loop.

### 2.4 Turn end

The post-turn block of `#send` (`app:796-839`), every existing step in order, new step marked:

1. `await this.#runTurn(...)` (`app:796`). Kept.
2. `if (this.#quit !== null) return;` (`app:797`). Kept. A quit owns the rest: **no** turn-end refresh.
3. `turn.endTime = this.#now()` (`app:798`). Kept.
4. Outcome → `turn.status` / `turn.exitCode` (`app:799-812`). Kept.
5. `phase = "verifying"`; paint (`app:814-816`). Kept.
6. Read-only verify and `#applyVerify` (`app:817-825`). Kept.
7. Phase settle: chain-failed / torn-tail stand, else engine-stopped after an unanswered interrupt, else idle (`app:830-837`). Kept.
8. `#streamSeconds = null`; paint (`app:838-839`). Kept. This paint draws the verdict line.
9. **New:** start the turn-end refresh. Fire-and-forget from `#send`'s point of view; `#send` returns without awaiting it. When it settles with an applicable result (§4.4) the snapshot is replaced and the app paints once.

This runs for every outcome that reaches step 8: `completed`, `failed`, `interrupted`, `timeout`, `violation`, `engine-gone`, and after a chain-failed or torn-tail verify. Exactly one refresh per turn end.

### 2.5 Verdict and status words (D-503 / D-507 / D-508)

The words come from SPEC §6.1 (`SPEC:268-281`) and SPEC §6.2 (`SPEC:283-306`) only. The tables in §3 list every row this pin changes; every other row stays byte-for-byte as it is.

---

## 3. Words

`g.check` / `g.warn` / `g.cross` are `✓` / `▲` / `✗`, or `v` / `!` / the ASCII cross in ASCII mode (`packages/cli/src/app/style.ts:164-166`, `:193-195`). Colours by role: `ok` green, `warn` yellow, `err` red. "Exact" means the whole line, glyph included.

### 3.1 App turn-end line: `verdictOf` (`tokyo:387-440`)

New order of the branches. Every existing branch is listed:

| # | Condition | Line | Role | vs `e3ada80` |
| --- | --- | --- | --- | --- |
| 1 | `turn.revoked` | `${g.cross} ${turn.unverified ?? "chain FAILED"}` | err | Kept (`tokyo:388-391`). Revoked redraw is Q4, open; not touched. |
| 2 | `status === "running"` and the turn has not ended | none | — | Kept (`tokyo:392`), see row 2a. |
| 2a | `status === "running"` but the turn **ended** (`turn.endTime !== null`; today only the protocol-violation path, `app:1244-1247`, `app:1267-1271`) | `${g.cross} ${turn.unverified ?? "engine exited · turn not recorded as ended"}` (the stored violation message when one was stored; the path at `app:1267-1271` stores none) | err | **New.** SPEC §6.2: protocol violation is drawn "same as engine exited", i.e. the same as row 3. Today no line is drawn. |
| 3 | `status === "unknown"` | `${g.cross} ${turn.unverified ?? "engine exited · turn not recorded as ended"}` | err | Kept (`tokyo:393-396`). The stored reason vs the exact §6.2 line is **IRIS I-4**. |
| 4 | verify failed, `failureKind === "torn-tail"` | `${g.warn} torn tail at line <N>: crash residue, not tamper` | warn | Kept (`tokyo:397-402`). |
| 5 | verify failed | `${g.cross} chain FAILED line <N>: <reason>` | err | Kept (`tokyo:403-408`). |
| 6 | `status === "failed"` or an `error` item, with an `error` item | `${g.cross} error[ <code>] <message>` (code omitted when absent) | err | Kept (`tokyo:410-413`). |
| 7 | `status === "failed"` with **no** `error` item | `${g.cross} error` | err | **Changed** from `${g.cross} chain FAILED` (`tokyo:415`, D-508). The §6.2 error shape with code and message both absent, by the same omission rule as row 6. Unreachable from the wire today: a failed `turn/completed` must carry `error` (`packages/cli/src/app/wire.ts:124`) and the app turns it into an `error` item (`app:1223-1233`); an RPC error does the same (`app:1253-1265`). Exact words: **IRIS I-1**. |
| 8 | `verify === null` and verifying | `${g.warn} seq ? · UNVERIFIED yet` | warn | Kept (`tokyo:417-419`). |
| 9 | `status === "interrupted"` | `${g.warn} interrupted` | warn | **Changed + moved up.** Today `tokyo:438` (bare word, no glyph), and shadowed by `tokyo:430-436` because `app:1324` sets `unverified = "interrupted"`. D-503: `▲ interrupted`. Placed after rows 4–5 (a failed chain still wins, SPEC §6.2 "never success") and before rows 10–12. Interaction with a verify that hit the 30 000 ms bound: **IRIS I-3**. |
| 10 | `verify.kind === "interrupted"` (verify deadline) | `${g.warn} UNVERIFIED: verify interrupted` | warn | Kept (`tokyo:420-422`). |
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
| `engine-stopped` | `engine stopped` | err | Kept (`tokyo:555-556`); SPEC §6.2 rows engine exited / idle timeout / unanswered interrupt |
| `session-start-failed` | `session start failed` | err | Kept (`tokyo:557-558`) |
| `torn-tail` | `unverified` | warn | **Changed** from no word (`tokyo:559-560`); D-503 |

Phases `idle` and `launching` (the default branch, `tokyo:561-578`) use this precedence, first match wins. The function never returns `null` for these phases:

| # | Condition | Word | Role | vs `e3ada80` |
| --- | --- | --- | --- | --- |
| 1 | a seat error from `thread/start` is pending (§3.4) | `error` | err | **New** (today `ready`, `tokyo:563`); D-503 "seat … errors", SPEC §6.2 seat row |
| 2 | no turns | `ready` | accent | Kept (`tokyo:563`) |
| 3 | last turn `revoked` | `chain failed` | err | **Changed** from no word. A revoked last turn exists only with phase `chain-failed` (`app:876-884`); this row is defensive. |
| 4 | last turn `failed`, `unknown`, or `running` after it ended (§3.1 row 2a) | `error` | err | **Changed** from no word; D-503 "any failed turn that isn't chain failed", SPEC §6.2 `UNKNOWN` → `error`, protocol → `error` |
| 5 | last turn `interrupted` | `interrupted` | warn | **Changed** from no word; D-503 |
| 6 | last turn verified, `status === "completed"`, `unverified === null` | `ready` | accent | Kept (`tokyo:573-575`), now gated on `unverified === null` explicitly |
| 7 | otherwise (UNVERIFIED reason set, verify deadline, or verify could not run) | `unverified` | warn | **Changed** from no word; D-503 |

The old `if (last.status === "running") return streaming` (`tokyo:576`) is dropped: in `idle` / `launching` a `running` last turn has ended (row 4); a live turn is phase `turn`.

### 3.3 `madc -p` one-line verdict: `oneShotVerdictLine` (`oneshot:889-923`)

Drawn only on tier W with stderr a TTY (`oneshot:857-862`), above the receipt. **The receipt bytes, `--json`, non-TTY output and every exit code stay unchanged**: the receipt's `error` and `exit` rows already carry the class, code and cause (`oneshot:847-866`). Rows in order, first match wins:

| # | Condition | Line | Role | vs `e3ada80` |
| --- | --- | --- | --- | --- |
| 1 | `completed`, chain verified, seq and head present | `${g.check} seq <S> · head <12> · chain VERIFIED` | ok | Kept (`oneshot:898-906`) |
| 2 | `session.chain === "failed"` | `${g.cross} chain FAILED line <N>: <reason>` | err | Kept (`oneshot:907-909`) |
| 3 | exit 0, not verified | `${g.warn} seq <S> · head <12> · UNVERIFIED: <why>` or `${g.warn} UNVERIFIED: <why>` | warn | Kept (`oneshot:910-916`) |
| 4 | the idle deadline fired (`idleTimedOut`, `oneshot:265-279`) | `${g.cross} timeout: no engine message for <ms> ms` (`<ms>` = the configured value, ERR1:174) | err | **New**; SPEC §6.2 idle-timeout row, exact |
| 5 | `finalTurn.status === "interrupted"` | `${g.warn} interrupted` | warn | **New**; D-503 glyph |
| 6 | `error.class` is `turn`, `provider`, `session` or `usage` | `${g.cross} error[ <code>] <message>` from `ErrorOut` (`oneshot:75`): code omitted when `null`, message through `stripControls` | err | **New**; SPEC §6.2 `error` item and seat rows. Replaces `oneshot:921` (`chain FAILED`, D-508) for a failed turn and `oneshot:918` (D-507) for usage / provider / session |
| 7 | `error.class === "engine"` and the chain does not name this turn as ended (`session` is `null` or `session.chain !== "verified"`) | `${g.cross} engine exited · turn not recorded as ended` | err | Kept words (`oneshot:918`), now only where they are true; SPEC §6.2 engine exited and protocol violation rows |
| 8 | `error.class === "engine"` and `session.chain === "verified"` (the engine failed **after** the turn was recorded as ended, e.g. `oneshot:707-719`) | **IRIS I-2** | err | §6.2 has no row. Must not say "turn not recorded as ended" |
| 9 | `error.class === "interrupted"` (signal exit 130/143) and row 5 did not match | **IRIS I-2** | — | §6.2 has no `-p` signal row |

The `Verdict` type (`packages/cli/src/app/verdict.ts:12-17`) and `cardTitle` stay as they are; `oneShotVerdict` (`oneshot:927-938`) may be replaced by the table above. The row 6 and row 7 split keeps D-507's "code and cause" on the line where §6.2 has a slot for them, and in the receipt everywhere.

### 3.4 Seat error on `thread/start` (app)

SPEC §6.2 seat row: `✗ error <code> <message>`, no thread, input re-enabled, the next send retries; status `error` (red). Today `#sessionStartFailed` stores only a formatted string (`app:982`) that nothing draws.

- Store `{ code: number | null, message: string }` (sanitised as at `app:977`).
- Draw it as one note line `${g.cross} error[ <code>] <message>`, role err, the same way the session-start-failed note is drawn (`app:298-304`).
- Clear it at the start of the next `#send` (`app:711`). The exit-code record (`app:981`) is unchanged.

---

## 4. Failure behavior

### 4.1 Every wait and its terminal condition

| Wait | Bound | Terminal condition |
| --- | --- | --- |
| One git command | **1500 ms** (kept, `tokyo:80`), measured from spawn | The reader's own timer settles the command as `null` at 1500 ms whether or not the child has exited, and sends `SIGKILL` to the child. A child that ignores `SIGTERM` therefore cannot hold the refresh. `exit` / `close` / `error` before the timer settles it normally. |
| One refresh | at most 4 commands in sequence → **≤ 6000 ms** plus kill slack | Settles after the last command or after step 1 says not-repo. |
| Startup paint gate (§2.3 step 4) | the refresh bound | The first paint runs as soon as the refresh settles. A quit during the gate runs the normal quit flow (§4.5). |
| Output size | `maxBuffer` 1 MiB per command (Node default, stated explicitly) | Exceeding it settles that command as `null`. |

Nothing else waits on git. `#send`, the verify, the tick and the quit flow never await a refresh.

### 4.2 What the snapshot holds per case

These mappings are today's mappings (`tokyo:104-127`), kept. The words drawn for them are `gitPanelRows` as today. Every case marked Q2 or **IRIS** is a look question this pin does not answer.

| Case | Result | Note |
| --- | --- | --- |
| Not a repo (`rev-parse` prints `false` or exits nonzero) | `not-repo` | Decided, SPEC:160 |
| `git` not installed (spawn `ENOENT`) | `not-repo` | Today's mapping (`tokyo:84-86`, `:106`). **IRIS I-6** |
| Step 1 times out | `not-repo` | Today's mapping. **IRIS I-6** |
| Detached HEAD | `repo`, `branch: "HEAD"` (git's own output) | Q2 open |
| Step 2 fails or times out | `repo`, `branch: ""` | Today's mapping |
| No commits / one commit | `hashes: []` / `[h]` | Q2 open |
| No upstream, or step 4 fails / times out | `ahead: null, behind: null` (row hidden) | Q2 open |
| Malformed step 4 output (not two finite numbers) | `ahead: null, behind: null` | Kept, `tokyo:118-124` |
| Malformed step 3 output | used after trim/split, at most 2 entries, clipped by the panel | Kept, `tokyo:109-113`, `:195-196` |
| Non-UTF-8 bytes | decoded as UTF-8 (U+FFFD for bad bytes), as today (`encoding: "utf8"`, `tokyo:79`) | Kept |

A refresh result replaces the whole snapshot, as every read does today. Whether a failed or timed-out **turn-end** refresh should keep the last good snapshot instead is **IRIS I-6**.

### 4.3 Malformed input

Git output is the only input and is handled by §4.2. The env stripping (`tokyo:51-73`, `d763070`) stays, so an inherited `GIT_DIR` (e.g. from a git hook) cannot retarget the read.

### 4.4 Concurrency

- **At most one git child at a time.** Refreshes run one after another, never in parallel.
- **Generation counter.** Each trigger takes the next generation number. A result is applied only if its generation is still the latest **and** no turn has been sent since its trigger. Any other result is dropped without a paint.
- **Never mid-stream.** When `#send` sends a `turn/start` while a turn-end refresh is in flight, that refresh is cancelled at once: its child gets `SIGKILL` and its result is dropped. The panel keeps the previous snapshot until the next turn end. The startup refresh cannot overlap a turn, because input that sends needs a painted app (§2.3).
- **Paint vs refresh.** Paint reads the snapshot reference once per frame. The snapshot is replaced as a whole (no field-by-field update), so a frame never mixes two refreshes.
- **Event loop.** No refresh step blocks the event loop. Keys, `SIGINT` / `SIGTERM` / `SIGHUP`, the engine reader and the tick keep running during a refresh.

### 4.5 Crash, quit and exit

- The snapshot lives in memory only. Nothing is written to disk, nothing is cached across runs, and nothing survives a crash.
- Every quit and teardown path that clears the tick (`#restore`, `app:1562-1569`; `dispose`, `app:1545-1560`) also cancels an in-flight refresh and sends `SIGKILL` to its child, so no git child outlives the app. SIGKILL of the app itself can leave a git child running until its own exit; it holds no madc state.
- Git failures never change an exit code, never add a `sessionCodes` entry, never write to stdout or stderr (stderr stays ignored, `tokyo:81`), and never change the receipt.

### 4.6 Exit and error codes

Unchanged in every case: the CLI §4 table and the app worst-code ladder (SPEC §6.3, `SPEC:308-334`). The word changes in §3 are display only. `--json` objects, non-TTY bytes, receipt bytes and the `madc -p` exit codes are byte-identical before and after.

### 4.7 Platforms

Linux and macOS are covered by the existing CI suites. On Windows, `execFile("git")` needs `git.exe` on `PATH`, and the kill-on-timeout path uses `child.kill()`; both are **unverified** without Windows CI, and the PR body must say so.

---

## 5. Kept and dropped

**Kept** (each with its cite above): the `GitSnapshot` shape; the four git commands, their order, arguments and parsing; the 1500 ms per-command timeout; `panelGitEnv` and `GIT_REPO_OVERRIDE_KEYS`; `GIT_TERMINAL_PROMPT=0`; stdio; `null` on any error; `gitPanelRows` and its Q2 clip; the not-repo sentence; every `verdictOf` branch not marked changed in §3.1; every `statusCenter` phase not marked changed in §3.2; `oneShotVerdictLine` rows 1–3 and the `engine exited · turn not recorded as ended` words where true; the receipt, `--json`, non-TTY bytes and exit codes; the `start()` and `#send` steps listed in §2.3 and §2.4; the 200 ms tick (it still paints the elapsed time).

**Dropped:**

| What | Where | Why |
| --- | --- | --- |
| `readGitPanel` and its 200 ms cache | `tokyo:37-41`, `:89-101` | It existed only to serve paint-time reads, which D-502 forbids. `readGitPanelNow`'s logic moves to the async reader. |
| `execFileSync` in the panel read | `tokyo:8`, `:77` | Blocks the event loop (D-506). Replaced by an async spawn with the same arguments. |
| The `readGitPanel(…)` call in `#frame()` | `app:331` | Replaced by the stored snapshot. |
| `✗ chain FAILED` for a failed turn | `tokyo:415`, `oneshot:920-921` | D-508 / D-503. |
| The bare `interrupted` word | `tokyo:438` | D-503 `▲ interrupted`. |
| `engine exited · turn not recorded as ended` for usage / provider / session / after-turn exits | `oneshot:917-918` | D-507: false or cause-dropping in those cases. |
| `return null` for torn tail and the idle failure states; `running` → `streaming` in idle | `tokyo:559-560`, `:564-571`, `:576-577` | D-503 words. |
| The unused string `seatError` | `app:982`, `:995` | Replaced by the structured pending seat error (§3.4). |

---

## 6. Required tests

Each test names the mutations it must kill. The PR body lists every mutation with the test that killed it and the failing assertion (the same pattern as COPILOT-PATTERNS 17).

| Id | Test | Kills |
| --- | --- | --- |
| T1 | **Static render path.** `tokyo.ts` has no import from `node:child_process` or `node:fs`. The source of `WitnessApp.#frame`, `paint`, `renderTokyoFrame`, `gitPanelRows`, `transcriptLines`, `verdictOf` and `statusCenter` contains no `execFile`, `execFileSync`, `spawn`, `spawnSync`, `readFileSync`, `statSync`, or call into the git-snapshot module. | **M1** re-add `readGitPanel(...)` (or the new reader) inside `#frame`; **M2** re-add `import { execFileSync }` to `tokyo.ts` |
| T2 | **Paint does not run git.** App with an injected counting git runner (test seam on `AppOptions`). After the startup refresh: 50 `paint()` calls, 25 tick periods, a resize and 20 keys (`Ctrl-B`, `Tab`, `Esc`, letters, `Enter` on empty input, `/new`) leave the git call count unchanged. | **M3** refresh on every paint; **M4** refresh on the tick; **M5** refresh on `Ctrl-B` (or any key) |
| T3 | **Startup.** Exactly one refresh: 4 git calls in a repo, 1 in a non-repo. The first frame written to the TTY already contains that snapshot (branch and hashes, or the not-repo sentence). No frame is written before the refresh settles. | **M6** skip the startup refresh; **M7** first paint before the refresh settles; **M8** run step 2–4 after a not-repo step 1 |
| T4 | **Turn end, per outcome.** For `completed`, `failed`, `interrupted`, idle `timeout`, protocol `violation`, `engine-gone`, chain-failed verify and torn-tail verify: exactly one refresh per turn, and the frame with that turn's verdict line is written before that refresh's first git call. A quit during the turn: zero turn-end refreshes. | **M9** refresh before the verify; **M10** refresh before the step-8 paint; **M11** two refreshes per turn; **M12** no refresh on a `failed` (or `engine-gone`) outcome; **M13** refresh after a quit |
| T5 | **Never mid-stream.** No git call between `turn/start` sent and that turn's verdict paint. A turn-end refresh still in flight when the next `turn/start` is sent: its child gets SIGKILL, its result is never applied, and the panel shows the older snapshot. | **M14** don't cancel on send; **M15** apply a cancelled result |
| T6 | **Serialisation and stale drop.** Two triggers back to back with a slow fake git: never two git children alive at once; only the latest generation's result is applied; exactly one paint per applied result. | **M16** remove the generation check; **M17** allow parallel refreshes |
| T7 | **Timeouts.** A fake `git` on `PATH` that ignores SIGTERM and never exits: each command settles at 1500 ms (lower bound: not before 1500 ms; upper bound 1500 ms plus 500 ms slack), the child is gone afterwards, the snapshot follows §4.2, and a key pressed during the wait is handled before the refresh settles (event loop not blocked). | **M18** go back to `execFileSync`; **M19** remove the reader's own settle timer (wait for child exit only); **M20** kill with SIGTERM only; **M21** timeout 1500 → 3000 |
| T8 | **Mapping table.** One case per §4.2 row using temp repos and fake `git` binaries: not-repo, `git` missing from `PATH`, step-1 timeout, detached HEAD, empty branch output, zero / one commit, no upstream, malformed `rev-list` output (`x y`), output over `maxBuffer`. The existing `GIT_DIR` override case (`packages/cli/src/app/tokyo-night.test.ts:224-240`, `d763070`) moves to the new reader and still passes. | **M22** treat any non-empty step-1 output as a repo; **M23** drop the override stripping; **M24** keep partial ahead/behind on malformed output |
| T9 | **Exit and teardown.** Quit (`Ctrl-D`, SIGINT, SIGTERM) with a refresh in flight: the git child is killed, the exit code and receipt bytes equal the same run without git activity. Git failures (missing, timeout) never add a `sessionCodes` entry and write nothing to stdout or stderr. | **M25** don't kill the child on `#restore`; **M26** record a git failure in `sessionCodes` |
| V1 | **App lines exact.** `verdictOf` for every §3.1 row, both glyph sets (`glyphsFor(false)` and `glyphsFor(true)`), exact string and role. Includes: failed with no error item → `✗ error`; interrupted with a passing verify → `▲ interrupted`; ended-`running` (violation) → `✗ <message>`, and with no stored message → `✗ engine exited · turn not recorded as ended`; no `chain FAILED` without ` line ` anywhere. | **M27** restore `tokyo:415`; **M28** restore bare `interrupted`; **M29** move row 9 below row 12 (shadowing returns); **M30** drop row 2a |
| V2 | **App status words exact.** `statusCenter` for every §3.2 row: word and role. Never `null` in `idle` / `launching`; never `ready` when the last turn is not verified-completed-clean or a seat error is pending. | **M31** torn-tail → `null`; **M32** failed → `null`; **M33** interrupted → `ready`; **M34** seat error → `ready` |
| V3 | **`-p` line exact.** Fake-engine runs on a tier-W TTY for each §3.3 row 1–7: line exact; the receipt that follows, `--json` and non-TTY bytes byte-identical to `e3ada80` for the same run; exit codes unchanged. | **M35** restore `oneshot:921`; **M36** restore the `kind: "exit"` → engine-exited mapping for exit 2 / 4 / 5; **M37** row 7 also for `session.chain === "verified"`; **M38** drop the code from row 6 |
| V4 | **Seat error.** A seat error on `thread/start` draws `✗ error <code> <message>` and status `error`; the next send clears both; the exit code record is unchanged. | **M39** never clear; **M40** not drawn |

Existing tests that assert the old words must be updated in the same commit and listed in the PR body (at least `packages/cli/src/app/tokyo-night.test.ts:289-300` and any `oneshot-card` / `app.test.ts` assertion on `chain FAILED` without a line number or on the bare `interrupted`). No other existing test may be weakened.

---

## 7. Non-goals

- No look change: no new panel state, no loading text, no new colour, glyph or word beyond §3.
- No keypress or timed refresh (D-502).
- Q2 (git edge cases), Q4 (revoked-turn redraw), Q5 (`seq` / `head` source), Q13, Q16–Q18 stay open (D-511, OMARCHY §3.2).
- Line mode and inline (`packages/cli/src/app/line-mode.ts`, `inline.ts`) have no git panel and are not touched.
- No change to the receipt, `--json`, exit codes, protocol, engine, or `packages/engine/**`.
- The Witness frames (`packages/cli/src/app/frames.ts`) are not touched.
- The `-p` torn-tail case (`verifyThread`, `oneshot:973-974`, returns `chain: "failed"` with no torn-tail kind) is not changed here (§9 A-3).
- No edit to OMARCHY, the SPEC source copy, or any merged PR body.

---

## 8. Build and review notes

- Hephaestus builds only after Michael's own go (D-756). Rows marked **IRIS** are built only after Iris answers and Surface folds the answer into this file (same PR, before merge).
- Argus pre-checks this pin before push, and reviews the build against it.
- PR body: name every changed line with its `e3ada80` cite, the mutation table, and "Windows unverified" (§4.7).

---

## 9. Open items

**For Iris (wording / look; this pin does not decide them):**

- **I-1.** App turn-end line for a failed turn with **no** error body (§3.1 row 7). This pin uses `✗ error` (the §6.2 error shape with both optional parts absent) only because `chain FAILED` is ruled out by D-503. It is unreachable from a valid wire today. Confirm or give the words.
- **I-2.** `madc -p` line when (a) the engine fails **after** the turn was recorded as ended (§3.3 row 8, e.g. `engine exited with code <n> after the turn`, `oneshot:717`), and (b) a signal exit (130/143) where the turn was not an answered interrupt (row 9). SPEC §6.2 has no row for either. Should the line carry the cause (e.g. the §6.2 `✗ error[ <code>] <message>` shape) or other words?
- **I-3.** An answered interrupt whose verify then hit the 30 000 ms bound: `▲ interrupted` (this pin's order, §3.1 row 9) or `▲ UNVERIFIED: verify interrupted`? Same question for the status word (`interrupted` vs `unverified`).
- **I-4.** App engine-gone line: `tokyo:393-396` draws the stored cause (e.g. `✗ engine exited (code 1)`, from `app:726`) where SPEC §6.2 / REV62:371 give the exact `✗ engine exited · turn not recorded as ended`. Kept unchanged here so no cause is dropped. Which should it be?
- **I-5.** Should the git panel ever show a state before the startup read lands? This pin avoids one by holding the first paint (§2.3).
- **I-6.** Git panel words when git is missing or a read times out (today both show "the folder isn't a repo"), and whether a failed or timed-out **turn-end** refresh should keep the last good snapshot. Close to Q2.

**For Argus / Clio:**

- **A-1.** Confirm no `Amended by` pointer is needed on OMARCHY (this pin adds failure behavior under OMARCHY §1.3 but changes none of its rows). If Argus reads §4 as an amendment, add one pointer line under OMARCHY's status line.
- **A-2.** OMARCHY's status line (`OMARCHY:3`) and its README row still say "PROPOSED / pending Founder merge" although PR #56 merged it at `49d4c17`. Not edited here.
- **A-3.** The protocol-violation path in the app (`app:1244-1247`, `app:1267-1271`) leaves `turn.status = "running"` and does not stop the engine, while SPEC §6.2 says "engine stops". This pin fixes only the line and the status word (§3.1 row 2a, §3.2 row 4). Whether to stop the engine is a behavior question for a separate ledger row. Likewise the `-p` torn-tail case (§7).
- **A-4.** D-510 (merged #54 body drift) is historical; Clio decides whether this build's merge closes it.

---

## 10. Verification record (this draft)

```sh
git rev-parse origin/main
# → e3ada808fbeb1756afff2787cfbc0ba56a254719
git log --oneline e3ada80 -- packages/cli/src/app/tokyo.ts | head -1
# → d763070 fix(cli): strip repo-override git variables in the Tokyo Night git panel
sha256sum docs/plan/sources/DESIGN-SPEC-omarchy-git-panel.md
# → 4756f4777646fbf5fe9deb65fe4ad8705347ec529f325f073c25a3f2b6234ad5
rg -n "readGitPanel|execFileSync" packages/cli/src --glob '!*.test.ts'
# → tokyo.ts:8, :77, :94, :96, :104; app.ts:40, :331 (plus doctor.ts spawnSync, not in the render path)
rg -n "chain FAILED\`|engine exited · turn" packages/cli/src/app/tokyo.ts packages/cli/src/oneshot.ts
# → tokyo.ts:394, :415; oneshot.ts:918, :921
```

Docs only. No code, CI, package, protocol, JSONL, exit-code or `--json` change in this commit.

Role-Id: architect
