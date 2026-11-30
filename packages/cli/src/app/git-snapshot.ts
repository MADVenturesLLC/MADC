/**
 * Asynchronous git panel snapshot reader (D-502, D-506, D-756 §2.1–§2.2, §4.1–§4.5).
 *
 * Runs git commands asynchronously (never execFileSync / spawnSync), strips repo-retargeting
 * environment variables, enforces a 1500 ms per-command timeout settled on its own timer with
 * SIGKILL (so a child that ignores SIGTERM or a grandchild holding stdout cannot stall the
 * refresh), caps stdout at 1 MiB, and supports synchronous SIGKILL cancellation.
 */
import { type ChildProcess, spawn } from "node:child_process";
import { stat } from "node:fs/promises";
import type { GitSnapshot } from "./tokyo.ts";

export const GIT_COMMAND_TIMEOUT_MS = 1_500;
export const GIT_MAX_BUFFER_BYTES = 1024 * 1024;

/**
 * Git variables that retarget `git` at another repository or config scope than `cwd`. Inherited
 * values must not decide whether `cwd` looks like a repo: git EXPORTS `GIT_DIR` (and
 * `GIT_PREFIX`) to a hook, so a panel read started from inside a hook — the pre-push hook runs
 * the test suite — would report an unrelated directory as inside a work tree. Same list and
 * rationale as the engine's `GIT_REPO_OVERRIDE_KEYS` (`packages/engine/src/policy/identity.ts`),
 * duplicated here because the CLI may not import engine internals (§8.5 import rule).
 */
export const GIT_REPO_OVERRIDE_KEYS: ReadonlySet<string> = new Set([
  "GIT_DIR",
  "GIT_WORK_TREE",
  "GIT_COMMON_DIR",
  "GIT_OBJECT_DIRECTORY",
  "GIT_INDEX_FILE",
  "GIT_ALTERNATE_OBJECT_DIRECTORIES",
  "GIT_NAMESPACE",
  "GIT_CEILING_DIRECTORIES",
  "GIT_CONFIG",
  "GIT_CONFIG_GLOBAL",
  "GIT_CONFIG_SYSTEM",
  "GIT_CONFIG_NOSYSTEM",
]);

/** The child environment for a panel read: the ambient environment minus every repo override. */
export function panelGitEnv(baseEnv: NodeJS.ProcessEnv = process.env): NodeJS.ProcessEnv {
  const env: NodeJS.ProcessEnv = { ...baseEnv, GIT_TERMINAL_PROMPT: "0" };
  for (const key of Object.keys(env)) {
    if (GIT_REPO_OVERRIDE_KEYS.has(key) || key.startsWith("GIT_CONFIG_")) delete env[key];
  }
  return env;
}

type GitCommandResult =
  | { readonly kind: "ok"; readonly out: string }
  | { readonly kind: "timeout" }
  | { readonly kind: "missing" }
  | { readonly kind: "error" }
  | { readonly kind: "cancelled" };

type ActiveCommand = {
  readonly promise: Promise<GitCommandResult>;
  readonly exited: Promise<void>;
  cancel(): void;
};

function spawnGitCommand(
  cwd: string,
  args: readonly string[],
  timeoutMs = GIT_COMMAND_TIMEOUT_MS,
): ActiveCommand {
  let child: ChildProcess | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let settled = false;
  let statPending = false;
  let exitedResolved = false;
  let resolveExited: () => void = () => {};
  const exited = new Promise<void>((r) => {
    resolveExited = () => {
      if (!exitedResolved) {
        exitedResolved = true;
        r();
      }
    };
  });
  let resolveResult: (res: GitCommandResult) => void = () => {};
  const finish = (res: GitCommandResult): void => {
    if (settled) return;
    settled = true;
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
    resolveResult(res);
  };
  const killChild = (): void => {
    if (child === null) return;
    try {
      child.kill("SIGKILL");
    } catch {
      // ignore if already exited
    }
    child.stdout?.destroy();
  };

  const promise = new Promise<GitCommandResult>((resolve) => {
    resolveResult = resolve;
    try {
      child = spawn("git", args, {
        cwd,
        stdio: ["ignore", "pipe", "ignore"],
        env: panelGitEnv(),
      });
    } catch (err) {
      resolveExited();
      const code = (err as NodeJS.ErrnoException | null)?.code;
      if (code === "ENOENT") {
        void stat(cwd).then(
          (st) => finish(st.isDirectory() ? { kind: "missing" } : { kind: "error" }),
          () => finish({ kind: "error" }),
        );
      } else {
        finish({ kind: "error" });
      }
      return;
    }

    const chunks: Buffer[] = [];
    let totalBytes = 0;

    timer = setTimeout(() => {
      timer = null;
      if (settled) return;
      killChild();
      finish({ kind: "timeout" });
    }, timeoutMs);
    timer.unref?.();

    child.stdout?.on("data", (chunk: Buffer | string) => {
      if (settled) return;
      const buf = typeof chunk === "string" ? Buffer.from(chunk, "utf8") : chunk;
      totalBytes += buf.length;
      if (totalBytes > GIT_MAX_BUFFER_BYTES) {
        killChild();
        finish({ kind: "error" });
        return;
      }
      chunks.push(buf);
    });

    child.on("error", (err: NodeJS.ErrnoException) => {
      resolveExited();
      if (settled || statPending) return;
      if (err.code === "ENOENT") {
        // Node reports ENOENT both when `git` is missing from PATH and when `cwd` does not exist.
        // Only treat it as `git-missing` when `cwd` itself is an existing directory.
        // Hold `close` from beating the async `stat(cwd)` check.
        statPending = true;
        if (timer !== null) {
          clearTimeout(timer);
          timer = null;
        }
        void stat(cwd).then(
          (st) => finish(st.isDirectory() ? { kind: "missing" } : { kind: "error" }),
          () => finish({ kind: "error" }),
        );
      } else {
        finish({ kind: "error" });
      }
    });

    child.on("exit", () => {
      resolveExited();
    });

    child.on("close", (code, signal) => {
      resolveExited();
      if (settled || statPending) return;
      if (code === 0 && signal === null) {
        finish({ kind: "ok", out: Buffer.concat(chunks).toString("utf8").trim() });
      } else {
        finish({ kind: "error" });
      }
    });
  });

  return {
    promise,
    exited,
    cancel(): void {
      if (settled) return;
      killChild();
      finish({ kind: "cancelled" });
    },
  };
}

