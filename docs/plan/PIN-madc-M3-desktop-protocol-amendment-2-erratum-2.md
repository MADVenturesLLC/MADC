# PIN (proposed): M3 desktop protocol, amendment 2, erratum 2: the stop path never blocks an event-loop handler, the stop thread owns the deadline, a non-blocking last resort when no thread can be spawned, one starter list, the exit-refusal mapping, and a bounded pre-id buffer

*Surface Architect · 2026-11-28 · Venue: `MADVenturesLLC/MADC` · Status: **proposed until the Founder merges this PR**. Per `docs/plan/README.md:5-9` this file is a draft while proposed; once the Founder merges it, it is **frozen** and changes only by `Amended by` pointer lines and new files. Erratum to `PIN-madc-M3-desktop-protocol-amendment-2.md` ("AM2"): AM2 §2.4 L7, L9 and L13, §4.3, §6, §6.1, §12 item 6, §13 (T-L7, T-L9, T-L11, T-L13, UI (13)) and the §13 matrix. AM2 is frozen: its own status line (AM2 `:3`) freezes it once merged, and PR #81 merged it (`d86dcb47`). Per `docs/plan/README.md:5-7` it takes only an `Amended by` pointer line, which this PR adds; this new file carries the corrections. Where this erratum and AM2 disagree on the points in §3 to §7 below, **this erratum wins**. Erratum 1 (`PIN-madc-M3-desktop-protocol-amendment-2-erratum-1.md`) is not edited. Erratum 1 governs which wake steps run and their semantics; this erratum applies those steps to every stop path and governs which thread runs them. If the two ever seem to differ on the wake steps themselves, erratum 1 wins. Docs only. `protocolVersion` stays `madc-m1/1`. No engine method, param, result shape or error code changes; no engine or desktop source file changes.*

