# PIN (proposed): M3 desktop protocol, amendment 2, erratum 1: AM2 §2.4 L7 reader wake on Unix needs a cancel pipe as well as `shutdown`

*Surface Architect · 2026-11-28 · Venue: `MADVenturesLLC/MADC` · Status: **proposed until the Founder merges this PR**. Erratum to `PIN-madc-M3-desktop-protocol-amendment-2.md` ("AM2"), AM2 §2.4 L7, with consequential notes on AM2 L8, AM2 "What a builder may choose", AM2 §12 item 6 and AM2 §13 (T-L7). AM2 is frozen; per `docs/plan/README.md:3-11` it takes only an `Amended by` pointer line, and this new file carries the correction. Where this erratum and AM2 disagree on the points in §3 below, **this erratum wins**. Docs only. `protocolVersion` stays `madc-m1/1`. No engine method, param, result shape or error code changes; no engine or desktop source file changes.*

*Base: `main` @ `d86dcb474a6f2c26a2b9e81a71f0da129c2f85a0` (PR #81 merged). AM2 line numbers below are that commit's. Not stacked on any other branch or PR.*

*Ruling: Founder, Mike, 2026-11-28 4:24 PM ET, sent directly to Surface (ledger **D-745**): "Option A via an AM2 L7 erratum first." Option B was rejected. D-747: the builder does not build PR #82's production change until this erratum merges.*

## 1. The defect

AM2 §2.4 L7 (AM2 `:220-224`) pins two cancel steps: (1) `shutdown(Shutdown::Both)` on the cancel handle, then (2) stop an owned `serve`, or drop the socket on a reused listener. AM2 `:224` adds: "On a reused listener it is the only step that wakes the reader, **and it is enough**."

The builder of PR #82 (Gemini, r3) reports that this claim is false on macOS when `shutdown` races a `read()` that is just starting. The reader stays blocked until the peer closes. AM2 §12 item 6 (AM2 `:596`) already required the builder to stop and file a Surface amendment if a platform did not wake the reader; this erratum is that amendment, for Unix, and the builder did not fall back to a read timeout.

**Evidence.** The macOS numbers below are **builder-reported and NOT independently verified.** Surface Architect and MADC Architect have not run this probe or reproduced the failure; the numbers are the builder's and are recorded so a reviewer can re-run them. The macOS defect itself remains builder-only. Argus r1 ran a Linux probe (Linux 6.12) and did not reproduce a lost wakeup on Linux.

| Case | Result |
| --- | --- |
| Builder C probe, builder's Mac, Darwin 27.0.0 arm64: `SHUT_RDWR` racing read entry, idle machine | 10 / 1000 reader hangs (builder-only, unverified) |
| Same probe: `SHUT_RDWR` racing read entry, machine under load | 49 / 500 reader hangs (builder-only, unverified) |
| Same probe: `SHUT_RDWR` after the reader is already parked in `read()` | 0 / 500 hangs (builder-only, unverified) |
| Same probe: `poll([sock_fd, cancel_pipe_rd], -1)` + cancel-pipe write + `SHUT_RDWR` | 0 / 1000 hangs (builder-only, unverified) |
| In the repo: `launcher::tests::real_spawn_failure_fallback_covers_all_callers_and_respects_deadline_h2` | failed on run 68 of 100 (builder-reported) |
| Argus r1 Linux probe (Linux 6.12): `poll([sock_fd, cancel_pipe_rd], -1)` + cancel-pipe write + `SHUT_RDWR`, 1000 iterations parked and 1000 racing | 0 / 1000 hangs in each case (Argus r1, Linux) |

**Impact.** On an owned `serve` child, step 2 (stdin EOF, then the 7 s kill) still ends the connection and so still wakes the reader. On a reused listener (`reusedExisting: true`) there is no step 2 that ends the peer, so a detached reader can stay blocked until the engine exits and leak a thread and a file descriptor. `EXIT_BOUND`, `DISCONNECT_STOP_BOUND` and AM2 L5 are not affected: the reader is never joined (AM2 L7), so no bound waits on it.

## 2. What this erratum changes, and what it does not

Changes: AM2 L7's wake mechanism on Unix (§3), the "it is enough" sentence, the required tests (§4), the Windows status (§5), and the builder-choice sentence at AM2 `:243` (§3.7). It also supersedes the same "shutdown alone wakes the reader" claim at A4 pin `:406` (stated in §3.7; the A4 pin file is not edited in this PR).

Does **not** change: `EXIT_LOCK_WAIT`, `EXIT_BOUND`, `DISCONNECT_STOP_BOUND`, `QUIT_FALLBACK_TTL`, the 8 MiB line cap, the RPC allowlist, AM2 L1 through AM2 L6, AM2 L9 through AM2 L14, the AM2 §6 bound, or the `stop_child(deadline)` primitive. Nothing here rules on any open item (§6).

## 3. The corrected L7 (Unix: macOS and Linux)

**3.1 Step 1 is unchanged and mandatory.** `shutdown(Shutdown::Both)` on the cancel handle, exactly as AM2 `:221`: a `try_clone` of the stream taken at `initialize`, reachable without the request lock (AM2 §6 item 3). It stays: it is what makes the engine see this client's end of the connection go.

**3.2 Add a second wake: a cancel pipe.** On Unix, before the reader thread starts, the client creates one cancel pipe (or an equivalent fd, §3.7) with both ends close-on-exec.
- The **read end** belongs to the reader.
- The **write end** is held with the cancel handle (so it is reachable without the request lock and outside the owner), and is **non-blocking**. The reader never reads the pipe, so this does not touch the reader's blocking behaviour.
- The cancel write end **lives as long as the client** and is closed only after the client has entered `Closed` (after the AM2 L3 transition). Dropping or closing it earlier is a pin violation (T-L7e-6).
- If the pipe cannot be created, `initialize` or `connect_engine` fails with `Err` (as any pre-`Open` failure, AM2 L14). A client never runs a reader on Unix without a cancel pipe, and never falls back to `shutdown` alone.

**3.3 The reader waits on both fds before every read.** The wait is inside the `Read` implementation that sits **beneath** any buffering and the line-cap logic, so it runs before **every** underlying `read()` syscall, including the continuation reads of a partially received line:
1. `poll([socket_fd POLLIN, cancel_read_fd POLLIN], timeout = -1)`. The timeout is `-1`, an infinite wait. No other value is allowed. A return of `0` (which an infinite poll should not produce) is treated as spurious and polled again, never as `TimedOut`.
2. `EINTR` is retried. It is never an error and never a reader terminal.
3. The cancel fd is checked first. If it reports `POLLIN`, that is **cancel** (§3.5): if the socket is also ready, cancel wins and no further frame is read. If it reports `POLLHUP`, `POLLERR`, or `POLLNVAL` and the client is still `Open` (phase read atomically, without taking the owner), that is a `read-error` and the client takes the existing AM2 §2.4 `read-error` terminal; this is not the §3.5 silent-exit path. If it reports `POLLHUP`, `POLLERR`, or `POLLNVAL` after the client has entered `Closed`, that is **cancel** (§3.5).
4. Otherwise, if the socket reports any event (`POLLIN`, **`POLLHUP`, `POLLERR`, `POLLNVAL`** included), the reader performs the blocking `read()` and handles its result exactly as today: a frame, EOF (`eof`), or a read error (`read-error`), by the existing AM2 §2.4 transition. A poll `revents` flag alone never produces a terminal, a frame or an error; only the read result does.
5. The socket stays in blocking mode. Nothing sets `O_NONBLOCK` on the socket (a non-blocking socket would make `WouldBlock` reachable on the reader).

**3.4 The stop path writes both.** After the client is in `Closed`, `stop_child` runs on its worker thread, outside the owner, once, idempotently (AM2 `:220`): **(a)** write one byte to the cancel pipe (non-blocking; `EINTR` retried; `EAGAIN` means the pipe is already readable and counts as success; `EPIPE` means the reader is gone and is ignored), **(b)** `shutdown(Shutdown::Both)` (§3.1), **(c)** the existing step 2 (stop an owned `serve`, or drop the socket on a reused listener). The Founder ruling allows (a) **before or alongside** (b); concurrent issue is allowed, and neither order is required. A failure of (a) or (b) is logged and does not skip the other, and does not skip (c). The pipe write never blocks, so it cannot stall the worker or move the AM2 §6 bound. The desktop process runs with `SIGPIPE` ignored (Rust's default) and must not reset that disposition, so the write cannot raise `SIGPIPE` or terminate the process. The `EPIPE` path is tested (§4).

**3.5 What the reader does when cancel is seen.** "Cancel" here is `POLLIN` on the cancel fd, or a `POLLHUP`/`POLLERR`/`POLLNVAL` after the client has already entered `Closed` (§3.3 item 3). The reader returns: it sets `reader_done` and exits. It does **not** take the owner, does not take the `Open → Terminated` transition, enqueues nothing, and emits nothing (no event, no `madc/events-dropped`, no `madc/transport-closed`). This is consistent with the terminal rules: the cancel pipe is written only **after** the client has entered `Closed`, and the transition into `Closed` already produced the one terminal (AM2 L3, D-732) or, for a `Handshake → Closed` client, correctly none (AM2 L2). So a cancelled reader has no terminal to add and nothing to decide. It does not drain the pipe. A `POLLHUP`/`POLLERR`/`POLLNVAL` on the cancel fd while the client is still `Open` is not cancel: it is a `read-error` terminal (§3.3 item 3 and T-L7e-6).

**3.6 Invariants that stay exactly as in AM2.**
- **AM2 L1 and AM2 L5:** the cancel path never takes the owner and never performs an emit. Nothing in §3.2 through §3.5 runs inside the owner. The Open-vs-`Closed` check in §3.3 item 3 is an atomic phase read, not a take of the owner.
- **AM2 L7:** the reader is still **detached, not joined**, so the AM2 §6 bound is unchanged. The wake only makes the detached reader finish promptly.
- **AM2 L8:** idle is healthy. No read timeout, no `SO_RCVTIMEO`, and no `set_read_timeout` on any handle (AM2 §2.2 (iii)). A `WouldBlock` or `TimedOut` on the reader is still a pin violation. The poll's `-1` is a wait, not a timeout, and the pipe adds no timer.
- **File descriptors:** each fd has one owner. The reader owns the pipe read end and its stream; the cancel handle owns the write end and its socket clone. No thread closes an fd that another thread may be polling or reading. The cancel write end lives as long as the client and is closed only after the client has entered `Closed` (after the AM2 L3 transition); dropping or closing it earlier is a pin violation (T-L7e-6). After that close, or after the §3.4 (a) write, the read end may report `POLLHUP` (after any data), which is still "cancel" because the client is already `Closed`.

**3.7 Corrections to AM2 text.**
- AM2 `:224`, the sentence "On a reused listener it is the only step that wakes the reader, and it is enough." is **superseded**. Correct statement: on Unix, `shutdown` alone is **not** enough, because it can miss a reader that is entering `read()`; the cancel-pipe write (§3.4 (a)) and the `shutdown` (§3.4 (b)) are **both mandatory**, and neither may be dropped. On an owned `serve` child, step 2 remains an additional wake, but the pipe and shutdown are required for owned and reused clients alike.
- AM2 `:243` ("What a builder may choose"): add that using a pipe, an `eventfd` (Linux), a `socketpair` or another fd that supports `poll` with the same level-triggered behaviour is the builder's choice, but the pair "wake fd **and** `shutdown`" in AM2 L7 may not be weakened to either one alone, and `poll` with an infinite timeout may not be replaced by a timeout loop.
- AM2 §12 item 6 (AM2 `:596`): the "builder test with a silent peer" is now (T-L7e) in §4; the rule that the builder files an amendment instead of adding a read timeout stands and is satisfied by this erratum.
- AM2 §13 (T-L7) (AM2 `:668-672`) and the matrix row at AM2 `:1007`: keep their cases, and add §4's tests.
- AM2 `:470` (`stop_child` "It runs L7 (socket `shutdown`, then …)") and AM2 `:474` (the spawn-failure inline fallback: "`shutdown`, then `stop_with_grace` / `kill()`"): both paths also do the cancel-pipe write (§3.4 (a)) as well as the `shutdown` (§3.4 (b)). The inline fallback is not a shutdown-only path. (a) may be issued before or alongside (b); a failure of one does not skip the other, and does not skip (c).
- This erratum also **supersedes** `PIN-madc-M3-A4-multi-seat-workspace.md` `:406` (A4 pin §8 item 9), which still says a blocked reader must wake on `shutdown(Both)` alone. The A4 pin file is **not** edited in this PR. The same correction as for AM2 `:224` applies there.

## 4. Required tests (builder, `cargo test`; added to AM2 §13 (T-L7))

Each runs on every platform the desktop crate's tests run on. macOS is the platform with the reported defect, and the entry-race result must be shown there. **No test may synchronise with `sleep`.** Use channels, barriers, or a test-only hook; a timeout is allowed only as the assertion's failure deadline (the 2 s `reader_done` proposal of AM2 `:669`).

1. **(T-L7e-1) Entry-race wake, reader not yet parked.** With a silent peer held open, a reader that has not yet entered its wait: cancel (§3.4 (a) and (b), real, both) is issued while the reader is held at the entry of the wait by a hook or barrier, and then with the reader released at the same instant (barrier release, no sleep) so that the cancel races `poll` / `read` entry. `reader_done` is set within the deadline and nothing is emitted. **Run 100 times in one test, a fresh socket pair each time, with no sleep-based synchronisation; every iteration must pass.** Under load is not required, but a failing iteration fails the test.
2. **(T-L7e-2) Pipe alone wakes a parked reader.** The `shutdown` step is stubbed out by a `cfg(test)` seam, the pipe write is real, the reader is parked in the wait: it wakes and exits within the deadline. This kills the mutation "drop the pipe write" (and "replace the poll with a bare `read()`") deterministically on every platform.
3. **(T-L7e-3) `shutdown` alone wakes a parked reader.** The pipe write is stubbed out, `shutdown` is real: the reader wakes and exits within the deadline, **and** the silent peer's own read returns EOF within the deadline (the engine sees the connection go). This kills the mutation "drop the `shutdown`" deterministically (step 1 mandatory).
4. **(T-L7e-4) Cancel never emits, never takes the owner.** The test holds the owner while cancel is issued: the reader still returns within the deadline (so it did not take the owner), and after it returns no event of any kind was emitted and no second terminal exists.
5. **(T-L7e-5) L8 and the poll rules.** An idle connection longer than 10 s still produces no `WouldBlock`, `TimedOut` or terminal (AM2 (7b), unchanged). With the poll seam injected: `EINTR` twice then ready is retried and is not an error; a socket `POLLHUP`/`POLLERR` leads to a `read()` and the same terminal reason as the read result (`eof` or `read-error`), never a different one; a cancel-fd event together with a ready socket takes cancel. The injected poll seam **asserts that `timeout == -1` on every call**, and that nothing calls `set_read_timeout`.
6. **(T-L7e-6) Write-end lifetime.** While the client is still `Open`, the test drops or closes the cancel write end (and does not issue the §3.4 (a) write or the shutdown). The client takes a defined `read-error` terminal (AM2 §2.4). A silent `reader_done` with no terminal fails the test.

The `EPIPE` path of §3.4 (a) is tested: with the read end already closed, the stop-path write returns `EPIPE`, is ignored, and the process does not die (`SIGPIPE` did not terminate it).

**Killed mutations (each must make at least one named test fail):** (i) remove the cancel-pipe write (T-L7e-2); (ii) remove the `shutdown` (T-L7e-3); (iii) replace the `poll` with a bare `read()` (T-L7e-2, and T-L7e-1 on macOS); (iv) give `poll` a finite timeout or a `WouldBlock`/`TimedOut` path (T-L7e-5); (v) make the reader take the owner or emit on cancel (T-L7e-4); (vi) drop or close the write end while `Open` so the reader exits silently with no terminal (T-L7e-6). T-L7e-1 alone cannot kill (ii) off macOS, because the race is a macOS kernel behaviour; that is why T-L7e-2 and T-L7e-3 exist.

## 5. Windows: unverified, mechanism left open

The Windows transport is a named pipe (amendment-1 §4, amendment-1 `:126`), not an `AF_UNIX` stream socket. **This erratum pins nothing for Windows.** The wake mechanism there is **left open**. Whether `shutdown`-style cancellation alone wakes a blocked Windows reader is **UNVERIFIED**, and the "it is enough" sentence is not to be relied on there either. A Windows desktop build needs its own Surface amendment, with its own evidence, before it ships. Nothing in this PR is a Windows ruling.

## 6. Open items that stay open

This erratum rules on none of them: D-654, D-661, D-663, D-664, FDR-7(a), C53, the D-636 and D-677 waivers, D-730 through D-733, and the fixtures-path ruling (AM2 §17; not ruled here). D-745 stays relayed and needs-confirmation until Clio's ledger confirms it.