export type GitSnapshotHandle = {
  /** Resolves to the new snapshot, or `null` when cancelled before settling. */
  readonly promise: Promise<GitSnapshot | null>;
  /** Resolves once any killed direct git child has exited (used for strict serialisation). */
  readonly settledChild?: Promise<void>;
  /** Synchronously cancels this refresh and sends SIGKILL to any active direct git child. */
  cancel(): void;
};

export type GitSnapshotReader = (cwd: string) => GitSnapshotHandle;

/**
 * Start one asynchronous git panel snapshot refresh in `cwd`.
 * Steps run sequentially in the pinned order (§2.2):
 *   1. rev-parse --is-inside-work-tree
 *   2. rev-parse --abbrev-ref HEAD
 *   3. log -2 --abbrev=6 --format=%h
 *   4. rev-list --left-right --count HEAD...@{upstream}
 */
export function startGitSnapshot(
  cwd: string,
  opts?: { readonly timeoutMs?: number },
): GitSnapshotHandle {
  const timeoutMs = opts?.timeoutMs ?? GIT_COMMAND_TIMEOUT_MS;
  let cancelled = false;
  let active: ActiveCommand | null = null;
  let childExitWait: Promise<void> = Promise.resolve();

  const runStep = async (args: readonly string[]): Promise<GitCommandResult> => {
    if (cancelled) return { kind: "cancelled" };
    const cmd = spawnGitCommand(cwd, args, timeoutMs);
    active = cmd;
    childExitWait = cmd.exited;
    const res = await cmd.promise;
    if (active === cmd) active = null;
    if (cancelled) return { kind: "cancelled" };
    return res;
  };

  const promise = (async (): Promise<GitSnapshot | null> => {
    const inside = await runStep(["rev-parse", "--is-inside-work-tree"]);
    if (inside.kind === "cancelled") return null;
    if (inside.kind === "missing") return { kind: "git-missing" };
    if (inside.kind === "timeout") return { kind: "git-timeout" };
    if (inside.kind !== "ok" || inside.out !== "true") return { kind: "not-repo" };

    const branchRes = await runStep(["rev-parse", "--abbrev-ref", "HEAD"]);
    if (branchRes.kind === "cancelled") return null;
    if (branchRes.kind === "missing") return { kind: "git-missing" };
    if (branchRes.kind === "timeout") return { kind: "git-timeout" };
    const branch = branchRes.kind === "ok" ? branchRes.out : "";

    const logRes = await runStep(["log", "-2", "--abbrev=6", "--format=%h"]);
    if (logRes.kind === "cancelled") return null;
    if (logRes.kind === "missing") return { kind: "git-missing" };
    if (logRes.kind === "timeout") return { kind: "git-timeout" };
    const hashes = (logRes.kind === "ok" ? logRes.out : "")
      .split("\n")
      .map((s) => s.trim())
      .filter((s) => s !== "")
      .slice(0, 2);

    const abRes = await runStep(["rev-list", "--left-right", "--count", "HEAD...@{upstream}"]);
    if (abRes.kind === "cancelled") return null;
    if (abRes.kind === "missing") return { kind: "git-missing" };
    if (abRes.kind === "timeout") return { kind: "git-timeout" };
    let ahead: number | null = null;
    let behind: number | null = null;
    if (abRes.kind === "ok" && abRes.out !== "") {
      const parts = abRes.out.split(/\s+/);
      const a = Number(parts[0]);
      const b = Number(parts[1]);
      if (parts.length >= 2 && Number.isFinite(a) && Number.isFinite(b)) {
        ahead = a;
        behind = b;
      }
    }
    return { kind: "repo", branch, hashes, ahead, behind };
  })();

  return {
    promise,
    get settledChild(): Promise<void> {
      return childExitWait;
    },
    cancel(): void {
      cancelled = true;
      active?.cancel();
    },
  };
}

/** One uncached async snapshot read (for direct unit tests). */
export async function readGitSnapshot(
  cwd: string,
  opts?: { readonly timeoutMs?: number },
): Promise<GitSnapshot> {
  const res = await startGitSnapshot(cwd, opts).promise;
  return res ?? { kind: "not-repo" };
}