*Base: `main` @ `f82dfa886a471502f8f5c762b0a47b7b65f5ba6b` (PR #83 merged). AM2 and erratum 1 line numbers below are that commit's. This PR inserts two lines into AM2 after AM2 `:5` (a blank line and the pointer), so on this PR's head every AM2 line from `:6` on is two lines lower than cited here. `PIN-madc-M3-A4-multi-seat-workspace.md` ("A4") is a DRAFT and is edited in place by this PR (README `:8-9`); A4 line numbers are this PR's head. Engine and launcher cites on `main` are `f82dfa8`'s (identical to `870c1f7e` for the lines cited). Builder code cites are **PR #82's code, not on `main`**, read at PR #82 head `f8150055de8866aee075653d6fc81de16682cd0c`. Not stacked on any other branch or PR.*

*Rulings: Founder approval of the erratum 2 route (Mike, 2026-11-28, 8:44 PM ET): "I approve of Argus plan for erratum 2". No other ruling is made here. This erratum closes the carried debt D-736..D-743 (Clio, relayed, `needs-confirmation`; the Lows of Argus r9 and MADC Architect r9 on `130c1580`) when it merges; the deferral itself (D-735) is relayed and `needs-confirmation`. It applies D-745 (Founder ruling, Mike, 2026-11-28 4:24 PM ET, `needs-confirmation`) through erratum 1 and does not re-rule it. One architect acceptance is recorded in §5 (D-738), by Surface Architect, 2026-11-28.*

## 1. What this erratum fixes

PR #84 first folded these items into AM2 in place (commits `9e69262`, `04cff1dc`). Argus's PR #84 review of `04cff1dc` (F1) found that AM2 is frozen under its own status line (AM2 `:3`). As the Architect's fix under that frozen rule, this PR reverts every in-place AM2 edit (AM2 now equals `main` plus one pointer line) and carries the same substance here, with the review's other findings fixed. Nothing of the r25 text is dropped: each item is restated below or marked superseded with its reason (§8).

| # | Item | AM2 text at `f82dfa8` | Source |
| --- | --- | --- | --- |
| 1 | The allow, `confirm_quit` and `CloseRequested` handlers could block the event loop on `stop_child` for up to 9 s, and the spawn-failure inline kill could run on that thread | L13 `:239-240`; §6 `:470`, `:472`, `:476`, `:480-481`; §6.1 `:493`, `:495`, `:516`; T-L13 `:715-721` | Argus r9 L-R9-2 (D-742), Architect r9 L-1 (D-736) |
| 2 | `CloseRequested` waited on the owner with no `EXIT_LOCK_WAIT` bound. This erratum also changes the clock: AM2 `:239` counted one `EXIT_LOCK_WAIT` from the first starter observation; here each handler counts its own from its own first ask, and once `exit_started` is set a later handler's wait for the request lock and the owner ends at the earlier of that bound and the `EXIT_BOUND` deadline | L13 `:239`; §6 `:481`; this erratum §3.1 | Architect r9 L-4 (D-739) |
| 3 | Expiry `kill()` had no shared, lock-guarded handle | §6 `:474`; T-L7 `:672-674` | Argus r9 L-R9-1 (D-741) |
| 4 | allow→Exit and `confirm_quit`→Exit tests passed even if the starter never stopped the child | T-L13 `:715-716` | Argus r9 L-R9-3 (D-743) |
| 5 | The pre-id buffer was unbounded and not cleared | L9 `:228`; §6.1 `:490`; T-L9 `:678` | Architect r9 L-2 (D-737) |
| 6 | The `desktop shutting down` refusal mapping was half specified | §1.3 `:139`; L13 `:242`; §4.3 `:435`, `:437`; §6 `:480`; T-L11 `:701`, `:705` | Architect r9 L-3 (D-738) |
| 7 | Missing named killed mutations | UI (13) `:606`; T-L13 `:721`; A4 items 15 and 22 | Architect r9 L-5 (D-740) |
| 8 | Stale cites, missing supersession markers, header order | `:51-53`, `:291`, `:483`, `:1105`, `:1125`, `:1165-1169`, `:1183` | Argus I-R9-1..I-R9-4, Architect I-1, I-2, I-6 |
| 9 | The stop path still read as shutdown-only after erratum 1 | `:222-226`, `:472`, `:476`, `:598`, `:674`, `:1009`; A4 `:406` at `f82dfa8` | D-745 alignment (erratum 1 §3.7) |
| 10 | The r25 fallback thread had no last resort if it also failed to spawn | (r25 text) | Argus PR #84 review F2 |
| 11 | No thread owned the expiry `kill()` once allow or `confirm_quit` returned | (r25 text); `:474` | Argus PR #84 review N1 |
| 12 | "First starter observation" was defined with three moments in some places and five in others | `:239`, `:470`, `:480`, `:481` and the r25 text | Argus PR #84 review N2 |
| 13 | No test proved the fallback path writes the cancel pipe; some shutdown-only text remained | `:222-226`, `:674`, `:1009` | Argus PR #84 review N3, N4 |
| 14 | The bounded buffer said "flag" but compared ids, and had no overflow rule | (r25 text) | Argus PR #84 review N5 |

## 2. What this erratum changes, and what it does not

Changes: AM2 L13 steps 2 and 3 and the §6 stop path (§3), the L7 step list as read with erratum 1 (§3.6), the exit-refusal mapping (§4, §5), the §6.1 pre-id buffer (§6), the AM2 history markers and cites (§7), and the required tests (§9).

Does **not** change the *values* of `EXIT_LOCK_WAIT = 2 s`, `INITIALIZED_KILL_GRACE = 7 s`, `EXIT_BOUND = 9 s`, `DISCONNECT_STOP_BOUND = INITIALIZED_KILL_GRACE`, `QUIT_FALLBACK_TTL = 30 s` (D-731), the 3 s shown-ack window (a builder default under AM2 §6.1), the 8 MiB line cap (D-733), the RPC allowlist (AM2 §1.1), `protocolVersion`, any F-class or `reason` string, AM2 L1 through L6, L8, L10 through L12, L14, the reader not being joined (L7), or anything in erratum 1. That `EXIT_LOCK_WAIT` is counted per handler, not from the first starter observation, is the change in §3.1 (row 2). It rules on no open item (§11).

## 3. The stop path (replaces AM2 L13 steps 2-3 `:239-240`, §6 `:470`, `:472`, `:474`, `:476`; amends `:222`, `:480-481`, `:483`, `:493`, `:495`, `:516`)

### 3.1 One starter list and two clocks

**The starter moments (one list, used everywhere).** A *starter moment* is the moment one of these five first asks for the §2.4 owner: an **allow decision**, an **accepted `confirm_quit`**, **`WindowEvent::CloseRequested`**, **`RunEvent::ExitRequested`**, or **`RunEvent::Exit`**. An allow decision is reached inside a `CloseRequested` or `ExitRequested` handler, so its moment is that handler's first ask. This list replaces the three-moment lists at AM2 `:239`, `:470`, `:480` and `:481`, and the r25 lists.

**`EXIT_LOCK_WAIT` (2 s), per handler.** Every one of the five handlers bounds its wait for the request lock and the owner by one `EXIT_LOCK_WAIT` counted from its own first ask (the two waits share it and are not added). At expiry the handler takes the wedge fallback: it treats the close as allow and invokes `stop_child` without the owner (§3.2). This is the same bound and the same wedge fallback for `CloseRequested` and `ExitRequested` as for Exit (D-739). Once `exit_started` is set, a later handler's wait for the request lock and the owner ends at the earlier of that handler's own `EXIT_LOCK_WAIT` (counted per handler) and the `EXIT_BOUND` deadline.

**`EXIT_BOUND` (9 s), from the first starter observation.** The *first starter observation* is the starter moment of the handler whose decision sets `exit_started` (guard `0`, a live quit-fallback mark, an accepted `confirm_quit`, `RunEvent::Exit`, or a wedge expiry treated as allow). `EXIT_BOUND` is counted from that moment. **A `CloseRequested` or `ExitRequested` that ends in the quit dialog (guard `> 0` and no live fallback mark), or that only refocuses a shown dialog, does not set `exit_started` and does not start `EXIT_BOUND`.** If the user then confirms, the accepted `confirm_quit` is the first starter observation, so the child gets the full 9 s from `confirm_quit`, however long the dialog stayed open. A later Exit cannot extend or restart the bound.

### 3.2 `stop_child(deadline)` and who waits

`stop_child(deadline)` stays the one primitive every caller uses: an allow decision, an accepted `confirm_quit`, `RunEvent::Exit`, `disconnect_engine` and the R4 cleanup (AM2 `:472`). After the owner has taken the L3 transition (or, in the wedge case, without the owner), the caller invokes it outside the owner. It runs L7 **once**, idempotently, on a **stop thread** (§3.4), never inside the owner. A second caller joins the in-flight stop; it does not start a second one. The deadline is the remaining `EXIT_BOUND` for allow, `confirm_quit` and `RunEvent::Exit`, and `DISCONNECT_STOP_BOUND` for `disconnect_engine` and the R4 cleanup (unchanged).

L7 on Unix is, in order, as erratum 1 §3.4 pins it: **(a)** the cancel-pipe write, **(b)** `shutdown(Shutdown::Both)` on the cancel handle, **(c)** stop an owned `serve` (stdin EOF, then `stop_with_grace` bounded by `deadline`), or drop the socket on a reused listener. (a) may be issued before or alongside (b); a failure of one is logged and skips neither the other nor (c). On Windows the wake steps stay as AM2 L7 states them, with the mechanism left open (erratum 1 §5).

**Who waits.** No event-loop handler **other than `RunEvent::Exit`** blocks on a stop. The allow decision, the `confirm_quit` command, and the `WindowEvent::CloseRequested` and `RunEvent::ExitRequested` handlers set the flags via the owner, hand `stop_child` off, and **return promptly**. `RunEvent::Exit` is itself an event-loop callback; it is the one that waits, bounded by the remaining `EXIT_BOUND`, because the process exits when it returns. `disconnect_engine` and the R4 cleanup wait only until `DISCONNECT_STOP_BOUND`, and return once the stop has finished or `kill()` has been issued (AM2 §6 item 4, `:483`): after the stop or the kill, a later `connect_engine` cannot race the old `serve` (Argus I-R9-3). No wait holds the owner.

This replaces the AM2 `:240` / `:472` sentences "the caller waits only until that deadline" for allow and `confirm_quit`, and the `:480`, `:493`, `:495`, `:516` wording "invokes `stop_child`" for those starters: they hand it off and return promptly.

### 3.3 The stop thread owns the deadline (replaces AM2 `:474`, Expiry)

**The thread that runs L7 owns `deadline`.** It runs (a), (b) and (c); if the owned child has not been reaped at `deadline`, **it issues `kill()` itself**, then reaps the child. This holds whether or not any caller is still waiting, so an allow or `confirm_quit` starter that returned promptly, with no later Exit, still has its child killed at the deadline. A waiting caller (`RunEvent::Exit`, `disconnect_engine`, the R4 cleanup) that reaches its own deadline first also issues `kill()` if it has not already been issued, does not abandon the child, and returns. Exactly one `kill()` takes effect.

`kill()` always goes through a **lock-guarded kill handle** shared with `stop_with_grace` (on `main`, `launcher.rs:245` is the `child: Child` field of `SpawnedServe` and `:285-322` is `stop_with_grace`): for example an `Arc<Mutex<Child>>`. No thread holds that lock across a sleep, a `wait()`, a poll or any other blocking call: the lock is taken only for `try_wait` or `kill()`, and is released before any sleep, wait or poll. A poisoned lock is recovered (`into_inner`) and the `kill()` is still issued. `try_wait` and `kill` are serialized under the same lock. It is never a raw pid after reap (`Child::kill` on a reaped child is a harmless no-op). If L7 already reached the 7 s grace, `kill()` has already been issued. After return, `RunEvent::Exit` exits the process; `disconnect_engine` and the R4 cleanup return so Connect can recover (A3 §6.1 single-flight ends). A reused listener has no owned child: the stop drops the socket and returns.

### 3.4 Where L7 runs: worker, fallback thread, last resort (replaces AM2 `:476`, Spawn failure)

1. **Worker.** `stop_child` spawns a dedicated worker thread for L7 (§3.3 applies).
2. **Fallback thread.** If the worker cannot be spawned, `stop_child` spawns a **dedicated fallback thread** that runs the same L7 with the same `deadline` and owns it (§3.3). It never runs inside the owner and never on the event-loop thread. On Unix it does (a) the cancel-pipe write **plus** (b) `shutdown`, then (c): it is not a shutdown-only path (D-745, erratum 1 §3.7).
3. **Last resort, inline (Argus PR #84 review F2, option A).** If the fallback thread **also** cannot be spawned, the calling thread (an event-loop handler included) runs, outside the owner and without holding any stop-state lock: on Unix (a) the cancel-pipe write **plus** (b) `shutdown(Shutdown::Both)`, then (c′) an **immediate `kill()`** on the owned child through the lock-guarded handle (§3.3), with no stdin-EOF grace, no `try_wait` poll and no blocking reap; on a reused listener, drop the socket instead of (c′). Each step is non-blocking: the pipe write is non-blocking (`EAGAIN` counts as success, `EPIPE` is ignored, erratum 1 §3.4), `shutdown` does not wait, and `kill()` only sends the signal, taking the lock-guarded handle only as §3.3 requires (no hold across a sleep, wait or poll; a poisoned lock is recovered and the kill is still issued). So the last resort keeps the "no handler other than `RunEvent::Exit` blocks on a stop" rule, on the event-loop thread too. A failure of one step is logged and does not skip the others. The last resort marks the stop done before it returns, so a later waiting caller (`RunEvent::Exit`, `disconnect_engine`, the R4 cleanup) joins a finished stop or is a no-op. The child's exit is confirmed by that waiting caller's reap, if it calls `wait`, or at process exit. On this double-spawn-failure path, `RunEvent::Exit` and `disconnect_engine` also get the immediate `kill()` with no stdin-EOF grace: that is accepted, because a grace poll would block the caller. The Windows wake mechanism stays open (erratum 1 §5); this item pins the Unix last resort only.

**Restated guarantee (replaces the last sentence of AM2 `:476`):** every path that takes L3 for a client with an owned child ends with that child stopped or killed by the worker, the fallback thread, or the inline last resort, and every non-waiting starter (allow, `confirm_quit`) is covered by the stop thread's own deadline `kill()` (§3.3) or by the last resort's immediate `kill()`. Process death (a crash or an OS kill) is outside this guarantee; AM2 L13 (`:242`) states the same limit for the L3 transition.

**Superseded, with reasons.** AM2 `:476` ("the same bounded kill path **inline on the caller's thread**": `shutdown`, then `stop_with_grace` / `kill()` within the deadline) and AM2 `:240` ("a spawn failure runs the bounded inline kill fallback on the caller's thread") are superseded: the inline `stop_with_grace` blocks for up to the deadline, which an event-loop handler may not do (D-736, D-742). The r25 text ("dedicated fallback thread" with nothing after it) is superseded by item 3, because the fallback spawn can fail for the same reason the worker spawn did. Builder note: PR #82 at `f8150055` documents and implements the AM2 `:476` form, "the bounded inline fallback on the caller's thread outside `stop_state` and `owner`" (`launcher.rs:2618`, the `stop_child_async` doc comment), with the `on_inline_fallback` test hook invoked on the spawn-failure branch (`launcher.rs:2687`). Under this erratum that branch spawns the fallback thread, and only a second spawn failure runs the non-blocking last resort inline.

### 3.5 Terms

"Inline kill" and "inline fallback" in AM2 (`:240`, `:476`, `:674`, `:720-721`) and in the r25 text mean the AM2 `:476` inline `stop_with_grace`, which §3.4 supersedes. From this erratum on there is one inline path, the **inline last resort** of §3.4 item 3, and it never waits.

### 3.6 L7 text read with erratum 1 (Argus PR #84 review N4)

- AM2 `:222` "on a dedicated worker thread" reads "on the stop thread of erratum 2 §3.4 (the worker, a fallback thread, or the inline last resort)".
- AM2 `:223-224` (step 1 `shutdown`, step 2 stop or drop) read with erratum 1 §3.2-§3.4: on Unix the cancel-pipe write and `shutdown` are both mandatory, then step 2.
- AM2 `:226` "On a reused listener it is the only step that wakes the reader, and it is enough." is superseded on Unix by erratum 1 §3.7 (D-745, Option A): `shutdown` alone is **not** enough, because it can miss a reader that is entering the wait. Both the cancel-pipe write and `shutdown(Shutdown::Both)` are mandatory. The Windows wake mechanism is left open.
- AM2 `:598` (§12 item 6) is amended by erratum 1 §3.7: the builder test is erratum 1's (T-L7e), and the rule that the builder files an amendment instead of adding a read timeout stands and is satisfied by erratum 1.
- AM2 `:674`, the killed mutation "removing the `shutdown`, so the reader stays blocked", is superseded on Unix: with the pipe in place the reader does not stay blocked. Dropping the `shutdown` is killed by erratum 1 (T-L7e-3) (the silent peer sees no EOF), and dropping the pipe write by (T-L7e-2).
- AM2 `:1009` (matrix row "Cancellation") reads "L7 (cancel-pipe write plus `shutdown` on the cancel handle, erratum 1; outside the owner; reader not joined)", with tests (T-L7), (T-L7e), (T-L13).

## 4. The `desktop shutting down` refusal (replaces the refusal sentences at AM2 `:139`, `:242`, `:435`, `:437`, `:480`, and T-L11 `:701`)

Once `exit_started` is set, or after an `exit` terminal for epoch N, an `rpc_request` that returns the **exact** string `desktop shutting down` is **not** A3 R4. The UI maps that refusal to the current epoch's `exit` terminal (`acceptTerminal` reason `"exit"`), but only if the request's epoch equals `boundEpoch` (A3 N5); a stale-epoch refusal is ignored. The same mapping applies to a `connect_engine` refusal with that string while `CONNECTING`. The refusal itself causes no `FAILED` and no `disconnect_engine` (AM2 §4.3 rule 3). If a reserved terminal for that epoch already holds a different reason, **the first terminal wins** (L3): the refusal adds no second terminal and causes no `FAILED` of its own, and that first terminal is handled as its own reason requires (a non-`exit` first terminal still takes the AM2 §4.3 failure path, AM2 `:702`). This is a Surface resolution of Copilot `4727191848`, consistent with D-732 (exactly one terminal, the terminal goes last). Otherwise the next RPC fails under A3 R4, as before amendment 2 (AM2 `:437`, unchanged).

## 5. D-738: architect acceptance recorded

Architect r9 L-3 (ledger D-738) asked that, when the reserved terminal for the epoch already carries another reason, "the synthesized `exit` supersedes `FAILED`". This erratum keeps **first terminal wins** (§4), because AM2 L3 and D-732 allow exactly one terminal per epoch, and a synthesized `exit` replacing a terminal that has already been reserved would be a second terminal. **Accepted by Surface Architect, 2026-11-28**: "first terminal wins" stands in place of the D-738 wording. The reviewer who raised L-3 (MADC Architect) and the Founder may still overrule this; D-738 stays `needs-confirmation` in the ledger.

## 6. The pre-id buffer (replaces the buffer sentences at AM2 L9 `:228`, §6.1 item 1 `:490`, and T-L9 `:678`)

A `turn/started` or `turn/completed` may arrive before this connection's `turn/start` response has returned the id. The buffer for those notifications is pinned as follows.

1. **One entry per pending start.** Each outstanding `turn/start` (counted in `pendingStarts` from admission, AM2 `:490` (a)) has at most one buffer entry, keyed by that start's **JSON-RPC request id** (its start id) and recording its `threadId`. The entry holds **at most one turn id** and, for that id, a `started` flag and a `completed` flag. There is no list of ids.
2. **Association.** A notification whose id is not yet admitted is associated with the pending start for its `threadId` only if there is exactly one (AM2 `:490`, unchanged); otherwise it is dropped and does not change the guard.
3. **Recording.** The first associated notification records its `turn.id` in the entry and sets its flag. A later notification with the **same** id sets its flag (setting a flag twice is a no-op).
4. **Overflow: F2.** A notification with a **different** turn id for an entry that already holds one is a protocol violation: one `turn/start` creates one turn. It is **F2** (`reason: "invalid-frame"`, AM2 `:302`, `:453`): `Open → Terminated` (§2.4), exactly one terminal, and the pending start fails with the connection (L6). *Choice and reason:* the pin has no numeric cap for this buffer to bound it by (AM2 `:490` gives none, and the per-entry bound of one id is the cap), so the overflow fails the start with the existing protocol-violation code. F2 is the code AM2 already uses for the neighbouring case, "a `turn/start` result whose id is already admitted or already buffered", and for an invalid terminal `turn/completed`. Dropping the second id was rejected: it could silently lose a completion and leave the guard wrong.
5. **Applying.** When the response passes AM2 §1.3 and admits `turn.id` X: if the entry holds X, its flags are applied (`started` is a no-op; `completed` removes X from the admitted set); if the entry holds a different id, the buffered events are dropped and do not change the guard (AM2 `:490`, unchanged). A `turn/start` result whose `turn.id` is already in the admitted set, or is held by another pending start's entry, is **F2** (`invalid-frame`): the id is not admitted twice.
6. **Clearing.** The entry is cleared on the reply (after step 5), a refusal, an error, the 10 s timeout (the late reply is then dropped, as today, and a later `turn/started` for it inserts nothing: (6e)), and when the connection leaves `Open`.
7. **Reachability.** For this engine the buffer is unreachable: the JSON-RPC response is written before `turn/started` (`server.ts:737-740`, `#answer` sends the result and then runs `after`; `turn/started` is emitted in that `after` hook, `server.ts:2315-2316`). The rule exists for other engines and for tests.

AM2 L9 (`:228`) "is buffered against the pending start (§6.1)" reads "is buffered against the pending start, with the entry, bound, overflow and clearing rules of erratum 2 §6".

## 7. AM2 history: cites, markers and header order

AM2 is frozen, so these markers live here, not in AM2. Each names the AM2 line at `f82dfa8`.

| AM2 line | Marker |
| --- | --- |
| `:291`, `:1165` | `server.ts:2570-2573` reads `server.ts:2573-2576` (the comment on the still-open receipt that is closed as `failed`; verified at `f82dfa8`). |
| `:1105` (r5 Argus I-6 row) | **Superseded by r23:** the 30 s TTL is **ruled** accepted (**D-731**, `needs-confirmation`). |
| `:1125` (r6 Argus L-N3 row) | **Superseded by r23:** the `disconnect`/`exit` contract is **ruled** accepted (**D-732**), and the 8 MiB cap is **ruled** a known limit and carried debt (**D-733**), both `needs-confirmation`. |
| `:1166` (r23 Argus L-N6 row) | **Superseded in part by r24** (it dropped "returns promptly" from T-L13); **restored and extended by this erratum** (§3.2: no event-loop handler other than `RunEvent::Exit` blocks on a stop). |
| `:1167` (r23 Argus L-N7 / Architect L-4 row) | **Superseded in part by r24** (expiry is a `kill()` through the stop primitive) **and by this erratum** (§3.3, §3.4: the stop thread owns the deadline; `kill()` goes through a lock-guarded handle; the only inline path is the non-blocking last resort). |
| `:1169` (r23 Architect L-5 row) | **Superseded by r24** (every caller used `stop_child` with a deadline) **and by this erratum** (§3.2: allow and `confirm_quit` hand off and return promptly; `disconnect_engine` returns once the stop has finished or `kill()` is issued). |
| `:51` (r24 header) and `:1183` (r24 row, Copilot `4727191829`) | "a bounded inline kill fallback on the caller's thread" is **superseded by r25** (this erratum §3.4): a fallback thread, then a non-blocking inline last resort. |
| `:51`, `:53` (header order) | The header lists r24 (`:51`) above r23 (`:53`). The chronological order is r23, r24, then r25 (this erratum). AM2 is not reordered, because it is frozen. |
| `:1088`, `:1097`, `:1124` (and the similar "PR body is not posted" sentences in the r18-r24 history) | These describe the PR #81 body **as of each revision**. `/workspace/a4-pin-wt-prbody.md` was a scratch file on the author's machine; it is not a repo file or a source. The PR body on GitHub is the record. |

## 8. Disposition of the r25 text (nothing dropped)

PR #84's r25 had put the following into AM2 in place. Each is now here:

| r25 in-place AM2 change (head `04cff1dc` line) | Where it lives now |
| --- | --- |
| r23 / r24 / r25 header reorder and r25 header (`:51-55`) | §7 (order recorded, not edited); this file's header |
| Refusal mapping and first terminal wins (`:141`, `:244`, `:437`, `:439`, `:484`, `:706-707`, `:711`) | §4, §5, §9 (T-L11) |
| L7 spawn-failure clause and superseded "it is enough" (`:224`, `:228`) | §3.4, §3.6 |
| L9 buffer pointer (`:230`) | §6 (last paragraph) |
| L13 steps 2-3 and §6 hand-off (`:241-242`, `:472-480`, `:484-487`, `:497`, `:499`, `:520`) | §3.1-§3.4 |
| `server.ts` cite (`:293`), markers (`:1114`, `:1134`, `:1174-1178`) | §7 |
| §6.1 buffer (`:494`), T-L9 (`:683`) | §6, §9 |
| §12 item 6 (`:602`) | §3.6 |
| UI (13) mutations (`:610`) | §9 |
| T-L7 (`:676-679`), T-L13 (`:721-730`) | §9 |
| §17 heading and r25 disposition table (`:815`, `:1198-1216`) | §10 |

## 9. Required tests (builder; added to AM2 §13)

No test may synchronise with `sleep` (erratum 1 §4): use channels, barriers or test-only hooks. A timeout is allowed only as an assertion's failure deadline. A fake clock may stand in for the 9 s and 30 s bounds.

**Carried from r25 (unchanged in substance):**

- **(T-L7)** `disconnect_engine` (and the R4 cleanup) with an owned `serve`: it waits only until `DISCONNECT_STOP_BOUND` (it does not return on hand-off and does not wait past the bound). A hook stalls the stop thread past `DISCONNECT_STOP_BOUND` in the poll loop after the lock is released, never while the lock is held: `kill()` is issued if not already issued, the child is not abandoned, and the command **returns once `kill()` has been issued**. If the worker cannot be spawned, the fallback thread runs the stop, never in the owner and never on the event-loop thread, and the child is gone within `DISCONNECT_STOP_BOUND`. On the `Exit` path with a held request lock, Exit waits on `stop_child` with the remaining `EXIT_BOUND` and does not await the reader. Killed mutations: `disconnect_engine` waits with no deadline (unbounded join); it or the R4 cleanup returns before the bound without stopping or killing the child; a worker spawn failure returns without arranging the fallback.
- **(T-L7) expiry `kill()` stall:** a hook stalls the stop thread in the poll loop after the lock is released, never while the lock is held. The deadline `kill()` goes through the lock-guarded handle shared with `stop_with_grace`; exactly one `kill()` is issued and the child is reaped. Killed mutations: a raw-pid kill after reap; a second `kill()` after the stop thread has already reaped.
- **(T-L9)** §6 cases: the buffer is applied when the response admits the matching id; dropped when there is no pending start, or the start fails, errors, times out or admits a different id; cleared when the connection leaves `Open`; a `turn/start` result whose id is already admitted, or held by another entry, is F2 and is not admitted twice; (6e): a `turn/started` after a timed-out `turn/start` inserts nothing, and that start's entry is cleared. Killed mutations: keeping the entry after a timeout, refusal or start failure; unbounded growth; double-admitting an id.
- **(T-L11)** the §4 cases: after an `exit` terminal for N or once `exit_started` is set, the exact `desktop shutting down` refusal maps to N's `exit` terminal with no `FAILED` and no `disconnect_engine`; the same before the `exit` terminal arrives; a stale-epoch refusal is ignored; a `connect_engine` refusal with that string while `CONNECTING` maps the same way; with a reserved terminal of a different reason, the first terminal wins and there is no second terminal. Killed mutations: a stale-epoch refusal taking the `boundEpoch` exit path; a refusal synthesizing a second terminal when a reserved terminal already holds a different reason.
- **(T-L13)** allow (guard `0`, or a live quit-fallback mark) then a later `RunEvent::Exit`; and an accepted `confirm_quit` then a later `RunEvent::Exit`: exactly one terminal `exit`, the starter hands off and returns promptly, Exit waits with the remaining bound (a join or a no-op if the stop already finished, including when the last resort already marked it done, §3.4 item 3) and is not ignored, and the child is gone within `EXIT_BOUND` of the first starter observation (reaped by that wait, or at process exit if the wait is a no-op).
- **(T-L13) allow only and `confirm_quit` only, with no later Exit:** the child is gone within `EXIT_BOUND` of the first starter observation. No caller waits in these cases, so the guarantee rests on the stop thread owning the deadline (§3.3); with L7 stalled, see (T-L13d). Killed mutation: the starter takes L3 and returns without handing `stop_child` off, leaving the owned child running.
- **(T-L13) stalled L7:** a hook stalls L7 for more than 2 s and, separately, past `EXIT_BOUND`, in the poll loop after the lock is released, never while the lock is held. The `CloseRequested`, allow, `confirm_quit` and `ExitRequested` handlers **return promptly**; the stop thread's id differs from the handler thread and from the event-loop thread; an owner operation (a guard update or an emit) proceeds during L7. `RunEvent::Exit` waits with the remaining `EXIT_BOUND`; with L7 stalled past the bound, it returns at about 9 s from the first starter observation (plus a small tolerance), `kill()` issued through the lock-guarded handle, and the process then exits.
- **(T-L13) `CloseRequested` wedge:** a test hook holds the owner for more than 2 s on `CloseRequested` (not only on Exit). The handler uses the same `EXIT_LOCK_WAIT` and wedge fallback (expiry treated as allow: `stop_child` without the owner), returns promptly, and the child is gone within `EXIT_BOUND`.
- **(T-L13) worker spawn failure** on allow, on `confirm_quit` (each with no later Exit), and on `RunEvent::Exit` as the starter: the fallback thread runs the stop, never in the owner and never on the event-loop thread; the child is gone within `EXIT_BOUND`.
- **(T-L13) killed mutations (carried):** Exit stopping the child without the L3 transition while the owner is available; stacking two 2 s waits (11 s); setting `shutting_down` on allow or `confirm_quit` without setting `exit_started` or without handing `stop_child` off, so a later Exit is ignored; a second close after `exit_started` at guard `0` starting a second sequence, a second L7 worker, or a second terminal; a forced `guard > 0` with `exit_started` opening a dialog; L7 work inside the owner or on the event-loop thread (killed by the thread-identity assertion); a handler that does not return promptly and blocks on the stop; expiry on the exit path returning without `kill()` or abandoning the child; `stop_child` or Exit waiting with no deadline; Exit re-running L3 or emitting a second terminal when it joins; `CloseRequested` waiting on the owner with no `EXIT_LOCK_WAIT` bound.
- **UI (13), and A4 items 15 and 22:** killed mutations: the dialog count or list omits a Starting-turn pane; a close at `pendingStarts > 0` quits silently.

**New in this erratum:**

1. **(T-L13f) Fallback spawn fails too (F2).** With a spawner seam (PR #82's `TestStopHooks::spawner` is one such seam), the worker spawn **and** the fallback spawn both fail, in turn, on allow, on `confirm_quit` (each with no later Exit), on a `CloseRequested` wedge, on `RunEvent::Exit` as the starter, on `disconnect_engine`, and on the R4 cleanup. In each case the inline last resort runs on the calling thread, outside the owner. The test asserts that the cancel pipe was written, `shutdown` was issued, and exactly one `kill()` went through the lock-guarded handle; it does not assert that the child has exited before the handler returns. An event-loop handler returns without any grace wait or `try_wait` poll (the thread is never parked: a hook asserts that no sleep, join, wait or grace poll is entered). The child's exit is confirmed by a waiting caller's reap or at process exit. Killed mutations: returning without any stop when the fallback spawn fails; running `stop_with_grace`'s grace poll inline on the event-loop thread; a raw-pid kill.
2. **(T-L13d) The stop thread owns the deadline (N1).** Allow only and `confirm_quit` only, each with no later Exit and no waiting caller, with a hook stalling L7 past `EXIT_BOUND` in the poll loop after the lock is released, never while the lock is held: the stop thread itself issues `kill()` at the deadline (fake clock) and reaps the child. Killed mutation: the expiry `kill()` is issued only by a waiting caller, so the stalled no-Exit case leaves the child running.
3. **(T-L13s) The dialog does not start the clock (N2).** A `CloseRequested` at guard `> 0` opens the quit dialog. The fake clock advances past 9 s, then `confirm_quit` is accepted. `EXIT_BOUND` counts from `confirm_quit`: the stop gets the full remaining grace, and no immediate `kill()` is issued at the `confirm_quit` moment. Also: a `CloseRequested` at guard `0` starts `EXIT_BOUND` at its own first ask. Killed mutation: `EXIT_BOUND` started at the dialog-opening `CloseRequested`.
4. **(T-L7f) Every fallback path writes the cancel pipe (N3).** With the worker spawn failing (fallback thread), and with both spawns failing (inline last resort): assert that (a) the cancel-pipe write and (b) `shutdown` both ran. Then inject a failure of (a) and assert that (b) and (c) still ran, and inject a failure of (b) and assert that (a) and (c) still ran (erratum 1 §3.4). Killed mutations: a fallback path drops the cancel-pipe write; a fallback path drops `shutdown`; a failure of one step skips another step.
5. **(T-L9b) Buffer entry and overflow (N5).** One entry per pending start, keyed by the start's request id. A second notification with the same turn id is idempotent. A notification with a different turn id for the same entry is F2 (`invalid-frame`): one terminal, and the pending start fails. Killed mutations: overwriting the held id with the second id; silently dropping the second id; growing a list of ids.
6. **(T-L11b) The refusal never adds `FAILED` of its own (N8).** With a reserved non-`exit` terminal for N, a later `desktop shutting down` refusal adds no `FAILED`, no `disconnect_engine` and no second terminal, and the first terminal still takes its own AM2 §4.3 path.

## 10. Review dispositions

### r25: Argus r9 and MADC Architect r9 of `130c1580` (commit `9e69262`, authored 2026-11-28 9:26 AM ET)

Argus r9 (`ARGUS-r9-pr81-130c1580.md`) rated `130c1580` MERGE-READY on safety and scope, with 0 Blocker / High / Medium, 3 new Lows (L-R9-1..L-R9-3) and 5 new Infos (I-R9-1..I-R9-5). MADC Architect r9 (`REVIEW-pr81-130c1580.md`) rated nothing above Low (L-1..L-5 new, L-6 carried on the live PR body; I-1..I-6). Those two files are not on the reviewers' box today; Argus checked these rows against Clio's verbatim ledger quotes (D-736..D-743). PR #84 is open and its body is posted on GitHub.

| Item | Issue | Disposition |
| --- | --- | --- |
| Argus L-R9-2 / Architect L-1 / L-4 (D-742, D-736, D-739) | allow, `confirm_quit` and `CloseRequested` could block the event loop on `stop_child` for up to 9 s; the spawn-failure inline kill could run on that thread; `CloseRequested` waited on the owner with no `EXIT_LOCK_WAIT` bound | **Fixed** in §3.1-§3.4. No handler other than `RunEvent::Exit` blocks on a stop; every handler uses the same `EXIT_LOCK_WAIT` and wedge fallback; the only inline path is the non-blocking last resort. Tests in §9. |
| Argus L-R9-1 (D-741) | Expiry `kill()` did not share a handle with `stop_with_grace` | **Fixed** in §3.3 (lock-guarded handle; never a raw pid after reap). (T-L7) mid-poll stall test in §9. |
| Argus L-R9-3 (D-743) | allow→Exit and `confirm_quit`→Exit tests could pass without the starter's stop | **Fixed.** §9 allow-only and `confirm_quit`-only cases, now with the stop thread owning the deadline (T-L13d). |
| Architect L-2 (D-737) | The pre-id buffer was unbounded, not cleared, and could double-admit | **Fixed** in §6 (one entry per pending start, overflow F2, clearing, unreachable for this engine). (T-L9), (T-L9b). |
| Architect L-3 (D-738) | The UI mapping of `desktop shutting down` was half specified | **Fixed** in §4. First terminal wins, accepted by Surface Architect (§5). |
| Architect L-5 (D-740) | Missing named killed mutations | **Fixed** in §9 (UI (13), T-L13) and in A4 items 15 and 22. |
| Argus I-R9-1 / Architect I-1 | Superseded history rows had no markers | **Fixed** in §7 (AM2 is frozen, so the markers live there). |
| Argus I-R9-2 / Architect I-2 | `server.ts:2570-2573` drifted; A4 `:9` stopped at D-729; A4 `:200`, `:202` (at `130c1580`) said "a streamed item was seen" | **Fixed:** §7 cite; A4 `:9` covers D-730..D-733; A4 `:201`, `:203` (this PR's head) say a `completed` streamed item. |
| Argus I-R9-3 | `disconnect_engine` "cannot race the old `serve`" holds at expiry only once `kill()` is issued | **Fixed** in §3.2. |
| Argus I-R9-4 | T-L7 named no stall hook past `DISCONNECT_STOP_BOUND` | **Fixed** in §9 (T-L7). |
| Architect I-6 | The AM2 header listed r24 above r23 | **Recorded, not edited** (§7): AM2 is frozen. |
| D-745 erratum alignment (commit `04cff1dc`, authored 2026-11-28 6:46 PM ET) | The r25 stop path reasserted the shutdown-only wake that erratum 1 supersedes | **Aligned:** every stop path, including both fallbacks, does the cancel-pipe write plus `shutdown` (§3.2, §3.4); the AM2 `:226` sentence, `:598`, `:674` and `:1009` are read per §3.6; A4 §8 item 9 (`:407` on this PR's head) is rewritten in place. Erratum 1 is unchanged; Windows stays open. |

### r26: Argus's PR #84 review of `04cff1dc` (2026-11-28, about 8:35 PM ET), folded the same evening

| Item | Disposition |
| --- | --- |
| F1 (Medium): frozen AM2 edited in place | **Fixed** by the Architect under the frozen rule (AM2 `:3`; README `:5-7`), as in Argus's option (a); no waiver is sought. Founder approval of the erratum 2 route (Mike, 2026-11-28, 8:44 PM ET): "I approve of Argus plan for erratum 2". AM2 is reverted to `main` plus one `Amended by` pointer; the substance is in this file; the A4 in-place edits stay (A4 is a DRAFT; the PR body cites README `:8-9`). |
| F2 (Medium): no last resort if the fallback spawn fails | **Fixed** in §3.4 item 3 (option A: non-blocking inline last resort), with a restated guarantee and (T-L13f). |
| F3 (Low): stale r25 text | **Fixed.** The local path and the "PR body is not posted" / "not merged" wording are gone (r25 text now lives here and says the PR is open with its body posted); D-745 is in this file's dispositions and the A4 r25 entry; time labels give each commit's authored time; the erratum-alignment row is above; the A4 Revisions order is r23, r24, r25. |
| F4 (Low): no superseded markers on the r24 inline-fallback text | **Fixed** in §7 (AM2 `:51`, `:1183`). |
| N1 (Low): no deadline owner for non-waiting starters | **Fixed** in §3.3, with (T-L13d). |
| N2 (Low): two starter lists | **Fixed** in §3.1 (one five-moment list; a dialog-ending close does not start `EXIT_BOUND`), with (T-L13s). |
| N3 (Low): no test that the fallback writes the pipe | **Fixed:** (T-L7f). |
| N4 (Low): residual shutdown-only text | **Fixed** in §3.6 (AM2 `:222-226`, `:674`, `:1009`). |
| N5 (Low): buffer "flag" vs id, no overflow rule | **Fixed** in §6 (overflow is F2, with the reason), with (T-L9b). |
| N6 (Low): r25 row cited `:1164`, `:1165`, `:1167` | **Fixed:** §7 cites the r23 rows at `f82dfa8` `:1166`, `:1167`, `:1169` (`:1175`, `:1176`, `:1178` on `04cff1dc`). |
| N7 (Info): "inline kill" with no antecedent | **Fixed** in §3.5. |
| N8 (Info): D-738 resolved differently from the Architect's wording | **Fixed:** §4 says the refusal itself causes no `FAILED`; §5 records the acceptance; (T-L11b). |
| N9 (Info): "only Exit waits" | **Fixed** in §3.2: no handler other than `RunEvent::Exit`, which is itself an event-loop callback and waits bounded. |
| N10 (Info): PR body cited `1c416ae8` | **Fixed** in the PR body (it cites this PR's commits). The `launcher.rs:297-311` SIGTERM remark needs no action, as Argus said. |

### r27: Argus pre-check of `427abe29` (2026-11-28, about 8:58 PM ET)

| Item | Disposition |
| --- | --- |
| L1 (Low): last-resort `kill()` goes through a `Mutex` that could be held across a wait | **Fixed** in §3.3 and §3.4 item 3: no thread holds the kill-handle lock across a sleep, `wait()`, poll or other blocking call; a poisoned lock is recovered and the kill is still issued. (T-L13f) asserts no sleep, join, wait or grace poll. |
| L2 (Low): "child no longer running before the handler returns" cannot be shown without a wait | **Fixed** in §3.4 item 3 and (T-L13f): the test asserts pipe write, `shutdown`, and exactly one `kill()`; the child's exit is confirmed by a waiting caller's reap or at process exit. |
| L3 (Low): `EXIT_LOCK_WAIT` is now per handler; a late Exit could wait past `EXIT_BOUND` | **Fixed** in §3.1 and row 2: once `exit_started` is set, the wait ends at the earlier of the handler's own `EXIT_LOCK_WAIT` and the `EXIT_BOUND` deadline. The 2 s value is unchanged. |
| L4 (Low): erratum 1 §3.4 describes L7 on the worker, which could be read to forbid the inline path | **Fixed** in the header: erratum 1 governs which wake steps run and their semantics; this erratum governs which thread runs them. |
| I1, I2, I3 (Info) | **Fixed** in §3.4 item 3: the missing grace on this path is accepted; the last resort marks the stop done (a later Exit is a join or a no-op); the Windows wake mechanism stays open (erratum 1 §5). I4, I5 and I6 are left as they stand (no D-id; README status of already-merged pins is pre-existing; the PR body placeholders are correct). |

### r28: Argus pre-check of `989c5332` (2026-11-28, about 9:08 PM ET)

| Item | Disposition |
| --- | --- |
| L5 (Low): the cap covers only the wait for the owner; a late Exit blocked on the request lock can still go past `EXIT_BOUND` | **Fixed** in §3.1 and row 2: once `exit_started` is set, a later handler's wait for the request lock and the owner ends at the earlier of that handler's own `EXIT_LOCK_WAIT` (counted per handler) and the `EXIT_BOUND` deadline. |
| L6 (Low): (T-L7) stalled mid-`try_wait` / mid-poll, which would hold the lock and block the deadline `kill()` | **Fixed** in §9: (T-L7) and the (T-L13) / (T-L13d) stall hooks stall in the poll loop after the lock is released, never while it is held. (T-L7f) had no such stall. |

## 11. Open items that stay open

This erratum rules on none of them: D-654, D-660, D-661, D-663, D-664, FDR-7(a), C49, C50, C51, C53, the D-636 and D-677 waivers, D-730 through D-733 (`needs-confirmation`), D-735 (`needs-confirmation`), D-745 (`needs-confirmation`; confirmation stays Mike's), the Windows wake mechanism (erratum 1 §5), and the fixtures-path ruling (AM2 §17). `EXIT_LOCK_WAIT` stays a proposal value, as AM2 `:470` states.

## 12. Frozen rule

Once the Founder merges this file, it is frozen (`docs/plan/README.md:5-7`). It changes only by added `Amended by` pointer lines, in one block under its status line, and by new files that name it.
