# PIN (proposed): M0 Omarchy CLI, D-756 fix: git panel from a stored snapshot (startup + turn end only), turn-end / status words per D-503 and SPEC §6.2, the engine stop on a protocol violation (D-760), and the `-p` torn-tail line (D-761)

*Surface Architect · 2026-11-29 · Venue: `MADVenturesLLC/MADC` · Status: **proposed until the Founder merges this PR**. Per `docs/plan/README.md:5-9` this file is a draft while proposed; once merged it is frozen and changes only by `Amended by` pointer lines and new files. Build pin for a CLI code fix. Binding only from a Founder merge by exact head SHA. Agents do not merge. The builder (Gemini-4-Neon, D-765) builds only on Michael's own go (D-756).*

*Revision 2 (2026-11-29): folds Argus's pre-check of `ea10750` (`/workspace/madc-reviews/precheck-d756-pin-ea10750.md`: M1–M5, L1–L9, I1–I7, A-1, A-2), Michael's rulings D-760 and D-761, and Iris's settled answers I-1, I-4, I-5.*

*Revision 3 (2026-11-29): folds Iris's spec §13 "Addendum 2026-11-29: D-762 wording" (I-2a, I-2b, I-3, I-6, I-9, exact words). Michael's approval ("approve Iris I-2, I-3, I-6, I-9", 12:24 PM ET) is relayed by Iris in the PR Issues room, 2026-11-29; ledger confirmation by Clio pending; it is not cited as a ledger fact (ledger D-762 still shows it as owed). Also folds Argus's pre-check of `881d199` (`/workspace/madc-reviews/precheck-d756-pin-881d199.md`: N1–N7, Info) and Clio's ledger updates (D-763 opened for the answered idle-timeout stop; D-760 scope; D-515 stays open). Superseded by revision 4: D-762 is now a ledger Ruling.*

*Revision 4 (2026-11-29): folds Argus's pre-check of `bf899e6` (`/workspace/madc-reviews/precheck-d756-pin-bf899e6.md`: M1, L1–L5, Info), Iris's spec §13.1 (I-10a, I-10b, I-11, the I-9 / I-10b `<message>` slot, the I-7 reminder; r3 copy sha256 `59eb3e67…8560`), and Clio's ledger at 12:43 PM ET: D-762 and D-763 are now Founder Rulings (open until a merged build PR delivers them).*

*Revision 5 (2026-11-29): folds Argus's pre-check of `54a455f` (`/workspace/madc-reviews/precheck-d756-pin-54a455f.md`: M1, L1–L5, Info) and Clio's D-764 (Michael's ruling on I-10 / I-11).*

*Revision 6 (2026-11-29): folds Argus's pre-check of `ce9d68c` (`/workspace/madc-reviews/precheck-d756-pin-ce9d68c.md`: M1, L1, Info I-a). In `-p` a signal outranks every violation override, so row 5's note and V3 are corrected. The D-763 stop order is kept, and §4.8 now states what a quit during the stop does (§3.7, V6).*

*Revision 7 (2026-11-29): folds Argus's pre-check of `17ef8b9` (`/workspace/madc-reviews/precheck-d756-pin-17ef8b9.md`, L1; race model in `/workspace/madc-reviews/d756/race-model/`). Fixes the shape of `#finish`'s close of `#stoppingClient`. States that the quit-during-stop ordering relies on equal hop counts through `close()`, not on the final verify. V6 now uses a verify that resolves at once. Adds M98.*

*Revision 8 (2026-11-29): re-cites the live ledger (LEDGER.md `fe39a2eb…2782`, ledger.json `241c2c1f…c70d`; every row line +1, C27 and D-758 / D-759 +3). Adds D-765 (builder Gemini-4-Neon, settled, §9 A-6) and D-766 (the `<message>` strip, pending Michael's confirmation, §9 A-9). Nothing else changes.*

*Revision 9 (2026-11-29): folds Argus's pre-check of `1014c10` (`/workspace/madc-reviews/precheck-d756-pin-1014c10.md`: CLEAR TO PUSH; L1, L2, Info). §8 now names D-766 as open. §9 A-9 lists everything that changes if Michael rejects the strip. The §13.1 source line names D-766.*

*Revision 10 (2026-11-29): D-766 is now a Ruling (Michael, in Clio's 1:1 on 2026-11-29 at 2:10 PM ET: "strip stands"). Re-cites the live ledger (LEDGER.md `0534cc92…8b51`, ledger.json `1d597dc0…9e1c`; row line cites move −1, "Waiting on Michael (0)"). D-766 is settled in Authority, §8, §9 I-9 and A-9; §8 has no unruled item left. Nothing else changes.*

**Read at:** `main` @ **`e3ada808fbeb1756afff2787cfbc0ba56a254719`** (PR #82 merge, M3-A4; re-checked with `git fetch` for this revision). Every `file:line` below is at that SHA unless another SHA is named. `packages/cli/src/app/tokyo.ts` was last changed by `d763070` (2026-10-05); nothing after it touches the CLI files cited here.

**Ledger** (Clio; `/workspace/madc-ledger/LEDGER.md` sha256 `0534cc928f69ad5a50bfef3f6607f4ff7714b3208e9c6bb7aa1bbad8dd5a8b51`, `/workspace/madc-ledger/ledger.json` sha256 `1d597dc0356b2db8787b117bf505cafcde90a7b1b124c363b5f2027b30da9e1c`, both at this revision; "Waiting on Michael (0)" at `LEDGER.md:11`): **D-756** (ruling, `:264`), **D-760** (ruling, `:266`; scope and teardown note in ledger.json D-760 `notes[1]`, 2026-11-29 12:31 PM ET, not rendered in `LEDGER.md:266`), **D-761** (ruling, `:267`), **D-762** (ruling, open, `:268`; Michael to Clio 2026-11-29 12:43 PM ET, "Also approve D-762."), **D-763** (ruling, open, `:269`; Michael to Clio 2026-11-29 12:43 PM ET, "D-763: yes, an answered idle timeout stops the engine in this act."), **D-764** (ruling, open, `:270`; Michael's own words in the PR Issues room, "@Iris approve I-10 and I-11"; ledger.json D-764 `notes[1]` on §13.1's `<message>` prefix strip reads "Michael's words named only I-10 and I-11; recorded as Iris's reading, not judged by Clio."), **D-765** (ruling, open, `:271`; Michael: "the builder for D-756 and all of MADC is Gemini-4-Neon, not Hephaestus."), **D-766** (ruling, open, `:272`; the `<message>` prefix strip; Michael, in Clio's 1:1 on 2026-11-29 at 2:10 PM ET: "strip stands"; §9 A-9), **D-502** (`:166`), **D-503** (`:167`), **D-506** (`:168`), **D-507** (`:169`), **D-508** (`:170`), **D-510** (`:172`), **D-511** (`:173`), **D-514** (carried debt, **open**, owner Surface, `:174`), **D-515** (carried debt, **open**, `:175`), section **C27** (`:1059-1066`, resolved by D-756). D-758 / D-759 (`:798-799`) are the open-risk rows that D-760 / D-761 decided.

**Short names:**
- `SPEC` = `docs/plan/sources/DESIGN-SPEC-omarchy-git-panel-r3.md`, added by this PR: a verbatim copy of Iris's on-box draft `/workspace/madc-design/drafts/tokyo-night-omarchy-git-panel-draft-2026-10-05.md`, sha256 `59eb3e679e929158f6e3a973c4725787bc933358a9e7c51793943378366c8560`, 532 lines. Lines 1–499 are byte-identical to the approved r1 copy `docs/plan/sources/DESIGN-SPEC-omarchy-git-panel.md` (sha256 `4756f4777646fbf5fe9deb65fe4ad8705347ec529f325f073c25a3f2b6234ad5`); lines 1–518 are byte-identical to the r2 copy `docs/plan/sources/DESIGN-SPEC-omarchy-git-panel-r2.md` (sha256 `8aed71e5843c557c89171f447543dad05437776396ee1926b62ab63c5f0357af`, also added by this PR). Lines 500–518 are §13 (D-762 wording); lines 519–532 are §13.1 (I-10, I-11, the `<message>` slot, the I-7 reminder). r1 and r2 stay unedited (`README:10`, "Verbatim research copies are never edited"). So every `SPEC:1-518` cite reads the same in r2 and r3; `SPEC:520-532` exists only in r3.
- `OMARCHY` = `docs/plan/PIN-madc-M0-design-omarchy-git-panel.md` (merged by PR #56 at `49d4c17`; sha256 `73346b12…3b75` at `e3ada80`). OMARCHY line numbers below are `e3ada80`'s; this PR inserts two lines after `OMARCHY:3` (a blank line and the pointer), so on this PR's head every OMARCHY line from `:4` on is two lines lower.
- `REV62` = `docs/plan/sources/DESIGN-SPEC-witness-rev6.2.md` (sha256 `9b575b87…b462fd`; same bytes as Iris's on-box `/workspace/madc-design/DESIGN-SPEC.md`).
- `ERR1` = `docs/plan/PIN-madc-M0-cli-erratum-1.md`.
- `tokyo` = `packages/cli/src/app/tokyo.ts`; `app` = `packages/cli/src/app/app.ts`; `launch` = `packages/cli/src/app/launch.ts`; `oneshot` = `packages/cli/src/oneshot.ts`.

**Authority:**
- **D-756** (Michael, Clio 1:1 2026-11-28 10:13 PM ET, msg t44u, own word **"Fix"**): fix the code to match D-502 and D-503; do not supersede them. Owed: this Surface CLI pin, then a build once Michael gives the go himself.
- **D-760** (Michael, Clio 1:1 2026-11-29 12:12 PM ET, "i agre with surface"): in this act the app stops the engine on a protocol violation, reusing the existing engine-stop teardown, bounded, with failure rows, a test and a mutation (§3.5). Scope: the WitnessApp violation exits `app:1242-1248` and `app:1267-1271` only (the D-760 row `LEDGER.md:266` sources exactly `app.ts#L1244-L1271` at `e3ada80`); line mode and inline are not ruled (§7; ledger.json D-760 `notes[1]`).
- **D-763** (ruling, open, ledger `:269`): in this act an answered idle timeout stops the engine. This widens D-756 beyond D-760: the engine-stop scope of this pin is the D-760 app violation paths (`app:1242-1248`, `app:1267-1271`) plus the answered idle timeout (`app:1322-1325`), and nothing else (§3.5, §3.7).
- **D-761** (same message): in this act `madc -p` shows a torn tail separately in the human line only; `--json` `session.chain` stays `"failed"`; any `--json` change needs its own ruling (§3.6).
- **D-502**: "git refresh once at startup and once at each turn end (after the verdict line); never on paint, never mid-stream, no keypress refresh in this look." Same text: SPEC:159, OMARCHY:61.
- **D-503**: status-bar center `unverified` (yellow) for UNVERIFIED / torn tail / verify-timeout; `interrupted` (yellow) for an answered interrupt; `error` (red) for seat / protocol / `error` items and any failed turn that isn't `chain failed`. Turn-end lines keep SPEC §6.2; interrupt glyph `▲ interrupted` (yellow). `NOT STARTED` / `UNKNOWN` / `INPROGRESS` verbatim in the exit receipt only. Same text: SPEC:285, OMARCHY:63-75.
- **Iris, settled answers** (PR Issues room, 2026-11-29 ~12:15 PM ET, answering this pin's I-1..I-6 at `ea10750`; checked against the approved Omarchy draft sha256 `4756f477…34ad5`; recorded by Clio in D-762 `:268` as "I-1, I-4, I-5 she says are settled by the approved Omarchy draft"): **I-1** a failed turn with no error body draws `✗ error` in red with status `error` (the SPEC §6.2 error shape with both optional parts omitted); **I-4** the app engine-gone line is the exact SPEC:294 line `✗ engine exited · turn not recorded as ended`, not the stored cause; **I-5** no panel state before the startup read; keep the held first paint. Folded in §3.1, §2.3.
- **Iris, D-762 wording** (SPEC §13, `SPEC:501-518`, sha256 `8aed71e5…f0357af`; ruled: ledger D-762 `:268`): **I-2a** `✗ engine exited after the turn ended · code <n>` (err, `-p`); **I-2b** `▲ interrupted (<SIGINT|SIGTERM>)` (warn, `-p`); **I-3** `▲ interrupted · UNVERIFIED: verify did not finish in 30000 ms` (warn, status `unverified`); **I-6** `git not available` / `git timed out` (muted, panel), and a failed or timed-out turn-end refresh shows that failure instead of keeping the last good snapshot; **I-9** `✗ protocol violation after the turn ended: <message>` (err, status `error`, row E5). Quoted exactly; folded in §3.1, §3.2, §3.3, §4.2, each row marked "Iris §13; ruled D-762". ASCII per SPEC §7 (`SPEC:344-362`, restated at `SPEC:518`): `✗`→`x`, `▲`→`!`, `·` stays.
- **Iris, §13.1** (`SPEC:519-532`; the header `SPEC:520` records `Michael approved "approve I-10 and I-11" in the PR Issues room, 2026-11-29 12:42 PM ET`; ruled: ledger D-764 `:270`, §9 A-7): **I-10a** `✗ engine killed after the turn ended · <SIGNAL>` (err, status `error`, `-p`, `SPEC:524`); **I-10b** `✗ protocol violation after the turn ended: <message>` (the I-9 line, `-p`, `SPEC:525`); **I-11** placement of the I-6 words (`SPEC:526`); the `<message>` slot of I-9 and I-10b (`SPEC:528`; Iris's reading under D-762, per ledger.json D-764 `notes[1]`; ruled by ledger D-766, `LEDGER.md:272`, Michael: "strip stands", §9 A-9); the I-7 reminder (`SPEC:530`). Folded in §3.1, §3.3, §4.2.
- Apart from Iris's words above, this pin makes **no design call**.

**Vehicle:** new file. Against SPEC §6.2 it adds only: I-1's `✗ error` (§3.1 row 7, the §6.2 error shape with both optional parts omitted), the SPEC §13 words (`SPEC:508-516`): I-2a / I-2b (§3.3 rows 8, 9), I-3 (§3.1 row 9a), I-6 (§4.2), I-9 (§3.1 row E5), and the SPEC §13.1 words (`SPEC:524-528`): I-10a / I-10b (§3.3 rows 8k, 8v), I-11 (§4.2). It also amends OMARCHY §1.4's status table (§3.2), which is D-514's subject (§9). So this PR adds one `Amended by` pointer line under `OMARCHY:3` (README:5-9, COPILOT-PATTERNS 20; Argus A-1). `OMARCHY:3` itself is not edited. The PR also adds the verbatim source copies `docs/plan/sources/DESIGN-SPEC-omarchy-git-panel-r2.md` and `-r3.md` (r1 stays unedited) and touches `docs/plan/README.md` (index rows for this file, r2 and r3, and the OMARCHY row's status, §8).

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

1. The app keeps **one in-memory git snapshot** (`GitSnapshot`, `tokyo:20-28`). Its two existing kinds are unchanged; it gains `{ kind: "git-missing" }` and `{ kind: "git-timeout" }` for Iris I-6 (§4.2).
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
| 1 | `git rev-parse --is-inside-work-tree`; anything but the exact trimmed output `true` → `{ kind: "not-repo" }`, and the refresh stops (no further commands). **Except (I-6):** spawn `ENOENT` → `git-missing`; settled by the 1500 ms timer → `git-timeout` (§4.2) | `tokyo:105-106` |
| 2 | `git rev-parse --abbrev-ref HEAD`; `null` → `""` | `tokyo:107` |
| 3 | `git log -2 --abbrev=6 --format=%h`; split on `\n`, trim, drop empty, keep at most 2 | `tokyo:108-113` |
| 4 | `git rev-list --left-right --count HEAD...@{upstream}`; split on whitespace; both parts finite numbers → `ahead` / `behind`, else both `null` | `tokyo:114-125` |
| 5 | result `{ kind: "repo", branch, hashes, ahead, behind }` | `tokyo:126` |

Every command keeps: `cwd` = `this.#banner.cwd` (`app:331`); the child environment from `panelGitEnv()` (`tokyo:66-73`), i.e. the ambient environment minus every key in `GIT_REPO_OVERRIDE_KEYS` (`tokyo:51-64`) and every `GIT_CONFIG_*` key, plus `GIT_TERMINAL_PROMPT=0` (`tokyo:68`); stdin ignored, stdout piped, stderr ignored (`tokyo:81`); output trimmed (`tokyo:83`); UTF-8 decoding (`tokyo:79`); any other error → `null` (`tokyo:84-86`). **Changed for I-6:** a command settled by the 1500 ms timer, or whose spawn fails with `ENOENT`, no longer becomes `null`; it ends the refresh with `git-timeout` / `git-missing` at whichever step it happens (no further commands run). The timeout stays 1500 ms per command, but how it ends a command changes (§4.1, §5 Changed).

Rendering is unchanged for `repo` and `not-repo`: `gitPanelRows` (`tokyo:201-262`) including the not-repo sentence (`tokyo:220-228`) and the Q2 4-column branch clip (`tokyo:229-232`, Q2 still open). The two I-6 kinds are drawn as in §4.2.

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
7. Phase settle: chain-failed / torn-tail stand, else engine-stopped after an in-turn engine stop, else idle (`app:830-837`). Kept; the flag it reads (`#engineStoppedAfterInterrupt`, `app:833`) is now also set by the §3.5 and §3.7 stops (the builder may rename it, e.g. `#engineStoppedInTurn`; every reader keeps its meaning: `app:833`, `app:1419`, reset at `app:705`).
8. `#streamSeconds = null`; paint (`app:838-839`). Kept. This paint draws the verdict line.
9. **New:** start the turn-end refresh. Fire-and-forget from `#send`'s point of view; `#send` returns without awaiting it. When it settles with an applicable result (§4.4) the snapshot is replaced and the app paints once.

This runs for every outcome that reaches step 8: `completed`, `failed`, `interrupted`, `timeout`, `violation`, `engine-gone`, and after a chain-failed or torn-tail verify. Exactly one refresh per turn end.

### 2.5 Words and engine stops (D-503 / D-507 / D-508 / D-760 / D-761)

The words come from SPEC §6.1 (`SPEC:268-281`), SPEC §6.2 (`SPEC:283-306`), Iris's settled I-1 / I-4, SPEC §13 (`SPEC:501-518`) and §13.1 (`SPEC:519-532`). §3 lists every row this pin changes; every other row stays byte-for-byte as it is. There is no kept divergence from SPEC §6.2 left: row 10 now uses SPEC:292 (I-7).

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
| E | `turn.stopCause !== null` | sub-rows E1–E6, first match wins | — | **New** (replaces the ea10750 row 2a). |
| E1 | … and verify failed, `failureKind === "torn-tail"` | `${g.warn} torn tail at line <N>: crash residue, not tamper` | warn | Same words as row 4 (SPEC:293 yellow). |
| E2 | … and verify failed | `${g.cross} chain FAILED line <N>: <reason>` | err | Same words as row 5. |
| E3 | … and `kind === "idle-timeout"` | `${g.cross} timeout: no engine message for <ms> ms` | err | **New**, SPEC:295 exact. Today `▲ seq … UNVERIFIED: interrupted` (answered) or the unanswered line (not answered). Idle timeout wins over the unanswered-interrupt line because the timeout caused that interrupt (REV62:1034 IQW-3: "It then shows `╳ timeout …`"). |
| E4 | … and `kind === "interrupt-unanswered"` | `${g.cross} interrupt not answered in 2 s · engine stopped` | err | Kept words (today drawn through `turn.unverified`, `app:1315`, `tokyo:393-396`); SPEC:296 exact. |
| E5 | … and `kind === "violation"` and the chain recorded this turn's end (`verify.kind === "verified"` and `unverified === null`, which `#applyVerify` sets only when the last `turn.end` names this turn, `app:937`; otherwise `app:951-953` leaves it non-null) | `${g.cross} protocol violation after the turn ended: <message>`; `<message>` = the violation cause with one leading `protocol violation: ` removed: the match is anchored at the start of the string, case-sensitive, and removes one occurrence only (a cause without the prefix is used as is); then `sanitizeText` (as `app:1260`). Slot definition: `SPEC:528` (§13.1) | err | **New**, Iris I-9, `SPEC:516` exact (Iris §13; ruled D-762). Why the strip: at `e3ada80` every turn-level violation cause the app raises already starts with `protocol violation: ` (`app:1063`, `:1103`, `:1107`, `:1130`, `:1132`, `:1148`, `:1150`, `:1172`, `:1181`, `:1236`; also the pre-turn `:740`, `:761`), so without it the prefix prints twice (Argus M1). One cause has no prefix: `malformed error response` (`packages/engine/src/client.ts:183`), used as is. "turn not recorded as ended" would be false here (Argus M3 b). Status `error` (§3.2). |
| E6 | … and `kind === "violation"` otherwise | `${g.cross} engine exited · turn not recorded as ended` | err | **New**; SPEC:298 "same as engine exited" → SPEC:294 exact. True after the §3.5 stop. |
| 3 | `status === "unknown"` (engine gone, `#engineGone`, `app:961-964`) | `${g.cross} engine exited · turn not recorded as ended` | err | **Changed** from `${g.cross} ${turn.unverified ?? …}` (`tokyo:393-396`); Iris I-4 settled: the exact SPEC:294 line, not the stored cause. The cause stays in `sessionCodes` (`app:966`) and the exit receipt. |
| 4 | verify failed, `failureKind === "torn-tail"` | `${g.warn} torn tail at line <N>: crash residue, not tamper` | warn | Kept (`tokyo:397-402`). |
| 5 | verify failed | `${g.cross} chain FAILED line <N>: <reason>` | err | Kept (`tokyo:403-408`). |
| 6 | `status === "failed"` or an `error` item, with an `error` item | `${g.cross} error[ <code>] <message>` (code omitted when absent) | err | Kept (`tokyo:410-413`). |
| 7 | `status === "failed"` with **no** `error` item | `${g.cross} error` | err | **Changed** from `${g.cross} chain FAILED` (`tokyo:415`, D-508). Iris I-1 settled: the §6.2 error shape with code and message both omitted. Unreachable from a valid wire today (`packages/cli/src/app/wire.ts:124`; `app:1223-1233`; `app:1253-1265`). |
| 8 | `verify === null` and verifying | `${g.warn} seq ? · UNVERIFIED yet` | warn | Kept (`tokyo:417-419`). |
| 9a | `status === "interrupted"` and `verify.kind === "interrupted"` (the per-turn verify hit `VERIFY_DEADLINE_MS` = 30 000, `packages/cli/src/app/verify.ts:12`, set at `app:856`) | `${g.warn} interrupted · UNVERIFIED: verify did not finish in 30000 ms` | warn | **New**, Iris I-3, SPEC:510 exact (Iris §13; ruled D-762). `30000` is the literal digits of SPEC:510 (no separator). Status `unverified` (§3.2 row 6a). Above row 9 so it wins. |
| 9 | `status === "interrupted"` | `${g.warn} interrupted` | warn | **Changed + moved up.** Today `tokyo:438` (bare word, no glyph), shadowed by `tokyo:430-436` because `app:1324` sets `unverified = "interrupted"`. D-503: `▲ interrupted`. Below rows E, 4, 5 (a stop cause or a failed chain wins; an idle-timeout turn is never drawn as a user interrupt). A verify that hit the 30 000 ms bound is row 9a. |
| 10 | `verify.kind === "interrupted"` (per-turn verify hit `VERIFY_DEADLINE_MS`) | `${g.warn} UNVERIFIED: verify did not finish in 30000 ms` | warn | **Changed** from `${g.warn} UNVERIFIED: verify interrupted` (`tokyo:420-422`). I-7 settled: the SPEC §6.2 per-turn row (`SPEC:292`), restated by Iris in §13.1 (`SPEC:530`): `verify interrupted` is for the final verify only. Status `unverified` (§3.2 default row 9). The receipt reason `turn.unverified = "verify interrupted"` (`app:857`, read at `app:396`) and the final-verify path (`app:1439-1444`) are kept byte-for-byte. |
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
| `engine-stopped`, last turn `stopCause.kind === "violation"` | `error` | err | **New**; SPEC:298 / D-503 "protocol … errors"; for row E5 also SPEC:516 (I-9) |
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
| 5 | last turn `stopCause` is `idle-timeout` or `interrupt-unanswered` | `engine stopped` | err | **New**, defensive (after §3.5, §3.7 and the unanswered stop such a turn is in phase `engine-stopped`). For an answered idle timeout `engine stopped` is true because D-763 (ruled, `:269`) stops the engine (§3.7); this, with phase `engine-stopped` for engine exited and unanswered interrupt, covers D-514 (§9) |
| 6 | last turn `failed`, `unknown`, or `running` after it ended | `error` | err | **Changed** from no word; D-503 "any failed turn that isn't chain failed", SPEC:302 `UNKNOWN` → `error` |
| 6a | last turn `interrupted` and its `verify.kind === "interrupted"` | `unverified` | warn | **New**, Iris I-3 (SPEC:510 status word; Iris §13; ruled D-762); D-503 "verify-timeout" |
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
| 5 | `finalTurn.status === "interrupted"` **and** `error.class === "interrupted"` | `${g.warn} interrupted` | warn | **New**; D-503 glyph. Gated on the class (Argus L2). Two cases reach it. First, a user SIGINT the engine answers: `onSigint` sets `signalExit` at once (`oneshot:236`), so every violation override is skipped (`oneshot:722`, `:733`, `:743`, `:752`, which all need `signalExit === null`; `:721` "a signal exit still wins below"), and `oneshot:785-792` sets exit 130 and class `interrupted`. A non-JSON line after that SIGINT still draws this row, `▲ interrupted`, yellow, exit 130. Second, an engine that reports `status: "interrupted"` on its own, with no signal: class `interrupted`, exit 1 (`oneshot:695-696`). If a post-close protocol violation follows that, it overrides to class `engine`, exit 3 (`oneshot:720-758`). Row 5's class gate then fails; the engine wrote `turn.end` for the turn, so `verifyThread` returns `chain: "verified"` (`oneshot:984-993`), and the first match is row 8v, red (I-10b, `SPEC:525`). In `-p` an answered interrupt can only come from a user signal; the idle deadline's soft interrupt matches row 4 first |
| 6 | `error.class` is `turn`, `provider`, `session` or `usage` | `${g.cross} error[ <code>] <message>` from `ErrorOut` (`oneshot:75`): code omitted when `null`, message through `stripControls` | err | **New**; SPEC:299-300. Replaces `oneshot:921` (`chain FAILED`, D-508) for a failed turn and `oneshot:918` (D-507) for usage / provider / session |
| 7 | `error.class === "engine"` and the chain does not name this turn as ended (`session` is `null` or `session.chain !== "verified"`) | `${g.cross} engine exited · turn not recorded as ended` | err | Kept words (`oneshot:918`), now only where they are true; SPEC:294, SPEC:298 |
| 8v | `error.class === "engine"`, `session.chain === "verified"` and `postCloseViolation === true` (a protocol violation found after the turn was recorded as ended, `oneshot:720-758`) | `${g.cross} protocol violation after the turn ended: <message>`; `<message>` = `error.message` with the same anchored, one-occurrence strip as row E5 (`SPEC:528`), through `stripControls` (e.g. `oneshot:726` → `non-JSON line on engine stdout`; the `:741` messages come from `packages/cli/src/app/wire.ts:190-201`, all prefixed) | err | **New**, Iris I-10b, `SPEC:525` exact (Iris §13.1; ruled D-764). Listed before row 8 (first match wins), so a violation never draws the exit-code line; row 8 also requires `postCloseViolation === false` |
| 8 | `error.class === "engine"`, `session.chain === "verified"`, `afterTurnExitCode !== null` and `postCloseViolation === false` (see below) | `${g.cross} engine exited after the turn ended · code <n>` (`<n>` = `afterTurnExitCode`) | err | **New**, Iris I-2a, SPEC:508 exact (Iris §13; ruled D-762). Replaces the false `oneshot:918` line for this case |
| 8k | `error.class === "engine"`, `session.chain === "verified"`, `postCloseViolation === false` and `afterTurnKillSignal !== null` (the engine was killed after the turn, `engineExit === null` at `oneshot:711-716`) | `${g.cross} engine killed after the turn ended · <SIGNAL>`; `<SIGNAL>` = `afterTurnKillSignal` | err | **New**, Iris I-10a, `SPEC:524` exact (Iris §13.1; ruled D-764) |
| 8z | `error.class === "engine"`, `session.chain === "verified"`, rows 8v, 8 and 8k did not match (no known path at `e3ada80`; defensive) | `${g.cross} error <message>` from `ErrorOut` (`oneshot:75`), code omitted, message through `stripControls` | err | Defensive: the SPEC §6.2 error shape of row 6 (`SPEC:299`), never today's false `oneshot:918` line (Argus N3) |
| 9 | `error.class === "interrupted"` (signal exit 130/143) and row 5 did not match | `${g.warn} interrupted (<SIGINT\|SIGTERM>)`: `SIGINT` when `exit === EXIT.sigint` (130), `SIGTERM` when `exit === EXIT.sigterm` (143) (`packages/cli/src/exit-codes.ts:13-14`; `exit = signalExit` at `oneshot:785-786`) | warn | **New**, Iris I-2b, SPEC:509 exact (Iris §13; ruled D-762; her "(receipt words)" note is an annotation outside the backticks, not part of the line). The backslash is only the GFM table escape, as at `SPEC:509`; the build draws one signal name in place of the `<…>` slot |

**Three locals in `runOneShot`** (all initially `null` / `false`; passed to `oneShotVerdictLine` as separate arguments; none is added to `error`, `SessionOut`, the receipt data `oneshot:849-856`, or `--json` `oneshot:802-819`):
- `afterTurnExitCode` (I-2a's `<n>`): set to `engineExit` inside the `oneshot:707-719` branch only when `engineExit` is a number (the `:717` message case).
- `afterTurnKillSignal` (I-10a's `<SIGNAL>`): set inside the same branch only when `engineExit === null` (`oneshot:711-716`), to `client.child.signalCode`: the outside signal in the `:715` case, or `SIGKILL` sent by `close`'s own timer (`packages/engine/src/client.ts:286`) in the `:716` case. `close` is awaited at `oneshot:678`.
- `postCloseViolation`: set to `true` inside each of the four protocol-violation overrides (`oneshot:722-728`, `:733-742`, `:743-749`, `:752-758`) when its `fail(...)` runs. Rows 8v (first), 8 and 8k read it, so a violation found after the turn never draws I-2a or I-10a.

**Signal precedence** (re-walked at `e3ada80`). With `signalExit` set, `oneshot:785-792` forces exit 130 / 143 and class `interrupted`, after every override. The only rows a signal run can reach are 2t / 2 (chain FAILED; the verify runs first, as today at `oneshot:907`), 4 (the idle deadline fired first, then a SIGINT forced the stop: the line names the deadline, matching the receipt's kept message `timeout: …` at `oneshot:268-272`, `:790`), 5 (the turn reports `interrupted`) and 9 (any other case). Row 1 needs exit 0 (`oneshot:930-932`), and so does row 3. Rows 6, 7, 8v, 8, 8k and 8z need a class other than `interrupted`, so a signal run never reaches them.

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

**Teardown used:** the stop is `close(KILL_AFTER_MS)` as at `app:1317` (the unanswered-interrupt stop), **not** `#engineGone` (`app:957-970`), which never closes the client (it cancels waiters, marks the turn and records exit 3). D-760 (`LEDGER.md:266`) reads "reusing the engine-gone teardown"; Clio's note in ledger.json D-760 `notes[1]` (2026-11-29 12:31 PM ET; ledger.json sha256 `1d597dc0…9e1c`) records Argus's point that `#engineGone` never closes the client and that the pin uses `close(KILL_AFTER_MS)` as at `app:1317`, "mechanism is a pin detail". `LEDGER.md:266` does not render that note.

`#finish` (`app:1410-1424`), `dispose` (`app:1545-1560`) and `#restartEngine` (`app:691-708`) also close `#stoppingClient` when it is set (`close` on an exited child returns at once). `#finish` does it with exactly `await sc.close(KILL_AFTER_MS).catch(() => null)`, the same shape as `app:1420` and §3.7 step 2. It never awaits `sc.exited` directly (§4.8, M98). Failure rows: §4.8.

### 3.6 `-p` torn-tail kind without changing `--json` (D-761)

- `verifyThread` (`oneshot:965-994`) keeps returning the same `SessionOut` object, byte-identical when serialised. It additionally hands back the failure kind **outside** that object, e.g. `{ session: SessionOut, failureKind: SessionFailureKind | null }` (`SessionFailureKind` = `"torn-tail" | "integrity"`, `packages/engine/src/session-store.ts:1129`, taken from `v.kind` of the existing `verifySessionFile` call at `oneshot:972`). No new property is added to `SessionOut` or to any object that reaches `JSON.stringify` (`oneshot:802-819`) or the receipt (`oneshot:847-866`).
- The caller (`oneshot:771`) keeps `session` as today and passes `failureKind` only to `oneShotVerdictLine` (§3.3 row 2t).
- Unchanged: `--json` `session.chain` stays `"failed"` with the same `line` / `reason`; the exit-5 rule (`oneshot:774-783`) and the receipt's `chain FAILED line N: …` text stay; non-TTY and tier A output stay. Only the tier-W human line changes.

### 3.7 Idle timeout in the app (SPEC:295; D-763)

- The idle deadline (`app:1045-1055`) keeps its `sessionCodes` record (`app:1046-1052`) and its `turn.unverified` write (`app:1053`), and additionally sets `turn.stopCause = { kind: "idle-timeout", ms: deadline }` before `softInterrupt` (`app:1054`).
- Unanswered grace (`app:1303-1320`): kept as is (its own stop, `app:1317`). `stopCause` stays `idle-timeout` (first writer wins), so row E3 draws the timeout line, not the unanswered line.
- **Answered grace** (`app:1322-1325`) when `stopCause.kind === "idle-timeout"`: the status / `unverified` writes stay as they are (receipt bytes unchanged), but they **must not** change what is drawn: the line comes from row E3 (D-503 / SPEC:295 words), never `interrupted`.
- **Answered idle timeout stops the engine (D-763, ruled, ledger `:269`).** Stop the engine with the §3.5 steps 2–4 (detach, `close(KILL_AFTER_MS)`, in-turn stop flag, `engine-stopped`), at the top of the answered branch, **before** the kept writes at `app:1322-1324` (which then run unchanged). While the child exits the turn is still `running`, so the detach is what keeps the exit watcher (`app:724-727`: fires only while `this.#client === c` and the turn is `running`) from calling `#engineGone` (`app:957-970`), which would add a second `EXIT.engine` entry and overwrite the turn's `status` / `unverified` / `endTime`; status `engine stopped` (§3.2), which SPEC:295 shows and which is true only because of the stop. Today the app settles to `idle` on the same engine and thread (`app:833-836`). After the stop, the next `Enter` runs `#restartEngine` (`app:691-708`), which closes the old client and clears turns, thread, session path and last verify (`app:695-706`), so the next send starts a fresh engine and a new session, as for any engine stop (`app:563`). **Answered branch order** (every step kept): (1) `const c = this.#client; this.#client = null; this.#stoppingClient = c;` (detach); (2) `await c?.close(KILL_AFTER_MS).catch(() => null)`, then `this.#stoppingClient = null`; (3) the in-turn stop flag, `this.phase = "engine-stopped"`, `this.#streamSeconds = null`; (4) kept `turn.status = "interrupted"` (`app:1322`); (5) kept `turn.inAppInterrupted = true` (`app:1323`); (6) kept `turn.unverified = "interrupted"` (`app:1324`); (7) kept `return "interrupted"` (`app:1325`). After that, `#send` runs its kept steps from `app:797`. **Why the writes are not moved first** (Argus ce9d68c L1, option 2): with status `interrupted` written before the stop, the watcher's `status === "running"` test (`app:725`) is already false, and every other reader closes whichever client it holds (`#finish` `app:1415-1424`, `dispose` `app:1550-1553`, `#restartEngine` `app:695-697`). Two `close` calls on one child settle on the same `exited` (`client.ts:284-292`). A missing detach would then change nothing observable, and no behavior test could kill M96. A quit during the stop is in §4.8. D-763 widens D-756 beyond D-760; the engine-stop scope of this pin is these two cases only (Authority).
- A user-initiated interrupt (`stopCause === null`) is unchanged.
- Exit code unchanged: 3, from the existing `app:1046-1052` record.

---

## 4. Failure behavior

### 4.1 Every wait and its terminal condition

| Wait | Bound | Terminal condition |
| --- | --- | --- |
| One git command | **1500 ms** (kept value, `tokyo:80`), measured from spawn | The reader's own timer settles the command as **timed out** at 1500 ms whether or not the child has exited or closed its pipes, and sends `SIGKILL` to the child; the refresh then ends with `git-timeout` (§4.2, I-6). A child that ignores SIGTERM, or a grandchild that keeps stdout open, therefore cannot hold the refresh. `exit` / `close` / `error` before the timer settles it normally. |
| One refresh | at most 4 commands in sequence → **≤ 6000 ms** plus kill slack | Settles after the last command, after step 1 says not-repo, or at the first timed-out or `ENOENT` command (I-6). |
| Startup (§2.3 step 4) | the refresh bound | `start()` continues as soon as the refresh settles. A quit during it runs the normal quit flow (§4.5). |
| Output size | `maxBuffer` 1 MiB per command (Node default, stated explicitly) | Exceeding it settles that command as `null`. |
| Engine stop (§3.5, §3.7) | `KILL_AFTER_MS` = 1000 ms, then SIGKILL, then the exit is awaited | SIGKILL cannot be ignored by the direct child, so the stop settles about 1 s after it starts. |

Nothing else waits on git. `#send`, the verify, the tick and the quit flow never await a refresh.

### 4.2 What the snapshot holds per case

These mappings are today's mappings (`tokyo:104-127`), kept, except the rows marked **Changed (I-6)**. The words drawn for `repo` / `not-repo` are `gitPanelRows` as today. Every case marked Q2 is a look question this pin does not answer.

| Case | Result | Note |
| --- | --- | --- |
| Not a repo (`rev-parse` prints `false` or exits nonzero) | `not-repo` | Decided, SPEC:160 |
| `git` not installed (spawn `ENOENT`, at any step) | `git-missing` → panel `git not available`, muted | **Changed (I-6)**, SPEC:513 (Iris §13; ruled D-762). Today `not-repo` (`tokyo:84-86`, `:106`) |
| Any of steps 1–4 settled by the 1500 ms timer | `git-timeout` → panel `git timed out`, muted | **Changed (I-6)**, SPEC:514 (Iris §13; ruled D-762). Today step 1 → `not-repo`, steps 2–4 → `null` fields (`tokyo:84-86`) |
| Detached HEAD | `repo`, `branch: "HEAD"` (git's own output) | Q2 open |
| Step 2 fails (not a timeout) | `repo`, `branch: ""` | Today's mapping |
| No commits / one commit | `hashes: []` / `[h]` | Q2 open |
| No upstream, or step 4 fails (not a timeout) | `ahead: null, behind: null` (row hidden) | Q2 open |
| Malformed step 4 output (not two finite numbers) | `ahead: null, behind: null` | Kept, `tokyo:118-124` |
| Malformed step 3 output | used after trim/split, at most 2 entries, clipped by the panel | Kept, `tokyo:109-113`, `:195-196` |
| Non-UTF-8 bytes | decoded as UTF-8 (U+FFFD for bad bytes), as today | Kept, `tokyo:79` |
| Output over `maxBuffer` | that command `null`, as any other error | Kept (not a timeout) |

A refresh result replaces the whole snapshot, as every read does today. **Turn-end refresh fails or times out (I-6, SPEC:515; Iris §13; ruled D-762):** the panel shows that failure (`git not available` / `git timed out`) and does **not** keep the last good snapshot. The same holds at startup.

**Drawing the I-6 kinds** (I-11, `SPEC:526`, Iris §13.1): muted (code role `dim`, the role the not-repo sentence uses at `tokyo:224`), placed in the panel's 12-column content area where the not-repo sentence goes, wrapped at spaces (`git not` / `available`, `git timed` / `out`; the same pre-wrap style as `tokyo:221-222`), then blank rows to the panel height (the same 5 content rows as the not-repo sentence). Words unchanged, no glyph, so ASCII mode draws the same bytes.

A **cancelled** turn-end refresh (§4.4, a new send) or a stale one is not a failure: it produces no result, and the panel keeps the previous snapshot until the next refresh settles.

### 4.3 Malformed input

Git output is the only input and is handled by §4.2. The env stripping (`tokyo:51-73`, from `d763070`) stays, so an inherited `GIT_DIR` (e.g. from a git hook) cannot retarget the read; T8 now tests it directly.

### 4.4 Concurrency

- **At most one git child at a time.** Refreshes run one after another, never in parallel.
- **Generation counter.** Each trigger takes the next generation number. A result is applied only if its generation is still the latest **and** no turn has been sent since its trigger. Any other result is dropped without a paint.
- **Never mid-stream.** The cancel point is in `#send`, right after the turn record is created and the phase flips to `turn` (`app:789-791`), which is before `#runTurn` (`app:796`) and so before the `turn/start` request (`app:1081`). There, an in-flight turn-end refresh is cancelled synchronously: its child gets SIGKILL, it spawns no further command, and its result is dropped. The panel keeps the previous snapshot until the next turn end (a cancel is not an I-6 failure, §4.2). (The killed child may take a few ms to be reaped by the OS; no git process is **started** after the cancel point.) The startup refresh cannot overlap a turn (§2.3: sends start only after `start()` resolves).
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

### 4.8 Engine stop failure rows (D-760, §3.5; D-763, §3.7)

| Case | Behavior |
| --- | --- |
| Stop timeout | `close(KILL_AFTER_MS)` sends SIGKILL after 1000 ms and awaits the exit; the direct child cannot ignore SIGKILL, so the stop settles. `close` rejecting is caught (`.catch(() => null)`), and the stop still settles in `engine-stopped`. |
| Engine already gone | `close` on an exited child returns the recorded exit at once (`client.ts:288` awaits the already-settled `exited`); the timer is cleared. No `#engineGone` call (the client was detached in step 2 / §3.7 step 1), so no second `sessionCodes` entry. |
| Engine exits on its own during the stop | Same as above: the watcher at `app:724-727` sees `this.#client !== c` and does nothing. |
| Quit racing the stop | `#quit` is set while `close` is pending: `#finish` (`app:1410-1424`) also closes `#stoppingClient` with `KILL_AFTER_MS`; both `close` calls settle on the same `exited`. `#send` returns at `app:797` (quit owns the rest; no verdict paint, no turn-end refresh). The exit code is the quit flow's, from the recorded codes, unchanged. |
| Quit during the D-763 stop (§3.7) | For up to `KILL_AFTER_MS` the turn is still `running`, so the receipt's turn word would be `INPROGRESS` if the receipt were written in that window (`app-receipt.ts:9-21`). It is not written there. `#finish` writes the receipt only at `app:1491`, after `await sc.close(KILL_AFTER_MS).catch(() => null)` on `#stoppingClient` (the same shape as `app:1420` and §3.7 step 2; never `await sc.exited`) and after the final verify (`app:1435-1440`). `EngineClient.close` is an `async` function (`client.ts:284-292`: `try { return await this.exited } finally { clearTimeout }`). Each call returns a new promise; both callers await the one `exited`. The ordering relies on microtask FIFO plus equal hop counts. `#runTurn` registered its `close` first. Both chains then take the same number of hops: close's inner await, the async return, `.catch`, the caller's await. So `#runTurn` reaches the kept writes `app:1322-1324` before `#finish` reads the turn. Awaiting `sc.exited` directly drops hops and lets `#finish` resume first. The final verify is not the guarantee: the default `runVerifyBounded` (`app:245-246`) adds at least a macrotask, which only hides the race, and the `verify` test seam (`app:160`) can resolve at once (Argus race model, Node 24 and Bun). The turn word is `INTERRUPTED`, as at `e3ada80`, where the writes are synchronous. The exit code is 3 from the idle record (a quit signal never replaces 3, `state.ts:108-116`). `#send` returns at `app:797`. Pinned by V6 (verify that resolves at once; M97, M98). |
| Second violation during the stop | Not possible: waiters were cancelled (`app:1243`) and the turn has returned; `stopCause` is first-writer-wins. |
| Exit code | Unchanged: `EXIT.engine` (3), recorded once by the existing push. |

---

## 5. Kept, changed and dropped

**Kept** (each with its cite above): the two existing `GitSnapshot` kinds; the four git commands, their order, arguments and parsing; the 1500 ms per-command timeout value; `panelGitEnv` and `GIT_REPO_OVERRIDE_KEYS`; `GIT_TERMINAL_PROMPT=0`; stdio; UTF-8; `null` on any error other than a timeout or `ENOENT`; `gitPanelRows` and its Q2 clip; the not-repo sentence; every `verdictOf` branch not marked changed in §3.1; every `statusCenter` phase not marked changed in §3.2; `oneShotVerdictLine` rows 1–3 and the `engine exited · turn not recorded as ended` words where true; every existing write to `turn.unverified`; the receipt, `--json`, non-TTY bytes and exit codes; the `start()` and `#send` steps listed in §2.3 and §2.4; the 200 ms tick (it still paints the elapsed time); the unanswered-interrupt stop (`app:1303-1320`).

**Changed:**

| What | Where | From → to |
| --- | --- | --- |
| How a git command's timeout ends it | `tokyo:77-80` | SIGTERM (the `execFileSync` default) and wait for the child to exit → SIGKILL plus settling on the reader's own 1500 ms timer (§4.1). A child that ignores SIGTERM can no longer block. |
| `GitSnapshot` kinds | `tokyo:20-28` | `not-repo` / `repo` → plus `git-missing` / `git-timeout` (I-6, §4.2) |
| `ENOENT` and timed-out git commands | `tokyo:84-86`, `:106` | `null` (step 1 → `not-repo`) → end the refresh with `git-missing` / `git-timeout`, drawn `git not available` / `git timed out` (I-6) |
| `verdictOf` row E5 words | rev-2 placeholder | stored cause → `✗ protocol violation after the turn ended: <message>`, `<message>` with one anchored leading `protocol violation: ` removed (I-9, `SPEC:516`, `SPEC:528`) |
| `verdictOf` row 10 words | `tokyo:420-422` | `▲ UNVERIFIED: verify interrupted` → `▲ UNVERIFIED: verify did not finish in 30000 ms` (I-7, `SPEC:292`, `SPEC:530`); receipt reason kept (`app:857`) |
| Answered interrupt + verify deadline | `tokyo:420-422` (shadowed by `:430-436`) | `▲ UNVERIFIED: verify interrupted` / `▲ seq … UNVERIFIED: interrupted` → `▲ interrupted · UNVERIFIED: verify did not finish in 30000 ms`, status `unverified` (I-3, §3.1 row 9a) |
| `-p` after-turn engine exit, kill, violation and signal exit | `oneshot:917-918` | `engine exited · turn not recorded as ended` → I-2a / I-10a / I-10b / I-2b lines (§3.3 rows 8, 8k, 8v, 9) |
| When `start()` resolves | `app:436-453` | after a synchronous read inside the first paint → after the awaited async startup refresh and the first paint (same order, §2.3) |
| `verdictOf` row 3 words | `tokyo:393-396` | stored cause → exact SPEC:294 line (Iris I-4) |
| Violation exits of `#runTurn` | `app:1244-1247`, `app:1267-1271` | return without a stop → bounded engine stop (§3.5, D-760) |
| Answered idle-timeout interrupt | `app:1322-1325` | engine left running, phase `idle`, drawn as interrupted → bounded engine stop, phase `engine-stopped`, status `engine stopped`, timeout line (§3.7; D-763, D-503) |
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
| T7 | **Timeouts.** (a) A fake git that ignores SIGTERM and never exits; (b) a fake git that starts a background `sleep 30` with inherited stdout and then exits (so `close` never fires). Each command settles at 1500 ms (not before 1500 ms; upper bound 1500 ms plus 1000 ms slack), the direct child is gone afterwards, the snapshot is `git-timeout` (panel `git timed out`, §4.2), no later step runs, and a key pressed during the wait is handled before the refresh settles (event loop not blocked). | **M18** go back to `execFileSync`; **M19** remove the reader's own settle timer (wait for `close` only; killed by case b); **M20** kill with SIGTERM only (killed by case a); **M21** timeout 1500 → 3000; **M67** a timed-out command becomes `null` again (step 1 → `not-repo`, steps 2–4 → `repo` with empty fields) |
| T8 | **Mapping table and env.** One case per §4.2 row using temp repos and fake git: not-repo, `git` missing from `PATH` (→ `git-missing`), a timeout at step 1 and at step 3 (→ `git-timeout`, and step 4 never runs), detached HEAD, empty branch output, zero / one commit, no upstream, malformed `rev-list` output (`x y`), output over `maxBuffer`. **Explicit override case:** set `GIT_DIR` and `GIT_WORK_TREE` to a real repo and one `GIT_CONFIG_*` key (e.g. `GIT_CONFIG_COUNT=1`), run the reader on a temp non-repo folder, expect `not-repo`. **Env and stdin case:** the fake-git log shows `GIT_TERMINAL_PROMPT=0`, no inherited `GIT_DIR`, and stdin at EOF. | **M22** treat any non-empty step-1 output as a repo; **M23** drop the override stripping; **M24** keep partial ahead/behind on malformed output; **M45** drop `GIT_TERMINAL_PROMPT=0`; **M46** pipe or inherit stdin instead of ignoring it; **M47** remove the `maxBuffer` limit handling (over-limit output parsed instead of `null`); **M68** `ENOENT` mapped to `not-repo` (today's mapping); **M69** `maxBuffer` overflow mapped to `git-timeout` |
| T9 | **Exit and teardown.** Quit (`Ctrl-D`, SIGINT, SIGTERM) with a refresh in flight: the git child is killed, the exit code and receipt bytes equal the same run without git activity. `dispose()` with a refresh in flight: the git child is killed. Git failures (missing, timeout) never add a `sessionCodes` entry and write nothing to stdout or stderr. | **M25** don't kill the child on `#restore`; **M26** record a git failure in `sessionCodes`; **M48** don't cancel the refresh in `dispose` |
| T10 | **Turn-end refresh failure does not keep the last snapshot (I-6).** Startup refresh in a repo (panel shows `branch` and hashes). Then, for the turn-end refresh: (a) fake git that sleeps past 1500 ms → the frame after the refresh shows `git timed` / `out` and **no** `branch` row or hash from the startup snapshot; (b) `git` removed from `PATH` → `git not available`, same absence check; (c) a later successful refresh restores the repo panel. A turn-end refresh cancelled by a new send (§4.4) leaves the previous snapshot drawn (cancel is not a failure). | **M70** keep the last good snapshot on a failed or timed-out turn-end refresh; **M71** treat a cancelled refresh as a failure (panel shows a failure line after a cancel) |
| T11 | **Panel words exact (I-6, placement I-11 `SPEC:526`).** Pins the final §13.1 placement. `gitPanelRows` for `git-missing` and `git-timeout`, both glyph sets: content rows exactly `git not` / `available` / `` / `` / `` and `git timed` / `out` / `` / `` / ``, role `dim`, box and title as for `not-repo`; ASCII mode bytes equal UTF-8 mode bytes for the content rows. | **M72** draw `the folder isn't a repo` for either kind; **M73** role `err` or `warn` instead of `dim`; **M74** swap the two phrases |
| V1 | **App lines exact.** `verdictOf` for every §3.1 row, both glyph sets (`glyphsFor(false)` and `glyphsFor(true)`), exact string and role. Includes: failed with no error item → `✗ error`; interrupted with a passing verify → `▲ interrupted`; engine gone with a stored cause → exact `✗ engine exited · turn not recorded as ended`; every row E sub-row (E1 torn tail stays yellow on a violated turn; E2; E3 for an answered and an unanswered idle timeout; E4; E5 when the chain names the turn, driven by a real app cause: a non-JSON engine line (`app:1063`, cause `protocol violation: non-JSON line on engine stdout`) → exact `✗ protocol violation after the turn ended: non-JSON line on engine stdout` / `x protocol violation after the turn ended: non-JSON line on engine stdout`; the unprefixed cause `malformed error response` (`client.ts:183`) → `✗ protocol violation after the turn ended: malformed error response`; a unit case `protocol violation: protocol violation: x` → `… ended: protocol violation: x` (one occurrence); a unit case `x protocol violation: y` → unchanged after `ended: `; a C0 control in the cause drawn as U+FFFD; E6 otherwise); row 9a exact `▲ interrupted · UNVERIFIED: verify did not finish in 30000 ms` / `! interrupted · UNVERIFIED: verify did not finish in 30000 ms` for an answered interrupt whose verify hit the deadline (test seam `verify` returning `{ kind: "interrupted" }`); row 10 exact `▲ UNVERIFIED: verify did not finish in 30000 ms` for a completed turn whose verify hit the deadline, with the receipt reason still `verify interrupted`. **Assertion:** no row **other than row 1** draws `chain FAILED` without ` line `; row 1's bare `✗ chain FAILED` for an earlier R-b-revoked turn is asserted as the kept exception. | **M27** restore `tokyo:415`; **M28** restore bare `interrupted`; **M29** move row 9 below row 12 (shadowing returns); **M30** drop row E; **M49** row E5/E6 read `turn.unverified` instead of `stopCause` (E5 loses the message; E1 turns red); **M50** move row E above E1/E2 checks (torn tail drawn red); **M51** restore row 3's stored cause; **M52** answered idle timeout drawn `▲ interrupted` (row 9 before row E); **M75** E5 back to the stored-cause placeholder `✗ <message>`; **M76** E5 message not sanitised; **M77** drop row 9a (row 9 draws `▲ interrupted`); **M78** row 9a below row 12 (shadowed by `UNVERIFIED: interrupted`); **M79** `30000` drawn as `30 000` or from a formatted number; **M89** E5 without the strip (prefix printed twice); **M90** strip every occurrence (`replaceAll`); **M91** unanchored strip (removes an inner `protocol violation: `); **M92** row 10 keeps `verify interrupted`; **M93** receipt reason changed to the SPEC:292 words |
| V2 | **App status words exact.** `statusCenter` for every §3.2 row: word and role. Never `null` in `idle` / `launching`; never `ready` when the last turn is not verified-completed-clean or a seat error is pending; `engine-stopped` after a violation says `error` (including the row-E5 case); an interrupted last turn whose verify hit the deadline says `unverified`. | **M31** torn-tail → `null`; **M32** failed → `null`; **M33** interrupted → `ready`; **M34** seat error → `ready`; **M53** `engine-stopped` + violation → `engine stopped`; **M80** drop row 6a (status `interrupted` for I-3) |
| V3 | **`-p` line exact.** Fake-engine runs on a tier-W TTY for each §3.3 row 1–9, 2t, 8v, 8k and 8z (unit), both glyph sets, exact strings: an engine that exits with code 7 after a verified turn (`oneshot:707-719`) → exact `✗ engine exited after the turn ended · code 7`; the same with a non-JSON stdout line found after it (`oneshot:722-728`) → row 8v exact `✗ protocol violation after the turn ended: non-JSON line on engine stdout`, not row 8; an engine that ignores stdin EOF after a verified turn (killed by `close`'s timer) → row 8k exact `✗ engine killed after the turn ended · SIGKILL`, and one killed from outside with SIGTERM → `… · SIGTERM`; none contains `turn not recorded as ended`; SIGINT and SIGTERM during a turn whose interrupt is not answered → exact `▲ interrupted (SIGINT)` / `▲ interrupted (SIGTERM)`, yellow. **V3a**: an engine that reports `status: "interrupted"` without being asked (no signal; the fake engine writes a `turn.end` for the turn, so the chain is verified), then a non-JSON stdout line → row 8v exact `✗ protocol violation after the turn ended: non-JSON line on engine stdout`, red, exit 3, not `▲ interrupted` and not row 7's `turn not recorded as ended`. **V3b**: a user SIGINT the engine answers (`turn/completed` status `interrupted`), then a non-JSON stdout line → row 5 exact `▲ interrupted` (`! interrupted` in ASCII), yellow, exit 130 (the overrides are skipped, `oneshot:722-758`; `:785-792`). Without the line, the V3a engine draws row 5, exit 1. Rows 8v and 8k pin the final §13.1 words (`SPEC:524-525`). In every run: the receipt that follows, `--json` and non-TTY bytes byte-identical to `e3ada80` for the same run; exit codes unchanged. | **M35** restore `oneshot:921`; **M36** restore the `kind: "exit"` → engine-exited mapping for exit 2 / 4 / 5; **M37** row 7 also for `session.chain === "verified"`; **M38** drop the code from row 6; **M54** row 5 not gated on `error.class` (V3a draws `▲ interrupted`); **M81** drop row 8 (after-turn exit falls to row 8z words); **M82** `postCloseViolation` not set by an override (row 8 drawn for a violation); **M83** `<n>` taken from the process exit code (3) instead of the engine's; **M84** row 9 maps 130 → `SIGTERM` (or always `SIGINT`); **M85** any of the three locals added to `error` / the receipt data (receipt or `--json` byte check fails); **M88** rows 8v / 8k draw today's `✗ engine exited · turn not recorded as ended`; **M94** row 8v without the strip (prefix printed twice); **M95** row 8k `<SIGNAL>` hard-coded to `SIGKILL` (the SIGTERM case fails) |
| V4 | **Seat error.** A seat error on `thread/start` draws `✗ error <code> <message>` and status `error`; a message with C0/C1 controls is drawn with U+FFFD (sanitised); the next send clears both; the exit code record is unchanged. | **M39** never clear; **M40** not drawn; **M55** store the raw unsanitised message |
| V5 | **Violation stop (D-760).** For both paths (`app:1244-1247` via a malformed `turn/completed`; `app:1267-1271` via a non-protocol error): after `#runTurn` returns, the engine child has exited; phase is `engine-stopped`; exactly one new `EXIT.engine` `sessionCodes` entry; `turn.status` stays `running` (receipt word `INPROGRESS` byte-unchanged); `Enter` spawns a fresh engine. Engine that ignores stdin EOF: stopped within `KILL_AFTER_MS` + 1000 ms slack. Engine already exited at violation time: no second entry, no hang. Quit during the stop: the child is killed and the exit code equals the quit flow's. `dispose()` during the stop: the child is killed. `Enter` (restart) during or right after the stop: the old child has exited before the new engine spawns. | **M56** skip the stop on the `app:1244` path; **M57** skip the stop on the `app:1267` path; **M58** don't detach before `close` (watcher adds a second `sessionCodes` entry / overwrites the turn); **M59** `close()` with no kill timeout; **M60** `#finish` ignores `#stoppingClient`; **M86** `dispose` ignores `#stoppingClient` (case: `dispose()` during the stop leaves the child alive); **M87** `#restartEngine` ignores `#stoppingClient` (case: `Enter` right after the stop, the old child must be gone before the new spawn) |
| V6 | **Idle timeout (§3.7, D-763).** Answered: line `✗ timeout: no engine message for <ms> ms` red, status `engine stopped`, engine child exited, exit 3; the next `Enter` spawns a fresh engine and `turns`, `threadId`, `sessionPath` are cleared; exactly one `EXIT.engine` `sessionCodes` entry (the `app:1046-1052` record) and no `#engineGone` write on the turn (its `unverified` is still the idle-deadline text from `app:1053` until the kept `app:1324` write, never `engine exited (code …)`). Quit during the answered stop (the engine answers the interrupt, then ignores stdin EOF so `close` waits up to `KILL_AFTER_MS`; the quit comes in that window; the app is built with an `opts.verify` seam (`app:160`) that resolves at once, not the default worker verify `app:245-246`, which would hide the race): receipt turn word `INTERRUPTED`, never `INPROGRESS`; exactly one `EXIT.engine` entry; exit 3; the child has exited. Unanswered: same line (not the unanswered line), status `engine stopped`, exit 3. A user `Ctrl-C` interrupt: unchanged (`▲ interrupted`, engine alive). | **M61** let `app:1324` decide the drawn line (`stopCause` cleared on answer); **M62** no engine stop on an answered idle timeout; **M63** `stopCause` last-writer-wins (unanswered line drawn); **M96** idle stop closes without detaching (watcher calls `#engineGone`: a second `EXIT.engine` entry and an `engine exited (code …)` overwrite), wired as M58; **M97** the answered branch skips the kept writes `app:1322-1324` when `#quit` is set (quit-during-stop receipt shows `INPROGRESS`); **M98** `#finish` awaits `#stoppingClient.exited` directly instead of `close(KILL_AFTER_MS).catch(() => null)` (the quit-during-stop receipt shows `INPROGRESS` under the verify that resolves at once) |
| V7 | **`-p` torn tail (D-761).** A session file with an unterminated last line: tier-W line exact `▲ torn tail at line <N>: crash residue, not tamper` (yellow; `! …` in ASCII); `--json` output byte-identical to `e3ada80` for the same run (including `session.chain: "failed"`, `line`, `reason`, and no new key); receipt bytes and exit 5 unchanged. An integrity failure still draws `✗ chain FAILED line N: …`. | **M64** drop row 2t; **M65** add `failureKind` (or any new key) to `SessionOut` (JSON byte check fails); **M66** row 2t for every failure kind |

Existing tests: a `git grep` at `e3ada80` finds no existing test that asserts the old Tokyo words (`tokyo:415` bare `chain FAILED`, `tokyo:438` bare `interrupted`, `tokyo:394` stored cause) or the old `-p` line. `packages/cli/src/app/tokyo-night.test.ts:289-300` asserts only `role === "err"` and no `VERIFIED`, and passes unchanged. `packages/cli/src/app/frames.test.ts:477` tests the untouched Witness frames. Tests that read `turn.unverified` (`app.test.ts:1803`, `:1966`) stay valid because every `unverified` write is kept. The line-mode and inline tests that match `UNVERIFIED: protocol violation …` (`app.test.ts:2049`, `:2094`) are outside the Tokyo frame and stay valid. The PR body names any test the build does update. No existing test may be weakened.

---

## 7. Non-goals

- No look change beyond §3 and §4.2: no loading text, no new colour or glyph; new words and panel states only where Iris settled them (I-1, I-4) or SPEC §13 / §13.1 give them (I-2a, I-2b, I-3, I-6, I-9, I-10a, I-10b, I-11), plus the SPEC:292 per-turn line for row 10 (I-7).
- No keypress or timed refresh (D-502).
- Q2 (git edge cases), Q4 (revoked-turn redraw), Q5 (`seq` / `head` source), Q13, Q16–Q18 stay open (D-511, OMARCHY §3.2).
- No `-p` words beyond SPEC §6.2, §13 and §13.1; row 8z is a defensive fallback in the §6.2 error shape.
- Line mode and inline (`packages/cli/src/app/line-mode.ts`, `inline.ts`) have no git panel and are not touched. Their violation paths (`line-mode.ts:254`, `inline.ts:316`) are **outside D-760**: the D-760 row (`LEDGER.md:266`) sources only `app.ts#L1244-L1271` at `e3ada80`, and ledger.json D-760 `notes[1]` (2026-11-29 12:31 PM ET, sha256 `1d597dc0…9e1c`) records that D-760 names only `app.ts:1242-1248` and `:1267-1271` and that "line mode and inline were not named, so they are not ruled"; pulling them in needs Michael. D-763 adds only the answered idle timeout in the app (§3.7).
- No change to the receipt, `--json` (D-761 keeps `session.chain: "failed"`; any `--json` change needs its own ruling), exit codes, protocol, engine, or `packages/engine/**`.
- The Witness frames (`packages/cli/src/app/frames.ts`) are not touched.
- D-760 and D-761 are **in** scope (they were D-758 / D-759 at `ea10750`); both stay open in the ledger until a merged build PR delivers them.
- No edit to the text of `OMARCHY:3`, the approved SPEC source copy `sources/DESIGN-SPEC-omarchy-git-panel.md` (the §13 / §13.1 bytes arrive as the new verbatim copies `-r2.md` and `-r3.md`), or any merged PR body.

---

## 8. Build, pointer and review notes

- The builder (Gemini-4-Neon, D-765 `:271`) builds on Michael's own go (D-756), including the SPEC §13 / §13.1 rows (§3.1 rows E5, 9a and 10, §3.2 row 6a, §3.3 rows 8, 8v, 8k and 9, §4.2 I-6 rows) and the D-763 stop (§3.7). **Merge gate:** D-762 (`:268`), D-763 (`:269`) and D-764 (`:270`, I-10 / I-11) are Founder Rulings. D-765 (`:271`, the builder) and D-766 (`:272`, the `<message>` prefix strip, Michael: "strip stands", §9 A-9) are Founder Rulings as well. No unruled item is left. D-760, D-761, D-762, D-763, D-764, D-765 and D-766 stay **open** in the ledger until the build PR merges. The build PR merges only by Founder merge, after Argus reviews it against this pin.
- **Source copies:** add `docs/plan/sources/DESIGN-SPEC-omarchy-git-panel-r2.md` (sha256 `8aed71e5…f0357af`, 518 lines) and `-r3.md` (sha256 `59eb3e67…8560`, 532 lines), exact bytes; leave `sources/DESIGN-SPEC-omarchy-git-panel.md` (`4756f477…34ad5`) unedited, as the README rule requires (`README:10`) and as the M3-A4 r2 copy did (`README:55`).
- **Pointer:** one line under `OMARCHY:3` (blank line, then the pointer), naming this file. `OMARCHY:3` is not edited.
- **README:** new index rows for this file and the r2 and r3 source copies; and the OMARCHY row's status becomes "Accepted: Founder merge of PR #56 at `49d4c17`, 2026-10-05", in past tense (Argus A-2, N4). **D-515 stays open** (`:175`): it also covers `AGENTS.md:16` and `docs/runbook/M0.md` §7, which this PR does not touch. The PR body says so.
- Argus pre-checks this pin before push, and reviews the build against it.
- PR body: name every changed line with its `e3ada80` cite, the mutation table, and "Windows unverified" (§4.7).

---

## 9. Open items

**For Iris (wording / look):**

- **I-1.** Settled by Iris (approved draft): `✗ error`, red, status `error`. Folded (§3.1 row 7).
- **I-2.** Settled by SPEC §13 (`SPEC:508-509`; ruled D-762 `:268`): I-2a `✗ engine exited after the turn ended · code <n>`, I-2b `▲ interrupted (<SIGINT|SIGTERM>)`. Folded (§3.3 rows 8, 9).
- **I-3.** Settled by SPEC §13 (`SPEC:510`; ruled D-762): `▲ interrupted · UNVERIFIED: verify did not finish in 30000 ms`, status `unverified`. Folded (§3.1 row 9a, §3.2 row 6a).
- **I-4.** Settled by Iris: the exact SPEC:294 line. Folded (§3.1 row 3). (REV62:371 draws the same words with `╳`; SPEC:294 has `✗`.)
- **I-5.** Settled by Iris: no pre-read panel state; held first paint. Folded (§2.3).
- **I-6.** Settled by SPEC §13 (`SPEC:513-515`; ruled D-762): `git not available`, `git timed out`, muted; a failed or timed-out turn-end refresh shows the failure and does not keep the last good snapshot. Folded (§2.2, §4.1, §4.2).
- **I-7.** Settled by Iris: the per-turn verify bound draws the SPEC §6.2 row `▲ UNVERIFIED: verify did not finish in 30000 ms` (`SPEC:292`), status `unverified`; `verify interrupted` is for the final verify only (§13.1 reminder, `SPEC:530`). Folded (§3.1 row 10). No longer open.
- **I-8.** Earlier turns revoked by R-b draw the kept bare `✗ chain FAILED` (§3.1 row 1). Part of Q4; any new words are Iris's.
- **I-9.** Settled by SPEC §13 (`SPEC:516`; ruled D-762) with the `<message>` slot of §13.1 (`SPEC:528`): `✗ protocol violation after the turn ended: <message>`, status `error`, `<message>` = the cause with one anchored leading `protocol violation: ` removed. Folded (§3.1 row E5, §3.2). Fixes Argus M1 (doubled prefix). The slot rule is Iris's reading under D-762 (ledger.json D-764 `notes[1]`; ruled D-766, Michael: "strip stands", §9 A-9).
- **I-10.** Settled by SPEC §13.1 (`SPEC:524-525`; header `SPEC:520`): I-10a `✗ engine killed after the turn ended · <SIGNAL>`, I-10b `✗ protocol violation after the turn ended: <message>`, both err, status `error`. Folded (§3.3 rows 8k, 8v). Final words, not placeholders.
- **I-11.** Settled by SPEC §13.1 (`SPEC:526`): muted, in the content area where the not-repo sentence goes, wrapped at spaces, blank rows to the panel height. Folded (§4.2). Final, not a placeholder.

**For Argus / Clio:**

- **A-1.** Done: the pointer line under `OMARCHY:3` is added in this PR, naming only what is new against SPEC §6.2: I-1 and the SPEC §13 words.
- **A-2.** The README OMARCHY row is corrected in this PR. **D-515 stays open** (`:175`) for `AGENTS.md:16`, `docs/runbook/M0.md` §7 and `OMARCHY:3`'s own "PROPOSED" text, which stays unedited; Clio can record it, as D-658 did for an earlier stale line.
- **A-3.** D-760 (app stops the engine on a protocol violation, §3.5) and D-761 (`-p` torn-tail line, §3.6) are ruled and folded; both stay open until a merged build PR delivers them. Line mode and inline are outside D-760 (§7).
- **A-4.** D-510 stays with Clio (§1).
- **D-763** (ruling, open, ledger `:269`; Michael to Clio 2026-11-29 12:43 PM ET): an answered idle timeout stops the engine in this act. Folded (§3.7, §3.2 row 5, V6 / M62). Widens D-756 beyond D-760; open until the build PR merges.
- **D-514** (carried debt, open, owner Surface, ledger `:174`): OMARCHY §1.4's "any failed turn that is not `chain failed` → `error`" is too broad; idle timeout, mid-turn engine exit and unanswered interrupt must show `engine stopped`, and only protocol / seat / non-chain failed turns use `error`. This pin's §3.2 covers all three cases: mid-turn engine exit (`#engineGone` sets phase `engine-stopped`, `app:967`), unanswered interrupt (`app:1318`) and idle timeout (unanswered via `app:1318`; answered via the D-763 stop, §3.7) all show `engine stopped`; a violation shows `error` (phase row and default row 4), a seat error `error` (default row 1), a failed turn `error` (default row 6). The `Amended by` pointer under `OMARCHY:3` carries the erratum D-514 asks for. **This pin fully covers D-514; nothing of it stays open in the pin. Clio closes D-514 when the build PR merges.**
- **A-6.** Settled: **D-765** (ruling, `LEDGER.md:271`; Clio 1:1 msg t53u, 2026-11-29 1:12 PM ET): Michael: "the builder for D-756 and all of MADC is Gemini-4-Neon, not Hephaestus." The ledger records that this corrects D-756's wording "a build by Hephaestus". This pin names Gemini-4-Neon (§8).
- **A-7.** D-762 is recorded (ruling, `:268`, Michael to Clio 12:43 PM ET). §13.1's I-10 / I-11 are recorded as **D-764** (ruling, open, `:270`; Michael's own words in the PR Issues room, "@Iris approve I-10 and I-11"). Both stay open until the build PR merges.
- **A-9.** Settled: **D-766** (ruling, open until the build PR merges, `LEDGER.md:272`). Michael, in Clio's 1:1 on 2026-11-29 at 2:10 PM ET: "strip stands". The ledger statement: "In I-9 and I-10b, `<message>` is the violation cause with any leading `protocol violation: ` removed, so a real violation prints `✗ protocol violation after the turn ended: non-JSON line on engine stdout`. Michael confirmed the strip stands. Pinned in PR #85." The `<message>` prefix strip (`SPEC:528`) was first Iris's reading under D-762. ledger.json D-764 `notes[1]` ends: "Michael's words named only I-10 and I-11; recorded as Iris's reading, not judged by Clio." The pin builds the strip as Iris's spec states. History (rev 9): had Michael rejected the strip, these would have changed, and nothing else:
  - the `<message>` slot rule in §3.1 row E5 and §3.3 row 8v (and its restatement in §9 I-9 and the §13.1 source line in Authority);
  - the exact strings in V1 (E5: the `app:1063` non-JSON case in both glyph sets, and the unprefixed `malformed error response` case);
  - the exact strings in V3 (the row 8v run) and V3a;
  - mutations M89 (E5 without the strip), M90 (strip every occurrence), M91 (unanchored strip) and M94 (row 8v without the strip).

  With the ruling, all of them stand as written.
- **A-8.** Closed: D-760's teardown and scope note is in ledger.json D-760 `notes[1]` (sha256 `1d597dc0…9e1c`), §3.5. `LEDGER.md:266` does not render it; Clio may copy it into the notes column.

---

## 10. Verification record (this revision)

```sh
git fetch origin && git rev-parse origin/main
# → e3ada808fbeb1756afff2787cfbc0ba56a254719
git log --oneline e3ada80 -- packages/cli/src/app/tokyo.ts | head -1
# → d763070 fix(cli): strip repo-override git variables in the Tokyo Night git panel
sha256sum docs/plan/sources/DESIGN-SPEC-omarchy-git-panel.md docs/plan/sources/DESIGN-SPEC-omarchy-git-panel-r2.md docs/plan/sources/DESIGN-SPEC-omarchy-git-panel-r3.md
# → 4756f4777646fbf5fe9deb65fe4ad8705347ec529f325f073c25a3f2b6234ad5 (r1, unedited)
# → 8aed71e5843c557c89171f447543dad05437776396ee1926b62ab63c5f0357af (r2)
# → 59eb3e679e929158f6e3a973c4725787bc933358a9e7c51793943378366c8560 (r3, = Iris's on-box draft at this revision)
cmp <(head -n 499 docs/plan/sources/DESIGN-SPEC-omarchy-git-panel-r3.md) docs/plan/sources/DESIGN-SPEC-omarchy-git-panel.md && cmp <(head -n 518 docs/plan/sources/DESIGN-SPEC-omarchy-git-panel-r3.md) docs/plan/sources/DESIGN-SPEC-omarchy-git-panel-r2.md && echo same
# → same (§1–§12 = r1; §13 = r2; r3 adds lines 519–532, §13.1)
sha256sum /workspace/madc-ledger/LEDGER.md /workspace/madc-ledger/ledger.json
# → 0534cc928f69ad5a50bfef3f6607f4ff7714b3208e9c6bb7aa1bbad8dd5a8b51 (LEDGER.md)
# → 1d597dc0356b2db8787b117bf505cafcde90a7b1b124c363b5f2027b30da9e1c (ledger.json)
rg -n "readGitPanel|execFileSync" packages/cli/src --glob '!*.test.ts'
# → tokyo.ts:8, :77, :94, :96, :104; app.ts:40, :331 (plus doctor.ts spawnSync, not in the render path)
rg -n "chain FAILED\`|engine exited · turn" packages/cli/src/app/tokyo.ts packages/cli/src/oneshot.ts
# → tokyo.ts:394, :415; oneshot.ts:918, :921
```

Docs only. No code, CI, package, protocol, JSONL, exit-code or `--json` change in this commit.

Role-Id: architect
