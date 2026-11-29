//! M3-A2 launcher for `madc-engine serve` (`docs/plan/PIN-madc-M3-desktop-protocol-amendment-1.md`
//! §1, §2, §2a, §4, §5, §6).
//!
//! Connects over `$MADC_HOME/engine.sock` on POSIX (Windows named pipe unverified), never embeds
//! any agent loop, tools, or credentials, never auto-retries or respawns on failure, and never
//! removes `$MADC_HOME/engine.lock`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};
use std::env;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(unix)]
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;

pub const PROTOCOL_VERSION: &str = "madc-m1/1";
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(1);
pub const START_WINDOW: Duration = Duration::from_secs(5);
pub const UNINITIALIZED_KILL_GRACE: Duration = Duration::from_secs(2);
pub const INITIALIZED_KILL_GRACE: Duration = Duration::from_secs(7);
pub const STDERR_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);
pub const MAX_STDERR_RETAINED_BYTES: usize = 64 * 1024;
pub const INTERACTIVE_RPC_TIMEOUT: Duration = Duration::from_secs(10);
pub const EXIT_LOCK_WAIT: Duration = Duration::from_secs(2);
pub const DISCONNECT_STOP_BOUND: Duration = INITIALIZED_KILL_GRACE;
pub const EXIT_BOUND: Duration = Duration::from_secs(9);
/// 3 s shown-ack window: builder default under AM2 §6.1, not a Founder ruling, not covered by D-731.
pub const QUIT_SHOWN_ACK_BOUND: Duration = Duration::from_secs(3);
pub const QUIT_FALLBACK_TTL: Duration = Duration::from_secs(30);
pub const MAX_CWD_BYTES: usize = 4096;
pub const MAX_TURN_INPUT_BYTES: usize = 65_536;

static NEXT_EPOCH: AtomicU64 = AtomicU64::new(1);
static NEXT_QUIT_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

/// M3-A4 desktop IPC method allowlist. Any method outside this set is refused in Rust before
/// taking any lock or touching the engine socket. Refusal string keeps the A2/A3 prefix
/// verbatim (`AM2 §1.1` item 4).
pub const ALLOWED_RPC_METHODS: &[&str] = &[
    "initialize",
    "room/inspect",
    "session/search",
    "session/read",
    "seat/list",
    "thread/start",
    "turn/start",
    "turn/interrupt",
];

pub fn validate_rpc_method(method: &str) -> Result<(), String> {
    if ALLOWED_RPC_METHODS.contains(&method) {
        Ok(())
    } else {
        Err(format!("RPC method not allowed by M3-A2 desktop shell: {method}"))
    }
}

pub fn is_valid_id(s: &str) -> bool {
    if s.is_empty() || s.len() > 128 {
        return false;
    }
    let bytes = s.as_bytes();
    bytes[0].is_ascii_alphanumeric()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
}

fn rpc_param_refused(method: &str, reason: &str) -> String {
    format!("RPC params refused by desktop shell for {method}: {reason}")
}

fn require_empty_object(method: &str, params: &Value) -> Result<(), String> {
    let obj = params
        .as_object()
        .ok_or_else(|| rpc_param_refused(method, "params must be an object"))?;
    if !obj.is_empty() {
        return Err(rpc_param_refused(method, "unknown parameter"));
    }
    Ok(())
}

/// Rust-side parameter validation for M3-A4 desktop methods (`AM2 §1.2`, R5).
/// Runs after `validate_rpc_method` and BEFORE any lock, connection check, or socket write.
/// Never echoes unknown key names and never triggers `disconnect_engine`.
pub fn validate_rpc_params(method: &str, params: &Value) -> Result<(), String> {
    match method {
        "initialize" | "session/search" | "session/read" => Ok(()),
        "room/inspect" | "seat/list" => require_empty_object(method, params),
        "thread/start" => {
            let obj = params
                .as_object()
                .ok_or_else(|| rpc_param_refused(method, "params must be an object"))?;
            for key in obj.keys() {
                if key != "seatId" && key != "cwd" {
                    return Err(rpc_param_refused(method, "unknown parameter"));
                }
            }
            if let Some(seat_val) = obj.get("seatId") {
                let seat = seat_val
                    .as_str()
                    .ok_or_else(|| rpc_param_refused(method, "seatId must be a valid id"))?;
                if !is_valid_id(seat) {
                    return Err(rpc_param_refused(method, "seatId must be a valid id"));
                }
            }
            if let Some(cwd_val) = obj.get("cwd") {
                let cwd = cwd_val.as_str().ok_or_else(|| {
                    rpc_param_refused(method, "cwd must be an absolute path string")
                })?;
                if cwd.is_empty() || cwd.len() > MAX_CWD_BYTES {
                    return Err(rpc_param_refused(
                        method,
                        "cwd length must be 1..=4096 bytes",
                    ));
                }
                if cwd.as_bytes().contains(&0) {
                    return Err(rpc_param_refused(method, "cwd must not contain NUL"));
                }
                if !Path::new(cwd).is_absolute() {
                    return Err(rpc_param_refused(method, "cwd must be an absolute path"));
                }
            }
            Ok(())
        }
        "turn/start" => {
            let obj = params
                .as_object()
                .ok_or_else(|| rpc_param_refused(method, "params must be an object"))?;
            for key in obj.keys() {
                if key != "threadId" && key != "input" && key != "mode" {
                    return Err(rpc_param_refused(method, "unknown parameter"));
                }
            }
            let thread_id = obj
                .get("threadId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| rpc_param_refused(method, "threadId must be a valid id"))?;
            if !is_valid_id(thread_id) {
                return Err(rpc_param_refused(method, "threadId must be a valid id"));
            }
            let input_arr = obj
                .get("input")
                .and_then(|v| v.as_array())
                .ok_or_else(|| {
                    rpc_param_refused(method, "input must be an array of one text item")
                })?;
            if input_arr.len() != 1 {
                return Err(rpc_param_refused(
                    method,
                    "input must contain exactly one item",
                ));
            }
            let item = input_arr[0]
                .as_object()
                .ok_or_else(|| rpc_param_refused(method, "input item must be an object"))?;
            if item.len() != 2
                || item.get("type").and_then(|v| v.as_str()) != Some("text")
                || item.get("text").and_then(|v| v.as_str()).is_none()
            {
                return Err(rpc_param_refused(
                    method,
                    "input item must have exactly type \"text\" and string text",
                ));
            }
            let text = item
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            if text.trim().is_empty() {
                return Err(rpc_param_refused(
                    method,
                    "input text must not be empty",
                ));
            }
            if text.len() > MAX_TURN_INPUT_BYTES {
                return Err(rpc_param_refused(
                    method,
                    "input text exceeds 65536 bytes",
                ));
            }
            if let Some(mode_val) = obj.get("mode") {
                if mode_val.as_str() != Some("headless") {
                    return Err(rpc_param_refused(
                        method,
                        "mode must be absent or \"headless\"",
                    ));
                }
            }
            Ok(())
        }
        "turn/interrupt" => {
            let obj = params
                .as_object()
                .ok_or_else(|| rpc_param_refused(method, "params must be an object"))?;
            for key in obj.keys() {
                if key != "threadId" && key != "turnId" {
                    return Err(rpc_param_refused(method, "unknown parameter"));
                }
            }
            let thread_id = obj
                .get("threadId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| rpc_param_refused(method, "threadId must be a valid id"))?;
            if !is_valid_id(thread_id) {
                return Err(rpc_param_refused(method, "threadId must be a valid id"));
            }
            let turn_id = obj
                .get("turnId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| rpc_param_refused(method, "turnId must be a valid id"))?;
            if !is_valid_id(turn_id) {
                return Err(rpc_param_refused(method, "turnId must be a valid id"));
            }
            Ok(())
        }
        _ => Err(rpc_param_refused(method, "unknown method")),
    }
}

/// Append a chunk to the retained stderr buffer while keeping only the tail within `max_bytes`
/// on a valid UTF-8 boundary. The drain thread continues reading until EOF so `serve` never
/// blocks on a full stderr pipe (§1.3).
pub fn push_stderr_capped(buf: &mut String, chunk: &str, max_bytes: usize) {
    buf.push_str(chunk);
    if buf.len() > max_bytes {
        let mut cut = buf.len() - max_bytes;
        while cut < buf.len() && !buf.is_char_boundary(cut) {
            cut += 1;
        }
        buf.drain(..cut);
    }
}

pub const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;
pub const FORWARD_QUEUE_CAPACITY: usize = 4096;
pub const MAX_SEARCH_MATCHES: usize = 200;
const GENESIS_HASH_ZEROS: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoundedLine {
    Line(String),
    Eof,
    Oversize,
    InvalidUtf8,
    ReadError(ErrorKind, String),
}

/// Bounded JSONL frame reader (`AM2 §2.2`) shared by handshake and reader thread.
/// Appends at most `MAX_LINE_BYTES + 1` bytes into `buf` (capping `buf` capacity) and stops
/// without further reading, allocation, or parsing if no `\n` appears within `MAX_LINE_BYTES`.
pub fn read_bounded_line<R: BufRead>(reader: &mut R, buf: &mut Vec<u8>) -> BoundedLine {
    buf.clear();
    loop {
        let avail = match reader.fill_buf() {
            Ok(chunk) => chunk,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return BoundedLine::ReadError(e.kind(), e.to_string()),
        };
        if avail.is_empty() {
            // AM2 §2.2: unterminated fragment followed by EOF is discarded and ends as eof.
            return BoundedLine::Eof;
        }
        if let Some(nl_pos) = avail.iter().position(|&b| b == b'\n') {
            if buf.len() + nl_pos > MAX_LINE_BYTES {
                return BoundedLine::Oversize;
            }
            if nl_pos > 0 {
                let needed = buf.len() + nl_pos;
                if needed > buf.capacity() {
                    let target = buf
                        .capacity()
                        .saturating_mul(2)
                        .max(needed)
                        .max(4096)
                        .min(MAX_LINE_BYTES + 1);
                    buf.reserve_exact(target - buf.len());
                }
                buf.extend_from_slice(&avail[..nl_pos]);
            }
            reader.consume(nl_pos + 1);
            if buf.last() == Some(&b'\r') {
                buf.pop();
            }
            return match std::str::from_utf8(buf) {
                Ok(s) => BoundedLine::Line(s.to_string()),
                Err(_) => BoundedLine::InvalidUtf8,
            };
        }
        let rem_cap = (MAX_LINE_BYTES + 1).saturating_sub(buf.len());
        let take = avail.len().min(rem_cap);
        if take > 0 {
            let needed = buf.len() + take;
            if needed > buf.capacity() {
                let target = buf
                    .capacity()
                    .saturating_mul(2)
                    .max(needed)
                    .max(4096)
                    .min(MAX_LINE_BYTES + 1);
                buf.reserve_exact(target - buf.len());
            }
            buf.extend_from_slice(&avail[..take]);
        }
        reader.consume(take);
        if buf.len() > MAX_LINE_BYTES {
            return BoundedLine::Oversize;
        }
    }
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_sha40(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_finite_number(v: &Value) -> bool {
    v.as_f64().is_some_and(f64::is_finite)
}

fn is_uint(v: &Value) -> bool {
    v.as_u64().is_some()
}

fn is_non_empty_trimmed(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty())
}

fn is_lane(s: &str) -> bool {
    matches!(
        s,
        "allowed-direct" | "allowed-via-vendor-agent" | "interactive-only" | "forbidden"
    )
}

fn is_turn_mode(s: &str) -> bool {
    matches!(s, "interactive" | "headless")
}

fn is_session_ref_path(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("sessions/") else {
        return false;
    };
    let Some(id) = rest.strip_suffix(".jsonl") else {
        return false;
    };
    is_valid_id(id)
}

fn validate_rpc_error_body(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    obj.get("code").is_some_and(is_finite_number)
        && obj.get("message").and_then(|m| m.as_str()).is_some()
}

fn validate_worktree_identity(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    let Some(top) = obj.get("topLevel").and_then(|v| v.as_str()) else {
        return false;
    };
    if top.is_empty() || top.as_bytes().contains(&0) || !Path::new(top).is_absolute() {
        return false;
    }
    let Some(remote) = obj.get("remote") else {
        return false;
    };
    if !(remote.is_null() || remote.is_string()) {
        return false;
    }
    let Some(head) = obj.get("head") else {
        return false;
    };
    head.is_null() || head.as_str().is_some_and(is_sha40)
}

fn validate_handoff_link(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    obj.get("sourceThreadId")
        .and_then(|v| v.as_str())
        .is_some_and(is_valid_id)
        && obj
            .get("sourceSeatId")
            .and_then(|v| v.as_str())
            .is_some_and(is_valid_id)
        && obj
            .get("handoffId")
            .and_then(|v| v.as_str())
            .is_some_and(is_valid_id)
        && obj.get("sourceSeq").is_some_and(is_uint)
        && obj
            .get("sourceHash")
            .and_then(|v| v.as_str())
            .is_some_and(is_hex64)
}

fn validate_evidence_ref(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    match obj.get("kind").and_then(|v| v.as_str()) {
        Some("session" | "servedModel") => {
            obj.len() == 4
                && obj
                    .get("path")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_session_ref_path)
                && obj.get("seq").is_some_and(is_uint)
                && obj
                    .get("hash")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_hex64)
        }
        Some("git") => {
            obj.len() == 3
                && obj
                    .get("sha")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_sha40)
                && obj
                    .get("remote")
                    .is_some_and(|r| r.is_null() || r.is_string())
        }
        _ => false,
    }
}

fn validate_served_model_fields(obj: &serde_json::Map<String, Value>) -> bool {
    obj.get("requestedModel").is_some_and(|v| v.is_string())
        && obj.get("servedModel").is_some_and(|v| v.is_string())
        && obj.get("backing").is_some_and(|v| v.is_string())
        && obj.get("providerId").is_some_and(|v| v.is_string())
        && obj
            .get("lane")
            .and_then(|v| v.as_str())
            .is_some_and(is_lane)
        && obj
            .get("mode")
            .and_then(|v| v.as_str())
            .is_some_and(is_turn_mode)
        && obj
            .get("fallbackFrom")
            .is_some_and(|v| v.is_null() || v.is_string())
        && obj.get("vendorReported").is_some_and(|v| v.is_boolean())
}

/// Closed shape check for `Item` (`AM2 §3.2.1 (e)`).
pub fn validate_item(v: &Value, allow_in_progress: bool) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    if !obj
        .get("id")
        .and_then(|v| v.as_str())
        .is_some_and(is_valid_id)
    {
        return false;
    }
    let Some(status) = obj.get("status").and_then(|v| v.as_str()) else {
        return false;
    };
    let status_ok = matches!(status, "completed" | "failed")
        || (allow_in_progress && status == "inProgress");
    if !status_ok {
        return false;
    }
    match obj.get("kind").and_then(|v| v.as_str()) {
        Some("userMessage") => {
            let Some(content) = obj.get("content").and_then(|v| v.as_array()) else {
                return false;
            };
            content.iter().all(|part| {
                part.as_object().is_some_and(|p| {
                    p.get("type").and_then(|t| t.as_str()) == Some("text")
                        && p.get("text").is_some_and(|t| t.is_string())
                })
            })
        }
        Some("agentMessage") => obj.get("text").is_some_and(|v| v.is_string()),
        Some("toolCall") => {
            obj.get("name").is_some_and(|v| v.is_string()) && obj.contains_key("arguments")
        }
        Some("toolResult") => {
            obj.get("callId").is_some_and(|v| v.is_string())
                && obj.get("name").is_some_and(|v| v.is_string())
                && obj.get("output").is_some_and(|v| v.is_string())
                && obj.get("isError").is_some_and(|v| v.is_boolean())
        }
        Some("error") => {
            obj.get("message").is_some_and(|v| v.is_string())
                && (!obj.contains_key("code") || obj.get("code").is_some_and(is_finite_number))
        }
        Some("servedModel") => validate_served_model_fields(obj),
        _ => false,
    }
}

pub fn validate_thread_shape(thread: &Value, require_idle: bool, expected_seat: Option<&str>) -> bool {
    let Some(obj) = thread.as_object() else {
        return false;
    };
    let Some(id) = obj.get("id").and_then(|v| v.as_str()) else {
        return false;
    };
    let Some(seat_id) = obj.get("seatId").and_then(|v| v.as_str()) else {
        return false;
    };
    if !is_valid_id(id) || !is_valid_id(seat_id) {
        return false;
    }
    if let Some(expected) = expected_seat {
        if seat_id != expected {
            return false;
        }
    }
    let Some(status) = obj.get("status").and_then(|v| v.as_str()) else {
        return false;
    };
    let status_ok = if require_idle {
        status == "idle"
    } else {
        matches!(status, "idle" | "active" | "closed")
    };
    if !status_ok {
        return false;
    }
    if !obj.get("cwd").is_some_and(|v| v.is_null() || v.is_string()) {
        return false;
    }
    obj.get("createdAt").is_some_and(is_finite_number)
        && obj.get("updatedAt").is_some_and(is_finite_number)
        && obj.get("preview").is_some_and(|v| v.is_string())
}

pub fn validate_turn_started_shape(turn: &Value, expected_thread_id: Option<&str>) -> bool {
    let Some(obj) = turn.as_object() else {
        return false;
    };
    let Some(id) = obj.get("id").and_then(|v| v.as_str()) else {
        return false;
    };
    let Some(tid) = obj.get("threadId").and_then(|v| v.as_str()) else {
        return false;
    };
    if !is_valid_id(id) || !is_valid_id(tid) {
        return false;
    }
    if let Some(expected) = expected_thread_id {
        if tid != expected {
            return false;
        }
    }
    if obj.get("status").and_then(|v| v.as_str()) != Some("inProgress") {
        return false;
    }
    if obj.get("error") != Some(&Value::Null) || obj.get("completedAt") != Some(&Value::Null) {
        return false;
    }
    if !obj.get("startedAt").is_some_and(is_finite_number) {
        return false;
    }
    obj.get("items")
        .and_then(|v| v.as_array())
        .is_some_and(|items| items.iter().all(|it| validate_item(it, true)))
}

pub fn validate_turn_completed_shape(turn: &Value) -> bool {
    let Some(obj) = turn.as_object() else {
        return false;
    };
    if !obj
        .get("id")
        .and_then(|v| v.as_str())
        .is_some_and(is_valid_id)
        || !obj
            .get("threadId")
            .and_then(|v| v.as_str())
            .is_some_and(is_valid_id)
    {
        return false;
    }
    let Some(status) = obj.get("status").and_then(|v| v.as_str()) else {
        return false;
    };
    let err_ok = match status {
        "failed" => obj.get("error").is_some_and(validate_rpc_error_body),
        "completed" | "interrupted" => obj.get("error") == Some(&Value::Null),
        _ => return false,
    };
    if !err_ok {
        return false;
    }
    if !obj.get("startedAt").is_some_and(is_finite_number)
        || !obj.get("completedAt").is_some_and(is_finite_number)
    {
        return false;
    }
    obj.get("items")
        .and_then(|v| v.as_array())
        .is_some_and(|items| items.iter().all(|it| validate_item(it, true)))
}

/// Closed shape check for `initialize` result (`AM2 §3.2.1 (i)`, §13 (7o)).
pub fn validate_initialize_result(result: &Value) -> Result<(String, String, String), String> {
    let Some(obj) = result.as_object() else {
        return Err("invalid initialize response: result must be an object".to_string());
    };
    let Some(protocol_version) = obj.get("protocolVersion").and_then(|v| v.as_str()) else {
        return Err("invalid initialize response: protocolVersion must be a string".to_string());
    };
    if protocol_version != PROTOCOL_VERSION {
        return Err(format!(
            "protocol version mismatch: expected {PROTOCOL_VERSION}, got {protocol_version}"
        ));
    }
    let Some(server_info) = obj.get("serverInfo").and_then(|v| v.as_object()) else {
        return Err("invalid initialize response: serverInfo must be an object".to_string());
    };
    let Some(server_name) = server_info.get("name").and_then(|v| v.as_str()) else {
        return Err("invalid initialize response: serverInfo.name must be a string".to_string());
    };
    if server_name != "madc-engine" {
        return Err(format!(
            "invalid initialize response: unexpected serverInfo.name: {server_name}"
        ));
    }
    let Some(server_version) = server_info.get("version").and_then(|v| v.as_str()) else {
        return Err("invalid initialize response: serverInfo.version must be a string".to_string());
    };
    Ok((
        protocol_version.to_string(),
        server_name.to_string(),
        server_version.to_string(),
    ))
}

pub fn validate_seat_list_result(result: &Value) -> bool {
    let Some(data) = result
        .as_object()
        .and_then(|o| o.get("data"))
        .and_then(|v| v.as_array())
    else {
        return false;
    };
    data.iter().all(|entry| {
        let Some(obj) = entry.as_object() else {
            return false;
        };
        if !obj
            .get("id")
            .and_then(|v| v.as_str())
            .is_some_and(is_valid_id)
            || !obj.get("path").is_some_and(|v| v.is_string())
        {
            return false;
        }
        match obj.get("ok").and_then(|v| v.as_bool()) {
            Some(true) => {
                let ver_ok = obj
                    .get("version")
                    .and_then(|v| v.as_u64())
                    .is_some_and(|n| n == 1 || n == 2);
                let dn_ok = obj
                    .get("displayName")
                    .is_some_and(|v| v.is_null() || v.is_string());
                let mem_ok = obj
                    .get("memory")
                    .and_then(|v| v.as_object())
                    .is_some_and(|m| match m.get("mode").and_then(|v| v.as_str()) {
                        Some("in-session") => true,
                        Some("file") => m.get("path").is_some_and(|v| v.is_string()),
                        _ => false,
                    });
                let tools_ok = obj
                    .get("tools")
                    .and_then(|v| v.as_object())
                    .and_then(|t| t.get("deny"))
                    .and_then(|v| v.as_array())
                    .is_some_and(|a| a.iter().all(|s| s.is_string()));
                let policy_ok = obj
                    .get("policy")
                    .and_then(|v| v.as_object())
                    .and_then(|p| p.get("headlessOk"))
                    .is_some_and(|v| v.is_boolean());
                ver_ok
                    && dn_ok
                    && obj.get("role").is_some_and(|v| v.is_string())
                    && obj.get("pinnedModel").is_some_and(|v| v.is_string())
                    && obj.get("preferredBacking").is_some_and(|v| v.is_string())
                    && obj
                        .get("fallbacks")
                        .and_then(|v| v.as_array())
                        .is_some_and(|a| a.iter().all(|s| s.is_string()))
                    && mem_ok
                    && tools_ok
                    && policy_ok
                    && obj
                        .get("warnings")
                        .and_then(|v| v.as_array())
                        .is_some_and(|a| a.iter().all(|s| s.is_string()))
            }
            Some(false) => {
                obj.get("code")
                    .is_some_and(|v| v.is_i64() || v.is_u64())
                    && obj
                        .get("issues")
                        .and_then(|v| v.as_array())
                        .is_some_and(|a| a.iter().all(|s| s.is_string()))
            }
            None => false,
        }
    })
}

pub fn validate_session_search_result(result: &Value) -> bool {
    let Some(matches) = result
        .as_object()
        .and_then(|o| o.get("matches"))
        .and_then(|v| v.as_array())
    else {
        return false;
    };
    if matches.len() > MAX_SEARCH_MATCHES {
        return false;
    }
    matches.iter().all(|m| {
        let Some(obj) = m.as_object() else {
            return false;
        };
        obj.get("threadId")
            .and_then(|v| v.as_str())
            .is_some_and(is_valid_id)
            && obj
                .get("seatId")
                .and_then(|v| v.as_str())
                .is_some_and(is_valid_id)
            && obj.get("seq").is_some_and(is_uint)
            && obj
                .get("hash")
                .and_then(|v| v.as_str())
                .is_some_and(is_hex64)
            && obj.get("ts").is_some_and(is_finite_number)
            && obj
                .get("type")
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.is_empty())
            && obj.get("snippet").is_some_and(|v| v.is_string())
    })
}

pub fn validate_turn_interrupt_result(result: &Value) -> bool {
    result.as_object().is_some_and(|o| o.is_empty())
}

fn validate_lane_status_obj(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    obj.get("status")
        .and_then(|s| s.as_str())
        .is_some_and(is_lane)
        && obj.get("credentialClass").is_some_and(|c| c.is_string())
}

pub fn validate_session_read_result(result: &Value, expected_thread_id: &str) -> bool {
    let Some(obj) = result.as_object() else {
        return false;
    };
    let Some(tid) = obj.get("threadId").and_then(|v| v.as_str()) else {
        return false;
    };
    if !is_valid_id(tid) || (!expected_thread_id.is_empty() && tid != expected_thread_id) {
        return false;
    }
    let Some(chain_ok) = obj.get("chainOk").and_then(|v| v.as_bool()) else {
        return false;
    };
    let Some(events) = obj.get("events").and_then(|v| v.as_array()) else {
        return false;
    };
    if !chain_ok {
        return events.is_empty();
    }
    if events.is_empty() {
        return false;
    }

    let mut seat_0: Option<&str> = None;
    let mut prev_hash: &str = GENESIS_HASH_ZEROS;
    let mut open_worktree_present = false;
    let mut open_top_level: Option<String> = None;

    for (idx, ev) in events.iter().enumerate() {
        let Some(ev_obj) = ev.as_object() else {
            return false;
        };
        // Closed 9-key envelope
        if ev_obj.len() != 9 {
            return false;
        }
        if ev_obj.get("v").and_then(|v| v.as_u64()) != Some(1) {
            return false;
        }
        if ev_obj.get("seq").and_then(|v| v.as_u64()) != Some(idx as u64) {
            return false;
        }
        if !ev_obj.get("ts").is_some_and(is_finite_number) {
            return false;
        }
        let Some(ev_tid) = ev_obj.get("threadId").and_then(|v| v.as_str()) else {
            return false;
        };
        if ev_tid != tid {
            return false;
        }
        let Some(ev_seat) = ev_obj.get("seatId").and_then(|v| v.as_str()) else {
            return false;
        };
        if !is_valid_id(ev_seat) {
            return false;
        }
        match seat_0 {
            None => seat_0 = Some(ev_seat),
            Some(first) if first != ev_seat => return false,
            _ => {}
        }
        let Some(ev_prev) = ev_obj.get("prevHash").and_then(|v| v.as_str()) else {
            return false;
        };
        let Some(ev_hash) = ev_obj.get("hash").and_then(|v| v.as_str()) else {
            return false;
        };
        if !is_hex64(ev_prev) || !is_hex64(ev_hash) || ev_prev != prev_hash {
            return false;
        }
        prev_hash = ev_hash;

        let Some(ev_type) = ev_obj.get("type").and_then(|v| v.as_str()) else {
            return false;
        };
        if idx == 0 && ev_type != "session.open" {
            return false;
        }
        if idx >= 1 && ev_type == "session.open" {
            return false;
        }
        let Some(payload) = ev_obj.get("payload").and_then(|v| v.as_object()) else {
            return false;
        };

        let payload_ok = match ev_type {
            "session.open" => {
                let base_ok = payload
                    .get("cwd")
                    .is_some_and(|v| v.is_null() || v.is_string())
                    && payload.get("backing").is_some_and(|v| v.is_string())
                    && payload.get("providerId").is_some_and(|v| v.is_string())
                    && payload.get("pinnedModel").is_some_and(|v| v.is_string());
                if !base_ok {
                    return false;
                }
                let has_handoff = payload.contains_key("handoff");
                let has_worktree = payload.contains_key("worktree");
                if has_handoff != has_worktree {
                    return false;
                }
                if has_handoff {
                    let h = &payload["handoff"];
                    let w = &payload["worktree"];
                    if !(h.is_null() || validate_handoff_link(h)) {
                        return false;
                    }
                    if !(w.is_null() || validate_worktree_identity(w)) {
                        return false;
                    }
                    open_worktree_present = true;
                    open_top_level = w
                        .as_object()
                        .and_then(|wo| wo.get("topLevel"))
                        .and_then(|tl| tl.as_str())
                        .map(|s| s.to_string());
                }
                true
            }
            "turn.start" => {
                let base_ok = payload
                    .get("turnId")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_valid_id)
                    && payload.get("inputText").is_some_and(|v| v.is_string());
                if !base_ok {
                    return false;
                }
                let has_mode = payload.contains_key("mode");
                let has_presence = payload.contains_key("presence");
                let has_tty = payload.contains_key("tty");
                if has_mode || has_presence || has_tty {
                    let Some(mode) = payload.get("mode").and_then(|v| v.as_str()) else {
                        return false;
                    };
                    let Some(presence) = payload.get("presence").and_then(|v| v.as_str()) else {
                        return false;
                    };
                    if !is_turn_mode(mode) {
                        return false;
                    }
                    match presence {
                        "verified" => {
                            let Some(tty) = payload.get("tty").and_then(|v| v.as_object()) else {
                                return false;
                            };
                            let tty_ok = tty.get("device").is_some_and(|v| v.is_string())
                                && tty
                                    .get("session")
                                    .is_some_and(|v| v.is_null() || v.is_string())
                                && tty
                                    .get("confirmation")
                                    .and_then(|v| v.as_str())
                                    .is_some_and(|c| c == "keypress" || c == "carried");
                            if !tty_ok {
                                return false;
                            }
                        }
                        "absent" => {
                            if has_tty {
                                return false;
                            }
                        }
                        _ => return false,
                    }
                }
                if let Some(bs) = payload.get("briefServed") {
                    let Some(bs_obj) = bs.as_object() else {
                        return false;
                    };
                    if bs_obj.len() != 3
                        || !bs_obj
                            .get("handoffId")
                            .and_then(|v| v.as_str())
                            .is_some_and(is_valid_id)
                        || !bs_obj.get("sourceSeq").is_some_and(is_uint)
                        || !bs_obj
                            .get("sourceHash")
                            .and_then(|v| v.as_str())
                            .is_some_and(is_hex64)
                    {
                        return false;
                    }
                }
                true
            }
            "item" => {
                payload
                    .get("turnId")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_valid_id)
                    && payload
                        .get("item")
                        .is_some_and(|it| validate_item(it, true))
            }
            "servedModel" => {
                payload
                    .get("turnId")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_valid_id)
                    && validate_served_model_fields(payload)
            }
            "fallback.rejected" => {
                payload
                    .get("turnId")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_valid_id)
                    && payload.get("candidate").is_some_and(|v| v.is_string())
                    && payload
                        .get("assignedLane")
                        .is_some_and(validate_lane_status_obj)
                    && payload
                        .get("candidateLane")
                        .is_some_and(validate_lane_status_obj)
                    && payload.get("reason").and_then(|v| v.as_str())
                        == Some("fallback-lane-mismatch")
            }
            "repo.decision" => {
                let dec = payload.get("decision").and_then(|v| v.as_str());
                let reason = payload.get("reason").and_then(|v| v.as_str());
                let dec_ok = match (dec, reason) {
                    (Some("allow"), Some("repo-allowed" | "not-repo-gated")) => true,
                    (Some("deny"), Some("repo-not-allowed" | "repo-identity-ambiguous")) => true,
                    _ => false,
                };
                payload
                    .get("turnId")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_valid_id)
                    && payload.get("providerId").is_some_and(|v| v.is_string())
                    && payload
                        .get("remote")
                        .is_some_and(|v| v.is_null() || v.is_string())
                    && payload
                        .get("topLevel")
                        .is_some_and(|v| v.is_null() || v.is_string())
                    && dec_ok
            }
            "turn.end" => {
                payload
                    .get("turnId")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_valid_id)
                    && payload
                        .get("status")
                        .and_then(|v| v.as_str())
                        .is_some_and(|s| matches!(s, "completed" | "interrupted" | "failed"))
                    && payload
                        .get("error")
                        .is_some_and(|e| e.is_null() || validate_rpc_error_body(e))
            }
            "session.close" => {
                if !payload.get("reason").is_some_and(|v| v.is_string()) {
                    return false;
                }
                if open_worktree_present && !payload.contains_key("worktree") {
                    return false;
                }
                if let Some(w) = payload.get("worktree") {
                    if !w.is_null() {
                        if !validate_worktree_identity(w) {
                            return false;
                        }
                        let close_tl = w
                            .as_object()
                            .and_then(|wo| wo.get("topLevel"))
                            .and_then(|v| v.as_str());
                        if open_top_level.as_deref() != close_tl {
                            return false;
                        }
                    }
                }
                true
            }
            "handoff.out" => {
                payload
                    .get("handoffId")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_valid_id)
                    && payload.get("turnId").is_some_and(|t| {
                        t.is_null() || t.as_str().is_some_and(is_valid_id)
                    })
                    && payload
                        .get("targetSeatId")
                        .and_then(|v| v.as_str())
                        .is_some_and(is_valid_id)
                    && payload.get("brief").is_some_and(is_non_empty_trimmed)
            }
            "handoff.link" => {
                payload
                    .get("handoffId")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_valid_id)
                    && payload
                        .get("targetThreadId")
                        .and_then(|v| v.as_str())
                        .is_some_and(is_valid_id)
                    && payload
                        .get("targetSeatId")
                        .and_then(|v| v.as_str())
                        .is_some_and(is_valid_id)
                    && payload
                        .get("targetGenesisHash")
                        .and_then(|v| v.as_str())
                        .is_some_and(is_hex64)
            }
            "handoff.aborted" => {
                payload
                    .get("handoffId")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_valid_id)
                    && payload
                        .get("reason")
                        .and_then(|v| v.as_str())
                        .is_some_and(|r| {
                            matches!(
                                r,
                                "target-open-failed"
                                    | "target-genesis-unavailable"
                                    | "interrupted"
                            )
                        })
                    && payload
                        .get("error")
                        .is_some_and(|e| e.is_null() || validate_rpc_error_body(e))
            }
            "founderDecision" => {
                payload.len() == 5
                    && payload
                        .get("decisionId")
                        .and_then(|v| v.as_str())
                        .is_some_and(is_valid_id)
                    && payload
                        .get("turnId")
                        .and_then(|v| v.as_str())
                        .is_some_and(is_valid_id)
                    && payload.get("question").is_some_and(is_non_empty_trimmed)
                    && payload
                        .get("recommendedDefault")
                        .is_some_and(is_non_empty_trimmed)
                    && payload
                        .get("evidenceRefs")
                        .and_then(|v| v.as_array())
                        .is_some_and(|refs| !refs.is_empty() && refs.iter().all(validate_evidence_ref))
            }
            "founderDecision.resolved" => {
                payload.len() == 5
                    && payload
                        .get("decisionId")
                        .and_then(|v| v.as_str())
                        .is_some_and(is_valid_id)
                    && payload.get("decisionSeq").is_some_and(is_uint)
                    && payload
                        .get("decisionHash")
                        .and_then(|v| v.as_str())
                        .is_some_and(is_hex64)
                    && payload
                        .get("outcome")
                        .and_then(|v| v.as_str())
                        .is_some_and(|o| o == "accepted-default" || o == "decided")
                    && payload.get("resolution").is_some_and(is_non_empty_trimmed)
            }
            _ => false,
        };
        if !payload_ok {
            return false;
        }
    }
    true
}

fn is_valid_finding_code(code: &str) -> bool {
    matches!(
        code,
        "integrity"
            | "brief-unserved"
            | "handoff-mismatch"
            | "handoff-terminal-conflict"
            | "evidence-ref-mismatch"
            | "decision-resolution-mismatch"
            | "duplicate-id"
            | "handoff-incomplete"
            | "handoff-unverifiable"
            | "evidence-ref-unresolved"
            | "worktree-head-unreadable"
            | "not-cleanly-closed"
    )
}

pub fn validate_room_inspect_result(result: &Value) -> bool {
    let Some(room) = result.as_object().and_then(|o| o.get("room")).and_then(|v| v.as_object()) else {
        return false;
    };
    if !room.get("home").is_some_and(|v| v.is_string()) {
        return false;
    }
    let Some(threads) = room.get("threads").and_then(|v| v.as_array()) else {
        return false;
    };
    let Some(counts) = room.get("counts").and_then(|v| v.as_object()) else {
        return false;
    };
    let Some(c_threads) = counts.get("threads").and_then(|v| v.as_u64()) else {
        return false;
    };
    let Some(c_pass) = counts.get("pass").and_then(|v| v.as_u64()) else {
        return false;
    };
    let Some(c_warn) = counts.get("warn").and_then(|v| v.as_u64()) else {
        return false;
    };
    let Some(c_fail) = counts.get("fail").and_then(|v| v.as_u64()) else {
        return false;
    };
    let Some(c_open_dec) = counts.get("openDecisions").and_then(|v| v.as_u64()) else {
        return false;
    };

    let mut pass_tally: u64 = 0;
    let mut warn_tally: u64 = 0;
    let mut fail_tally: u64 = 0;
    let mut open_dec_tally: u64 = 0;
    let mut prev_tid: Option<&str> = None;

    for row in threads {
        let Some(r) = row.as_object() else {
            return false;
        };
        let Some(tid) = r.get("threadId").and_then(|v| v.as_str()) else {
            return false;
        };
        if !is_valid_id(tid) {
            return false;
        }
        if let Some(prev) = prev_tid {
            if prev >= tid {
                return false;
            }
        }
        prev_tid = Some(tid);

        if !r.get("path").is_some_and(|v| v.is_string()) {
            return false;
        }
        let Some(level) = r.get("level").and_then(|v| v.as_str()) else {
            return false;
        };
        match level {
            "pass" => pass_tally += 1,
            "warn" => warn_tally += 1,
            "fail" => fail_tally += 1,
            _ => return false,
        }

        let Some(chain) = r.get("chain").and_then(|v| v.as_object()) else {
            return false;
        };
        let Some(chain_ok) = chain.get("ok").and_then(|v| v.as_bool()) else {
            return false;
        };
        if chain_ok {
            if !r
                .get("seatId")
                .and_then(|v| v.as_str())
                .is_some_and(is_valid_id)
            {
                return false;
            }
        } else {
            if r.get("seatId") != Some(&Value::Null)
                || level != "fail"
                || !chain
                    .get("line")
                    .and_then(|v| v.as_u64())
                    .is_some_and(|n| n >= 1)
                || !chain.get("reason").is_some_and(|v| v.is_string())
                || !chain
                    .get("kind")
                    .and_then(|v| v.as_str())
                    .is_some_and(|k| k == "torn-tail" || k == "integrity")
            {
                return false;
            }
        }

        let Some(handoff) = r.get("handoff").and_then(|v| v.as_object()) else {
            return false;
        };
        if !handoff
            .get("inbound")
            .is_some_and(|v| v.is_null() || validate_handoff_link(v))
            || !handoff.get("outboundCount").is_some_and(is_uint)
            || !handoff.get("oneWay").is_some_and(|v| v.is_boolean())
        {
            return false;
        }

        let Some(worktree) = r.get("worktree").and_then(|v| v.as_object()) else {
            return false;
        };
        let Some(wt_open) = worktree.get("open") else {
            return false;
        };
        let Some(wt_close) = worktree.get("close") else {
            return false;
        };
        let Some(wt_missing) = worktree.get("missing").and_then(|v| v.as_bool()) else {
            return false;
        };
        if !(wt_open.is_null() || validate_worktree_identity(wt_open))
            || !(wt_close.is_null() || validate_worktree_identity(wt_close))
        {
            return false;
        }
        if !chain_ok && (!wt_open.is_null() || !wt_close.is_null() || wt_missing) {
            return false;
        }
        if !wt_close.is_null() {
            if wt_open.is_null() {
                return false;
            }
            let open_tl = wt_open.as_object().and_then(|o| o.get("topLevel")).and_then(|v| v.as_str());
            let close_tl = wt_close.as_object().and_then(|o| o.get("topLevel")).and_then(|v| v.as_str());
            if open_tl != close_tl {
                return false;
            }
        }

        let Some(open_decisions) = r.get("openDecisions").and_then(|v| v.as_array()) else {
            return false;
        };
        if !chain_ok && !open_decisions.is_empty() {
            return false;
        }
        for dec in open_decisions {
            let Some(d) = dec.as_object() else {
                return false;
            };
            let ok_dec = d.get("threadId").and_then(|v| v.as_str()) == Some(tid)
                && d.get("seatId")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_valid_id)
                && d.get("seq").is_some_and(is_uint)
                && d.get("hash")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_hex64)
                && d.get("ts").is_some_and(is_finite_number)
                && d.get("decisionId")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_valid_id)
                && d.get("turnId")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_valid_id)
                && d.get("question").is_some_and(is_non_empty_trimmed)
                && d.get("recommendedDefault").is_some_and(is_non_empty_trimmed)
                && d.get("evidenceRefs")
                    .and_then(|v| v.as_array())
                    .is_some_and(|refs| !refs.is_empty() && refs.iter().all(validate_evidence_ref));
            if !ok_dec {
                return false;
            }
        }
        open_dec_tally += open_decisions.len() as u64;

        let Some(findings) = r.get("findings").and_then(|v| v.as_array()) else {
            return false;
        };
        let mut saw_fail = false;
        let mut saw_warn = false;
        for f in findings {
            let Some(fo) = f.as_object() else {
                return false;
            };
            let Some(f_lvl) = fo.get("level").and_then(|v| v.as_str()) else {
                return false;
            };
            match f_lvl {
                "fail" => saw_fail = true,
                "warn" => saw_warn = true,
                _ => return false,
            }
            if !fo
                .get("code")
                .and_then(|v| v.as_str())
                .is_some_and(is_valid_finding_code)
                || !fo.get("detail").is_some_and(|v| v.is_string())
            {
                return false;
            }
        }
        if !chain_ok {
            if findings.len() != 1 {
                return false;
            }
            let fo = findings[0].as_object().unwrap();
            if fo.get("level").and_then(|v| v.as_str()) != Some("fail")
                || fo.get("code").and_then(|v| v.as_str()) != Some("integrity")
            {
                return false;
            }
        } else {
            let expected_level = if saw_fail {
                "fail"
            } else if saw_warn {
                "warn"
            } else {
                "pass"
            };
            if level != expected_level {
                return false;
            }
        }
    }

    c_threads == threads.len() as u64
        && c_pass == pass_tally
        && c_warn == warn_tally
        && c_fail == fail_tally
        && c_open_dec == open_dec_tally
}

pub fn validate_rpc_result(method: &str, params: &Value, result: &Value) -> bool {
    match method {
        "initialize" => validate_initialize_result(result).is_ok(),
        "room/inspect" => validate_room_inspect_result(result),
        "session/search" => validate_session_search_result(result),
        "session/read" => {
            let expected_tid = params.get("threadId").and_then(|v| v.as_str()).unwrap_or("");
            validate_session_read_result(result, expected_tid)
        }
        "seat/list" => validate_seat_list_result(result),
        "thread/start" => {
            let expected_seat = params
                .get("seatId")
                .and_then(|v| v.as_str())
                .unwrap_or("madc-default");
            result
                .as_object()
                .and_then(|o| o.get("thread"))
                .is_some_and(|t| validate_thread_shape(t, true, Some(expected_seat)))
        }
        "turn/start" => {
            let expected_tid = params.get("threadId").and_then(|v| v.as_str()).unwrap_or("");
            result
                .as_object()
                .and_then(|o| o.get("turn"))
                .is_some_and(|t| validate_turn_started_shape(t, Some(expected_tid)))
        }
        "turn/interrupt" => validate_turn_interrupt_result(result),
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum NotificationVerdict {
    Forwardable { method: String, params: Value },
    Discard,
    UnknownNotification,
    InvalidNotification { terminal: bool },
}

pub fn validate_notification(method: &str, params: &Value) -> NotificationVerdict {
    // AM2 §2.2 / §5 F10: check madc/ prefix FIRST before forwarding/discard lookups.
    if method.starts_with("madc/") {
        return NotificationVerdict::UnknownNotification;
    }
    match method {
        "item/started" | "item/agentMessage/delta" => NotificationVerdict::Discard,
        "room/updated" => {
            let ok = params.as_object().is_some_and(|p| {
                p.get("reason")
                    .and_then(|v| v.as_str())
                    .is_some_and(|r| matches!(r, "thread" | "turn" | "handoff" | "decision"))
                    && p.get("threadId")
                        .and_then(|v| v.as_str())
                        .is_some_and(is_valid_id)
            });
            if ok {
                NotificationVerdict::Forwardable {
                    method: method.to_string(),
                    params: params.clone(),
                }
            } else {
                NotificationVerdict::InvalidNotification { terminal: false }
            }
        }
        "thread/started" => {
            let ok = params
                .as_object()
                .and_then(|p| p.get("thread"))
                .is_some_and(|t| validate_thread_shape(t, false, None));
            if ok {
                NotificationVerdict::Forwardable {
                    method: method.to_string(),
                    params: params.clone(),
                }
            } else {
                NotificationVerdict::InvalidNotification { terminal: false }
            }
        }
        "turn/started" => {
            let ok = params
                .as_object()
                .and_then(|p| p.get("turn"))
                .is_some_and(|t| validate_turn_started_shape(t, None));
            if ok {
                NotificationVerdict::Forwardable {
                    method: method.to_string(),
                    params: params.clone(),
                }
            } else {
                NotificationVerdict::InvalidNotification { terminal: false }
            }
        }
        "turn/completed" => {
            let ok = params
                .as_object()
                .and_then(|p| p.get("turn"))
                .is_some_and(validate_turn_completed_shape);
            if ok {
                NotificationVerdict::Forwardable {
                    method: method.to_string(),
                    params: params.clone(),
                }
            } else {
                // AM2 §3.2.1: invalid turn/completed is terminal F2 invalid-frame!
                NotificationVerdict::InvalidNotification { terminal: true }
            }
        }
        "item/completed" => {
            let ok = params.as_object().is_some_and(|p| {
                p.get("threadId")
                    .and_then(|v| v.as_str())
                    .is_some_and(is_valid_id)
                    && p.get("turnId")
                        .and_then(|v| v.as_str())
                        .is_some_and(is_valid_id)
                    && p.get("item")
                        .is_some_and(|it| validate_item(it, false))
            });
            if ok {
                NotificationVerdict::Forwardable {
                    method: method.to_string(),
                    params: params.clone(),
                }
            } else {
                NotificationVerdict::InvalidNotification { terminal: false }
            }
        }
        _ => NotificationVerdict::UnknownNotification,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum FrameClass {
    ResponseError { id: u64, error: Value },
    ResponseOk { id: u64, result: Value },
    Notification(NotificationVerdict),
    InvalidFrame(String),
}

pub fn classify_incoming_frame(line: &str) -> FrameClass {
    let val: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return FrameClass::InvalidFrame(format!("invalid JSON from engine: {e}")),
    };
    let Some(obj) = val.as_object() else {
        return FrameClass::InvalidFrame("invalid-frame: JSON message must be an object".to_string());
    };
    let has_id = obj.contains_key("id");
    let has_method = obj.contains_key("method");
    if has_id && has_method {
        return FrameClass::InvalidFrame(
            "invalid-frame: frame carries both id and method".to_string(),
        );
    }
    if !has_id && !has_method {
        return FrameClass::InvalidFrame(
            "invalid-frame: frame carries neither id nor method".to_string(),
        );
    }
    if has_id {
        let Some(id) = obj.get("id").and_then(|v| v.as_u64()) else {
            return FrameClass::InvalidFrame("invalid-frame: response id must be uint".to_string());
        };
        if let Some(err) = obj.get("error") {
            return FrameClass::ResponseError {
                id,
                error: err.clone(),
            };
        }
        if let Some(res) = obj.get("result") {
            return FrameClass::ResponseOk {
                id,
                result: res.clone(),
            };
        }
        return FrameClass::InvalidFrame(
            "invalid-frame: response missing result and error".to_string(),
        );
    }
    let Some(method) = obj.get("method").and_then(|v| v.as_str()) else {
        return FrameClass::InvalidFrame(
            "invalid-frame: notification method must be string".to_string(),
        );
    };
    if method.is_empty() {
        return FrameClass::InvalidFrame(
            "invalid-frame: notification method must be non-empty".to_string(),
        );
    }
    let params = obj.get("params").unwrap_or(&Value::Null);
    FrameClass::Notification(validate_notification(method, params))
}

#[derive(Debug, Default)]
struct DropBucket {
    pending: u64,
    last_emit: Option<Instant>,
}

/// 1-second rate limiter per drop reason (`AM2 §3.3`, §13 (7g)). No background timer; emits
/// accumulated counts when a subsequent frame runs at least 1 s after the last emission.
#[derive(Debug, Default)]
pub struct DropRateLimiter {
    unknown: DropBucket,
    invalid: DropBucket,
}

impl DropRateLimiter {
    pub fn record_drop(&mut self, reason: &str, now: Instant) -> Option<(&'static str, u64)> {
        let (canonical, bucket) = match reason {
            "unknown-notification" => ("unknown-notification", &mut self.unknown),
            "invalid-notification" => ("invalid-notification", &mut self.invalid),
            _ => return None,
        };
        bucket.pending += 1;
        Self::maybe_flush_bucket(canonical, bucket, now)
    }

    pub fn flush_due(&mut self, now: Instant) -> Vec<(&'static str, u64)> {
        let mut out = Vec::new();
        if let Some(ev) = Self::maybe_flush_bucket("unknown-notification", &mut self.unknown, now) {
            out.push(ev);
        }
        if let Some(ev) = Self::maybe_flush_bucket("invalid-notification", &mut self.invalid, now) {
            out.push(ev);
        }
        out
    }

    fn maybe_flush_bucket(
        reason: &'static str,
        bucket: &mut DropBucket,
        now: Instant,
    ) -> Option<(&'static str, u64)> {
        if bucket.pending == 0 {
            return None;
        }
        let due = match bucket.last_emit {
            None => true,
            Some(prev) => now.saturating_duration_since(prev) >= Duration::from_secs(1),
        };
        if due {
            let count = bucket.pending;
            bucket.pending = 0;
            bucket.last_emit = Some(now);
            Some((reason, count))
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInfo {
    pub socket_path: String,
    pub reused_existing: bool,
    pub protocol_version: String,
    pub server_name: String,
    pub server_version: String,
    pub cold_start_ms: u64,
    pub connection_epoch: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ServeExitClass {
    Clean { code: i32 },
    Stopped { code: Option<i32>, signal: Option<i32> },
    UsageOrHome { code: i32 },
    Owned { code: i32 },
    UnsafePath { code: i32 },
    ListenError { code: i32 },
    ShutdownDeadline { code: i32 },
    InternalFault { code: i32, raw_code: Option<i32> },
}

/// Classify a `madc-engine serve` exit per amendment 1 §6.
pub fn classify_exit(
    code: Option<i32>,
    signal: Option<i32>,
    launcher_killed: bool,
) -> ServeExitClass {
    if code.is_none() && signal.is_some() {
        return ServeExitClass::Stopped { code: None, signal };
    }
    #[cfg(windows)]
    if code == Some(1) && launcher_killed {
        return ServeExitClass::Stopped {
            code: Some(1),
            signal: None,
        };
    }
    #[cfg(not(windows))]
    let _ = launcher_killed;

    match code {
        Some(0) | Some(130) | Some(143) => ServeExitClass::Clean {
            code: code.unwrap(),
        },
        Some(2) => ServeExitClass::UsageOrHome { code: 2 },
        Some(20) => ServeExitClass::Owned { code: 20 },
        Some(21) => ServeExitClass::UnsafePath { code: 21 },
        Some(22) => ServeExitClass::ListenError { code: 22 },
        Some(23) => ServeExitClass::ShutdownDeadline { code: 23 },
        Some(24) => ServeExitClass::InternalFault {
            code: 24,
            raw_code: Some(24),
        },
        other => ServeExitClass::InternalFault {
            code: 24,
            raw_code: other,
        },
    }
}

/// Parse amendment 1 §2a's pinned exit-20 lock-holder reason line and build the manual recovery
/// message. The launcher never deletes `engine.lock`.
pub fn format_lock_owner_guidance(stderr_text: &str) -> Option<String> {
    const PREFIX: &str = "madc-engine serve: home owned by pid ";
    for line in stderr_text.lines().rev() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(PREFIX) {
            if let Some((pid_str, lock_path)) = rest.split_once(": ") {
                if let Ok(pid) = pid_str.parse::<u32>() {
                    if pid > 0 && !lock_path.is_empty() {
                        let check_hint = if cfg!(windows) {
                            format!("confirm in Task Manager no `madc-engine serve` process with PID {pid} is running")
                        } else {
                            format!("confirm no `madc-engine serve` process with PID {pid} is running (`ps -p {pid} -o command=`)")
                        };
                        return Some(format!(
                            "Home lock held by PID {pid} ({lock_path}). Manual recovery: (i) {check_hint}; (ii) if none is running, manually remove {lock_path}."
                        ));
                    }
                }
            }
        }
    }
    None
}

/// Resolve `$MADC_HOME` (absolute override or `$HOME/.madc`).
pub fn resolve_madc_home() -> Result<PathBuf, String> {
    if let Ok(override_val) = env::var("MADC_HOME") {
        if !override_val.is_empty() {
            let p = PathBuf::from(&override_val);
            if !p.is_absolute() {
                return Err("MADC_HOME must be an absolute path".to_string());
            }
            return Ok(p);
        }
    }
    let home = env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .map_err(|_| "cannot resolve HOME directory".to_string())?;
    Ok(PathBuf::from(home).join(".madc"))
}

/// Strip Rust's Windows verbatim prefix (`\\?\` or `\\?\UNC\`) so the canonical path matches
/// Node's `fs.realpathSync.native(MADC_HOME)` before SHA-256 hashing (amendment 1 §2 / §4).
/// Windows named-pipe transport remains unverified in CI.
pub fn strip_windows_verbatim_prefix(path: &str) -> String {
    if let Some(unc) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        path.to_string()
    }
}

/// Compute the Windows named pipe path from a canonicalized `MADC_HOME` string.
pub fn windows_pipe_name_from_realpath(canonical_path: &str) -> String {
    let normalized = strip_windows_verbatim_prefix(canonical_path);
    let mut hasher = Sha256::new();
    hasher.update(normalized.as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    format!(r"\\.\pipe\madc-{hex}")
}

/// Canonical socket/pipe path per amendment 1 §1, §2 & §4.
/// Returns `Ok(None)` on Windows when `$MADC_HOME` does not exist yet (pin line 50: no listener
/// can exist yet, so the caller skips the probe and spawns `serve`).
/// Windows branch is unverified in CI.
pub fn try_engine_socket_path(home: &Path) -> Result<Option<String>, String> {
    if cfg!(windows) {
        match std::fs::canonicalize(home) {
            Ok(canonical) => Ok(Some(windows_pipe_name_from_realpath(
                &canonical.to_string_lossy(),
            ))),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("Windows pipe realpath failed: {e}")),
        }
    } else {
        Ok(Some(home.join("engine.sock").to_string_lossy().into_owned()))
    }
}

/// Canonical socket/pipe path when `$MADC_HOME` is expected to exist.
#[allow(dead_code)]
pub fn engine_socket_path(home: &Path) -> Result<String, String> {
    try_engine_socket_path(home)?
        .ok_or_else(|| "Windows pipe realpath failed (home absent)".to_string())
}

#[derive(Debug, Clone)]
pub struct LaunchConfig {
    pub home: PathBuf,
    pub runtime_bin: String,
    pub engine_entry: PathBuf,
}

impl LaunchConfig {
    pub fn from_env() -> Result<Self, String> {
        let home = resolve_madc_home()?;
        let runtime_bin = env::var("MADC_ENGINE_RUNTIME").unwrap_or_else(|_| "node".to_string());
        let engine_entry = if let Ok(explicit) = env::var("MADC_ENGINE_BIN") {
            PathBuf::from(explicit)
        } else {
            // Default relative to repo root (`packages/desktop/src-tauri` -> `packages/engine/src/bin.ts`).
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../engine/src/bin.ts")
        };
        Ok(Self {
            home,
            runtime_bin,
            engine_entry,
        })
    }
}

struct SharedChildInner {
    child: Child,
    reaped: bool,
    exit_status: Option<ExitStatus>,
    kill_issued: bool,
    #[cfg(test)]
    kill_count: u64,
}

/// Lock-guarded `Child` handle shared between the L7 stop worker and the deadline expiry path
/// (`AM2 §6`, C6/C8). The worker acquires the lock only per `try_wait` poll and NEVER holds it
/// across sleep; `kill_once()` goes through `Child::kill()` strictly once and never after reap.
#[derive(Clone)]
struct SharedChild(Arc<Mutex<SharedChildInner>>);

impl SharedChild {
    fn new(child: Child) -> Self {
        Self(Arc::new(Mutex::new(SharedChildInner {
            child,
            reaped: false,
            exit_status: None,
            kill_issued: false,
            #[cfg(test)]
            kill_count: 0,
        })))
    }

    fn try_wait(&self) -> Option<ExitStatus> {
        let mut g = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if g.reaped {
            return g.exit_status;
        }
        if let Ok(Some(status)) = g.child.try_wait() {
            g.reaped = true;
            g.exit_status = Some(status);
            return Some(status);
        }
        None
    }

    #[cfg(unix)]
    fn send_sigterm_if_alive(&self) {
        let mut g = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if g.reaped {
            return;
        }
        if let Ok(Some(status)) = g.child.try_wait() {
            g.reaped = true;
            g.exit_status = Some(status);
            return;
        }
        let pid = g.child.id();
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGTERM);
        }
    }

    /// Kill through the lock-guarded `Child` handle at most once, never after reap.
    fn kill_once(&self) -> bool {
        let mut g = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if g.reaped || g.kill_issued {
            return false;
        }
        if let Ok(Some(status)) = g.child.try_wait() {
            g.reaped = true;
            g.exit_status = Some(status);
            return false;
        }
        g.kill_issued = true;
        #[cfg(test)]
        {
            g.kill_count += 1;
        }
        let _ = g.child.kill();
        true
    }

    /// Poll `try_wait` briefly (releasing the lock across sleeps) to reap a killed child.
    fn reap_bounded(&self, max_wait: Duration) -> Option<ExitStatus> {
        let end = Instant::now() + max_wait;
        loop {
            if let Some(status) = self.try_wait() {
                return Some(status);
            }
            if Instant::now() >= end {
                return None;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[cfg(test)]
    fn kill_count(&self) -> u64 {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .kill_count
    }

    #[cfg(test)]
    fn is_reaped(&self) -> bool {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).reaped
    }
}

struct SpawnedServe {
    child: SharedChild,
    stdin: Option<ChildStdin>,
    stderr_buf: Arc<Mutex<String>>,
    stderr_done: Option<mpsc::Receiver<()>>,
    stderr_thread: Option<thread::JoinHandle<()>>,
    initialized: bool,
    /// Set by the Erratum 2 §3.4 Tier 3 non-blocking inline last resort after `kill_once()` so
    /// dropping `SpawnedServe` does not enter `try_wait_status()` or `stop()` on the calling thread.
    skip_drop_stop: bool,
}

impl SpawnedServe {
    /// Wait (bounded by `timeout`, pattern 1) for the stderr drain thread to observe EOF and
    /// return the retained tail of drained stderr text.
    fn drain_stderr(&mut self, timeout: Duration) -> String {
        if let Some(rx) = self.stderr_done.take() {
            if rx.recv_timeout(timeout).is_ok() {
                if let Some(handle) = self.stderr_thread.take() {
                    let _ = handle.join();
                }
            } else {
                // Bounded wait expired (e.g. a grandchild kept stderr open): detach rather than hang.
                let _ = self.stderr_thread.take();
            }
        }
        self.stderr_buf
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn try_wait_status(&mut self) -> Option<ExitStatus> {
        self.child.try_wait()
    }

    /// Stop `serve` per amendment 1 §5 and return its exit status once reaped:
    /// - Initialized child: close stdin (EOF) first; wait up to 7 s before SIGKILL.
    /// - Never-initialized child: on Unix, SIGTERM first (keeping stdin open so the signal wins
    ///   as first trigger), then SIGKILL after 2 s; on Windows, close stdin first.
    fn stop(&mut self) -> Option<ExitStatus> {
        self.stop_with_grace(INITIALIZED_KILL_GRACE, UNINITIALIZED_KILL_GRACE)
    }

    fn stop_with_grace(
        &mut self,
        initialized_grace: Duration,
        uninitialized_grace: Duration,
    ) -> Option<ExitStatus> {
        let grace = if self.initialized {
            initialized_grace
        } else {
            uninitialized_grace
        };
        self.stop_with_deadline_hooks(Instant::now() + grace, None)
    }

    fn stop_with_deadline_hooks(
        &mut self,
        deadline: Instant,
        hooks: Option<&TestStopHooks>,
    ) -> Option<ExitStatus> {
        let now = || {
            hooks
                .and_then(|h| h.now_fn.as_ref())
                .map(|f| f())
                .unwrap_or_else(Instant::now)
        };
        let grace = if self.initialized {
            INITIALIZED_KILL_GRACE
        } else {
            UNINITIALIZED_KILL_GRACE
        };
        let effective_deadline = deadline.min(now() + grace);
        if self.initialized {
            // Close stdin (EOF) first (§5 & §4 Windows).
            drop(self.stdin.take());
            while now() < effective_deadline {
                // Lock is held ONLY inside try_wait() and released before any hook or sleep
                // (Erratum 2 §3.3, §9 / r28 L6).
                if let Some(status) = self.child.try_wait() {
                    return Some(status);
                }
                if let Some(cb) = hooks.and_then(|h| h.on_grace_poll_or_sleep.as_ref()) {
                    cb();
                }
                if let Some(cb) = hooks.and_then(|h| h.on_poll_iter.as_ref()) {
                    cb();
                    if now() >= effective_deadline {
                        break;
                    }
                }
                let rem = effective_deadline.saturating_duration_since(now());
                if rem.is_zero() {
                    break;
                }
                thread::sleep(rem.min(Duration::from_millis(20)));
            }
            // Stop thread owns `deadline` (Erratum 2 §3.3): issues kill() itself at expiry + reaps.
            self.child.kill_once();
            self.child.reap_bounded(Duration::from_secs(2))
        } else {
            #[cfg(not(unix))]
            drop(self.stdin.take());
            #[cfg(unix)]
            self.child.send_sigterm_if_alive();
            while now() < effective_deadline {
                if let Some(status) = self.child.try_wait() {
                    drop(self.stdin.take());
                    return Some(status);
                }
                if let Some(cb) = hooks.and_then(|h| h.on_grace_poll_or_sleep.as_ref()) {
                    cb();
                }
                if let Some(cb) = hooks.and_then(|h| h.on_poll_iter.as_ref()) {
                    cb();
                    if now() >= effective_deadline {
                        break;
                    }
                }
                let rem = effective_deadline.saturating_duration_since(now());
                if rem.is_zero() {
                    break;
                }
                thread::sleep(rem.min(Duration::from_millis(20)));
            }
            self.child.kill_once();
            let status = self.child.reap_bounded(Duration::from_secs(2));
            drop(self.stdin.take());
            status
        }
    }
}

impl Drop for SpawnedServe {
    fn drop(&mut self) {
        if !self.skip_drop_stop && self.try_wait_status().is_none() {
            let _ = self.stop();
        }
    }
}

pub trait EventSink: Send + Sync + 'static {
    fn emit_engine_event(&self, payload: Value) -> Result<(), String>;
    fn emit_quit_requested(&self, payload: Value) -> Result<(), String>;
}

#[cfg(test)]
#[derive(Default)]
pub struct NullEventSink;

#[cfg(test)]
impl EventSink for NullEventSink {
    fn emit_engine_event(&self, _payload: Value) -> Result<(), String> {
        Ok(())
    }

    fn emit_quit_requested(&self, _payload: Value) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecyclePhase {
    Handshake,
    Open,
    Terminated { reason: &'static str, seq: u64 },
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitPhase {
    Outstanding,
    Shown,
    Settled,
}

#[derive(Debug, Clone)]
pub struct QuitRecord {
    pub request_id: u64,
    pub phase: QuitPhase,
    pub expires_at: Instant,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QueuedEngineEvent {
    pub epoch: u64,
    pub seq: u64,
    pub method: String,
    pub params: Value,
}

struct PendingRpc {
    method: String,
    params: Value,
    thread_id: Option<String>,
    reply_tx: mpsc::SyncSender<Result<Value, String>>,
}

/// Bounded pre-id notification buffer entry per pending `turn/start` (`Erratum 2 §6`).
/// Keyed by that start's JSON-RPC request `id`; holds at most one `turn_id` and its flags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreIdTurnBufferEntry {
    pub thread_id: String,
    pub turn_id: Option<String>,
    pub started: bool,
    pub completed: bool,
}

pub struct ClientOwner {
    pub phase: LifecyclePhase,
    pub epoch: u64,
    pub next_seq: u64,
    pub fifo: VecDeque<QueuedEngineEvent>,
    pending: HashMap<u64, PendingRpc>,
    pub late_reply_count: u64,
    pub discarded_notification_count: u64,
    pub emitted_event_count: u64,
    drop_limiter: DropRateLimiter,
    // AM2 §6.1 / L9 / Erratum 2 §6 close guard (counts only turns admitted on this connection)
    pub pending_starts: HashMap<String, usize>,
    pub pending_starts_total: usize,
    pub in_flight_turn_ids: HashMap<String, String>,
    pub admitted_turn_ids: HashSet<String>,
    pub pre_id_buffers: HashMap<u64, PreIdTurnBufferEntry>,
    // AM2 §6.1 / L10 quit request & fallback mark
    pub quit_record: Option<QuitRecord>,
    pub quit_fallback_set_at: Option<Instant>,
}

impl ClientOwner {
    pub fn new(epoch: u64) -> Self {
        Self {
            phase: LifecyclePhase::Handshake,
            epoch,
            next_seq: 1,
            fifo: VecDeque::new(),
            pending: HashMap::new(),
            late_reply_count: 0,
            discarded_notification_count: 0,
            emitted_event_count: 0,
            drop_limiter: DropRateLimiter::default(),
            pending_starts: HashMap::new(),
            pending_starts_total: 0,
            in_flight_turn_ids: HashMap::new(),
            admitted_turn_ids: HashSet::new(),
            pre_id_buffers: HashMap::new(),
            quit_record: None,
            quit_fallback_set_at: None,
        }
    }

    pub fn guard_count(&self) -> usize {
        self.pending_starts_total + self.in_flight_turn_ids.len()
    }

    pub fn register_pending_turn_start(&mut self, req_id: u64, thread_id: &str) {
        *self.pending_starts.entry(thread_id.to_string()).or_insert(0) += 1;
        self.pending_starts_total += 1;
        self.pre_id_buffers.insert(
            req_id,
            PreIdTurnBufferEntry {
                thread_id: thread_id.to_string(),
                turn_id: None,
                started: false,
                completed: false,
            },
        );
    }

    fn fail_pending_and_reset_guard(&mut self) {
        let pending = std::mem::take(&mut self.pending);
        for (_, entry) in pending {
            let _ = entry
                .reply_tx
                .send(Err("engine socket closed before response".to_string()));
        }
        self.pending_starts.clear();
        self.pending_starts_total = 0;
        self.in_flight_turn_ids.clear();
        self.admitted_turn_ids.clear();
        self.pre_id_buffers.clear();
        self.quit_record = None;
        self.quit_fallback_set_at = None;
    }

    /// Enqueue a validated §3.2 forwardable notification (`Handshake` or `Open`, `L2`/`L4`).
    /// Returns `Ok(true)` if `Open -> Terminated(overflow)` occurred, `Err` if `Handshake` overflowed.
    pub fn enqueue_forwardable(&mut self, method: String, params: Value) -> Result<bool, String> {
        match self.phase {
            LifecyclePhase::Handshake => {
                if self.fifo.len() >= FORWARD_QUEUE_CAPACITY {
                    self.fifo.clear();
                    self.fail_pending_and_reset_guard();
                    self.phase = LifecyclePhase::Closed;
                    return Err("overflow: handshake notification queue full".to_string());
                }
                let seq = self.next_seq;
                self.next_seq += 1;
                self.fifo.push_back(QueuedEngineEvent {
                    epoch: self.epoch,
                    seq,
                    method,
                    params,
                });
                Ok(false)
            }
            LifecyclePhase::Open => {
                let seq = self.next_seq;
                self.next_seq += 1;
                if self.fifo.len() >= FORWARD_QUEUE_CAPACITY {
                    // Consumed seq leaves a visible gap before the terminal event (L4).
                    self.enter_terminated("overflow");
                    return Ok(true);
                }
                self.fifo.push_back(QueuedEngineEvent {
                    epoch: self.epoch,
                    seq,
                    method,
                    params,
                });
                Ok(false)
            }
            LifecyclePhase::Terminated { .. } | LifecyclePhase::Closed => Ok(false),
        }
    }

    pub fn record_drop_and_maybe_enqueue(&mut self, reason: &str, now: Instant) -> Result<bool, String> {
        if let Some((r, count)) = self.drop_limiter.record_drop(reason, now) {
            return self.enqueue_forwardable(
                "madc/events-dropped".to_string(),
                json!({ "count": count, "reason": r }),
            );
        }
        Ok(false)
    }

    pub fn flush_due_drops(&mut self, now: Instant) -> Result<bool, String> {
        let due = self.drop_limiter.flush_due(now);
        for (r, count) in due {
            if self.enqueue_forwardable(
                "madc/events-dropped".to_string(),
                json!({ "count": count, "reason": r }),
            )? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn enter_terminated(&mut self, reason: &'static str) -> bool {
        if !matches!(self.phase, LifecyclePhase::Open) {
            return false;
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        self.phase = LifecyclePhase::Terminated { reason, seq };
        self.fail_pending_and_reset_guard();
        true
    }

    /// Execute one drain step INSIDE the owner lock (`L1`, `L3`, `L4`, `L5`).
    /// Returns `Some(true)` if work remains, `Some(false)` if idle-wait in Open, `None` if Closed.
    pub fn drain_step(&mut self, sink: &dyn EventSink) -> Option<bool> {
        match self.phase {
            LifecyclePhase::Handshake => Some(false),
            LifecyclePhase::Open => {
                if let Some(ev) = self.fifo.pop_front() {
                    let payload = json!({
                        "epoch": ev.epoch,
                        "seq": ev.seq,
                        "method": ev.method,
                        "params": ev.params,
                    });
                    let _ = sink.emit_engine_event(payload);
                    self.emitted_event_count += 1;
                    Some(!self.fifo.is_empty())
                } else {
                    Some(false)
                }
            }
            LifecyclePhase::Terminated { reason, seq } => {
                if let Some(ev) = self.fifo.pop_front() {
                    let payload = json!({
                        "epoch": ev.epoch,
                        "seq": ev.seq,
                        "method": ev.method,
                        "params": ev.params,
                    });
                    let _ = sink.emit_engine_event(payload);
                    self.emitted_event_count += 1;
                    Some(true)
                } else {
                    // Emit reserved terminal BEFORE setting Closed so no emit starts in Closed (L3, L5).
                    let payload = json!({
                        "epoch": self.epoch,
                        "seq": seq,
                        "method": "madc/transport-closed",
                        "params": { "reason": reason },
                    });
                    let _ = sink.emit_engine_event(payload);
                    self.emitted_event_count += 1;
                    self.phase = LifecyclePhase::Closed;
                    None
                }
            }
            LifecyclePhase::Closed => None,
        }
    }

    /// Transition from `Handshake`, `Open`, or `Terminated` into `Closed` (`L2`, `L3`, `L4`, `L5`, `L6`).
    /// Emits INSIDE this lock iff the epoch was published (`Open` or `Terminated`). Returns true if published.
    pub fn close_to_closed(&mut self, desktop_reason: &'static str, sink: &dyn EventSink) -> bool {
        match self.phase {
            LifecyclePhase::Handshake => {
                self.fifo.clear();
                self.fail_pending_and_reset_guard();
                self.phase = LifecyclePhase::Closed;
                false
            }
            LifecyclePhase::Open => {
                // Discard remaining ordinary frames; they keep their seq so UI sees a gap (L4).
                self.fifo.clear();
                let seq = self.next_seq;
                self.next_seq += 1;
                self.fail_pending_and_reset_guard();
                let payload = json!({
                    "epoch": self.epoch,
                    "seq": seq,
                    "method": "madc/transport-closed",
                    "params": { "reason": desktop_reason },
                });
                let _ = sink.emit_engine_event(payload);
                self.emitted_event_count += 1;
                self.phase = LifecyclePhase::Closed;
                true
            }
            LifecyclePhase::Terminated { reason, seq } => {
                // Desktop close mid-drain discards remaining ordinary frames and emits reserved terminal (L3, L4).
                self.fifo.clear();
                self.fail_pending_and_reset_guard();
                let payload = json!({
                    "epoch": self.epoch,
                    "seq": seq,
                    "method": "madc/transport-closed",
                    "params": { "reason": reason },
                });
                let _ = sink.emit_engine_event(payload);
                self.emitted_event_count += 1;
                self.phase = LifecyclePhase::Closed;
                true
            }
            LifecyclePhase::Closed => false,
        }
    }

    /// Track `turn/started` or `turn/completed` notifications in close guard (`L9`, `Erratum 2 §6`).
    /// Returns `Err` (F2 `invalid-frame`) if an associated pending-start entry already holds a
    /// different `turn.id` (overflow rule, `Erratum 2 §6` item 4).
    pub fn observe_turn_notification(
        &mut self,
        method: &str,
        params: &Value,
    ) -> Result<(), String> {
        if !matches!(self.phase, LifecyclePhase::Open) {
            return Ok(());
        }
        let Some(turn) = params.get("turn").and_then(|v| v.as_object()) else {
            return Ok(());
        };
        let Some(turn_id) = turn.get("id").and_then(|v| v.as_str()) else {
            return Ok(());
        };
        let Some(thread_id) = turn.get("threadId").and_then(|v| v.as_str()) else {
            return Ok(());
        };
        match method {
            "turn/started" => {
                if self.in_flight_turn_ids.contains_key(turn_id)
                    || self.admitted_turn_ids.contains(turn_id)
                {
                    return Ok(());
                }
                if self.pending_starts.get(thread_id).copied().unwrap_or(0) == 1 {
                    if let Some(entry) = self
                        .pre_id_buffers
                        .values_mut()
                        .find(|e| e.thread_id == thread_id)
                    {
                        match entry.turn_id.as_deref() {
                            None => {
                                entry.turn_id = Some(turn_id.to_string());
                                entry.started = true;
                            }
                            Some(existing) if existing == turn_id => {
                                entry.started = true;
                            }
                            Some(existing) => {
                                return Err(format!(
                                    "invalid-frame: pre-id buffer overflow for thread {thread_id}: already holds {existing}, got {turn_id}"
                                ));
                            }
                        }
                    }
                }
                Ok(())
            }
            "turn/completed" => {
                if self.in_flight_turn_ids.remove(turn_id).is_some() {
                    return Ok(());
                }
                if self.admitted_turn_ids.contains(turn_id) {
                    return Ok(());
                }
                if self.pending_starts.get(thread_id).copied().unwrap_or(0) == 1 {
                    if let Some(entry) = self
                        .pre_id_buffers
                        .values_mut()
                        .find(|e| e.thread_id == thread_id)
                    {
                        match entry.turn_id.as_deref() {
                            None => {
                                entry.turn_id = Some(turn_id.to_string());
                                entry.completed = true;
                            }
                            Some(existing) if existing == turn_id => {
                                entry.completed = true;
                            }
                            Some(existing) => {
                                return Err(format!(
                                    "invalid-frame: pre-id buffer overflow for thread {thread_id}: already holds {existing}, got {turn_id}"
                                ));
                            }
                        }
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Complete admitting or rejecting a `turn/start` RPC response inside the owner (`L9`, `Erratum 2 §6`).
    /// Removes the entry keyed by `req_id` and returns `Err` (F2 `invalid-frame`) if `admitted_turn_id`
    /// is already admitted or held by another pending start's buffer entry.
    pub fn finish_pending_turn_start(
        &mut self,
        req_id: u64,
        thread_id: &str,
        admitted_turn_id: Option<&str>,
    ) -> Result<(), String> {
        if let Some(cnt) = self.pending_starts.get_mut(thread_id) {
            *cnt = cnt.saturating_sub(1);
            if *cnt == 0 {
                self.pending_starts.remove(thread_id);
            }
            self.pending_starts_total = self.pending_starts_total.saturating_sub(1);
        }
        let buffered = self.pre_id_buffers.remove(&req_id);
        if let Some(tid) = admitted_turn_id {
            let held_by_other = self
                .pre_id_buffers
                .values()
                .any(|other| other.turn_id.as_deref() == Some(tid));
            if self.in_flight_turn_ids.contains_key(tid)
                || self.admitted_turn_ids.contains(tid)
                || held_by_other
            {
                return Err(format!("invalid-frame: duplicate turn/start turn id {tid}"));
            }
            self.admitted_turn_ids.insert(tid.to_string());
            self.in_flight_turn_ids
                .insert(tid.to_string(), thread_id.to_string());
            if let Some(entry) = buffered {
                if entry.turn_id.as_deref() == Some(tid) && entry.completed {
                    self.in_flight_turn_ids.remove(tid);
                }
            }
        }
        Ok(())
    }

    fn expire_outstanding_if_due(&mut self, now: Instant) {
        if let Some(ref mut rec) = self.quit_record {
            if rec.phase == QuitPhase::Outstanding && now >= rec.expires_at {
                rec.phase = QuitPhase::Settled;
                self.quit_fallback_set_at = Some(rec.expires_at);
            }
        }
    }

    /// Close/exit guard + quit lifecycle decision inside the owner (`L1`, `L9`, `L10`, `L13`).
    pub fn evaluate_close_request_at(
        &mut self,
        exit_started_flag: bool,
        sink: &dyn EventSink,
        now: Instant,
    ) -> CloseDecision {
        // Check exit_started FIRST before guard (T-L13 invariant).
        if exit_started_flag {
            return CloseDecision::Coalesce;
        }
        if !matches!(self.phase, LifecyclePhase::Open) {
            return CloseDecision::AllowExit;
        }
        self.expire_outstanding_if_due(now);
        let fallback_live = self
            .quit_fallback_set_at
            .is_some_and(|t| now.saturating_duration_since(t) < QUIT_FALLBACK_TTL);
        if self.guard_count() == 0 || fallback_live {
            self.close_to_closed("exit", sink);
            return CloseDecision::AllowExit;
        }
        match self.quit_record {
            Some(ref rec) if rec.phase == QuitPhase::Outstanding => {
                CloseDecision::PreventAlreadyPending
            }
            Some(ref rec) if rec.phase == QuitPhase::Shown => {
                let req_id = rec.request_id;
                let payload = json!({ "epoch": self.epoch, "requestId": req_id });
                if sink.emit_quit_requested(payload).is_err() {
                    if let Some(ref mut r) = self.quit_record {
                        r.phase = QuitPhase::Settled;
                    }
                    self.quit_fallback_set_at = Some(now);
                }
                CloseDecision::PreventQuitRequested {
                    epoch: self.epoch,
                    request_id: req_id,
                }
            }
            _ => {
                let req_id = NEXT_QUIT_REQUEST_ID.fetch_add(1, Ordering::Relaxed);
                self.quit_record = Some(QuitRecord {
                    request_id: req_id,
                    phase: QuitPhase::Outstanding,
                    expires_at: now + QUIT_SHOWN_ACK_BOUND,
                });
                let payload = json!({ "epoch": self.epoch, "requestId": req_id });
                if sink.emit_quit_requested(payload).is_err() {
                    if let Some(ref mut r) = self.quit_record {
                        r.phase = QuitPhase::Settled;
                    }
                    self.quit_fallback_set_at = Some(now);
                }
                CloseDecision::PreventQuitRequested {
                    epoch: self.epoch,
                    request_id: req_id,
                }
            }
        }
    }

    pub fn quit_dialog_shown_at(&mut self, epoch: u64, request_id: u64, now: Instant) -> bool {
        if !matches!(self.phase, LifecyclePhase::Open) || self.epoch != epoch {
            return false;
        }
        self.expire_outstanding_if_due(now);
        match self.quit_record {
            Some(ref mut rec) if rec.request_id == request_id && rec.phase == QuitPhase::Outstanding => {
                rec.phase = QuitPhase::Shown;
                true
            }
            Some(ref rec) if rec.request_id == request_id && rec.phase == QuitPhase::Shown => true,
            _ => false,
        }
    }

    pub fn ack_quit_at(&mut self, epoch: u64, request_id: u64, now: Instant) -> bool {
        if !matches!(self.phase, LifecyclePhase::Open) || self.epoch != epoch {
            return false;
        }
        self.expire_outstanding_if_due(now);
        match self.quit_record {
            Some(ref mut rec)
                if rec.request_id == request_id
                    && matches!(rec.phase, QuitPhase::Outstanding | QuitPhase::Shown) =>
            {
                rec.phase = QuitPhase::Settled;
                true
            }
            _ => false,
        }
    }

    pub fn confirm_quit_at(
        &mut self,
        epoch: u64,
        request_id: u64,
        sink: &dyn EventSink,
        now: Instant,
    ) -> bool {
        if !matches!(self.phase, LifecyclePhase::Open) || self.epoch != epoch {
            return false;
        }
        self.expire_outstanding_if_due(now);
        let ok = matches!(
            self.quit_record,
            Some(ref rec)
                if rec.request_id == request_id
                    && matches!(rec.phase, QuitPhase::Outstanding | QuitPhase::Shown)
        );
        if !ok {
            return false;
        }
        if let Some(ref mut rec) = self.quit_record {
            rec.phase = QuitPhase::Settled;
        }
        self.close_to_closed("exit", sink);
        true
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QuitCommandResult {
    pub accepted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseDecision {
    AllowExit,
    PreventQuitRequested { epoch: u64, request_id: u64 },
    PreventAlreadyPending,
    Coalesce,
}

pub type StopWorkerSpawner = Arc<
    dyn Fn(Box<dyn FnOnce() + Send + 'static>) -> std::io::Result<thread::JoinHandle<()>>
        + Send
        + Sync,
>;

#[cfg(unix)]
pub type PollFn = Arc<
    dyn Fn(&mut [libc::pollfd], libc::c_int) -> std::io::Result<libc::c_int> + Send + Sync,
>;

#[derive(Clone, Default)]
pub struct TestStopHooks {
    pub delay_l7: Option<Duration>,
    pub now_fn: Option<Arc<dyn Fn() -> Instant + Send + Sync>>,
    pub on_poll_iter: Option<Arc<dyn Fn() + Send + Sync>>,
    pub on_grace_poll_or_sleep: Option<Arc<dyn Fn() + Send + Sync>>,
    pub spawner: Option<StopWorkerSpawner>,
    pub on_l7_thread: Option<Arc<dyn Fn(thread::ThreadId) + Send + Sync>>,
    pub on_fallback_thread: Option<Arc<dyn Fn(thread::ThreadId) + Send + Sync>>,
    pub on_inline_last_resort: Option<Arc<dyn Fn(thread::ThreadId) + Send + Sync>>,
    pub on_before_response_relock: Option<Arc<dyn Fn() + Send + Sync>>,
    #[cfg(unix)]
    pub stub_cancel_pipe_write: bool,
    #[cfg(unix)]
    pub stub_shutdown: bool,
    #[cfg(unix)]
    pub inject_cancel_pipe_write_err: Option<String>,
    #[cfg(unix)]
    pub inject_shutdown_err: Option<String>,
    #[cfg(unix)]
    pub fail_cancel_pipe_create: bool,
    #[cfg(unix)]
    pub on_cancel_pipe_write: Option<Arc<dyn Fn(Result<(), String>) + Send + Sync>>,
    #[cfg(unix)]
    pub on_shutdown: Option<Arc<dyn Fn(Result<(), String>) + Send + Sync>>,
    #[cfg(unix)]
    pub on_before_poll: Option<Arc<dyn Fn() + Send + Sync>>,
    #[cfg(unix)]
    pub poll_seam: Option<PollFn>,
}

/// Create a Unix cancel pipe (`Erratum 1 §3.2`): both ends `FD_CLOEXEC`, write end `O_NONBLOCK`.
#[cfg(unix)]
fn create_cancel_pipe() -> std::io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0 as libc::c_int; 2];
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // Wrap immediately in OwnedFd so any fcntl failure closes both fds without leaking.
    let read_fd = unsafe { OwnedFd::from_raw_fd(fds[0]) };
    let write_fd = unsafe { OwnedFd::from_raw_fd(fds[1]) };

    for fd in [read_fd.as_raw_fd(), write_fd.as_raw_fd()] {
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
        if flags < 0 {
            return Err(std::io::Error::last_os_error());
        }
        if unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    let wflags = unsafe { libc::fcntl(write_fd.as_raw_fd(), libc::F_GETFL) };
    if wflags < 0 {
        return Err(std::io::Error::last_os_error());
    }
    if unsafe { libc::fcntl(write_fd.as_raw_fd(), libc::F_SETFL, wflags | libc::O_NONBLOCK) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok((read_fd, write_fd))
}

/// Non-blocking 1-byte write to the cancel pipe (`Erratum 1 §3.4 (a)`).
/// Retries `EINTR`; treats `EAGAIN`/`EWOULDBLOCK` as success; ignores `EPIPE`.
#[cfg(unix)]
fn write_cancel_pipe(fd: RawFd) -> std::io::Result<()> {
    let byte: [u8; 1] = [1];
    loop {
        let rc = unsafe { libc::write(fd, byte.as_ptr() as *const libc::c_void, 1) };
        if rc > 0 {
            return Ok(());
        }
        if rc == 0 {
            continue;
        }
        let err = std::io::Error::last_os_error();
        if err.kind() == ErrorKind::Interrupted {
            continue;
        }
        if err.kind() == ErrorKind::WouldBlock {
            return Ok(());
        }
        if err.raw_os_error() == Some(libc::EPIPE) {
            return Ok(());
        }
        return Err(err);
    }
}

/// `Read` adapter sitting beneath `BufReader` and `read_bounded_line` (`Erratum 1 §3.3`).
/// Runs `poll([socket_fd POLLIN, cancel_read_fd POLLIN], timeout = -1)` before every underlying
/// blocking `read()` syscall. Never sets `O_NONBLOCK` or `SO_RCVTIMEO` on the socket.
#[cfg(unix)]
struct PollCancelReader {
    stream: UnixStream,
    initial_buf: Vec<u8>,
    initial_pos: usize,
    cancel_read: OwnedFd,
    cancelled: bool,
    cancel_fd_error: bool,
    on_before_poll: Option<Arc<dyn Fn() + Send + Sync>>,
    poll_fn: Option<PollFn>,
}

#[cfg(unix)]
impl PollCancelReader {
    fn new(
        stream: UnixStream,
        initial_buf: Vec<u8>,
        cancel_read: OwnedFd,
        on_before_poll: Option<Arc<dyn Fn() + Send + Sync>>,
        poll_fn: Option<PollFn>,
    ) -> Self {
        Self {
            stream,
            initial_buf,
            initial_pos: 0,
            cancel_read,
            cancelled: false,
            cancel_fd_error: false,
            on_before_poll,
            poll_fn,
        }
    }

    fn was_cancelled(&self) -> bool {
        self.cancelled
    }

    fn had_cancel_fd_error(&self) -> bool {
        self.cancel_fd_error
    }

    fn shutdown_socket(&self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

#[cfg(unix)]
impl Read for PollCancelReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.initial_pos < self.initial_buf.len() {
            let avail = &self.initial_buf[self.initial_pos..];
            let n = avail.len().min(buf.len());
            buf[..n].copy_from_slice(&avail[..n]);
            self.initial_pos += n;
            if self.initial_pos == self.initial_buf.len() {
                self.initial_buf.clear();
                self.initial_buf.shrink_to_fit();
                self.initial_pos = 0;
            }
            return Ok(n);
        }
        loop {
            if let Some(ref cb) = self.on_before_poll {
                cb();
            }
            let mut pfds = [
                libc::pollfd {
                    fd: self.stream.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: self.cancel_read.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            // Erratum 1 §3.3 item 1: timeout is ALWAYS -1 (infinite wait). No other value allowed.
            let rc = if let Some(ref poll_f) = self.poll_fn {
                poll_f(&mut pfds, -1)
            } else {
                let r = unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, -1) };
                if r < 0 {
                    Err(std::io::Error::last_os_error())
                } else {
                    Ok(r)
                }
            };
            match rc {
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
                Ok(0) => continue,
                Ok(_) => {}
            }
            // Erratum 1 §3.3 item 3: cancel fd checked FIRST.
            // Note: on macOS/BSD (Darwin XNU), closing the pipe write end with 0 bytes written
            // reports `POLLIN | POLLHUP` (unlike Linux which reports `POLLHUP` only). When both
            // `POLLIN` and `POLLHUP` are set, query `FIONREAD` (non-blocking peek, never reads or
            // drains the pipe) so 0-byte EOF is classified as `POLLHUP` (T-L7e-6/7) while >=1 byte
            // written is classified as `POLLIN` cancel (§3.5).
            let c_rev = pfds[1].revents;
            if (c_rev & libc::POLLIN) != 0 {
                let is_pure_hup_eof = if (c_rev & libc::POLLHUP) != 0 {
                    let mut avail: libc::c_int = 0;
                    let ok = unsafe {
                        libc::ioctl(self.cancel_read.as_raw_fd(), libc::FIONREAD, &mut avail)
                    } == 0;
                    ok && avail == 0
                } else {
                    false
                };
                if !is_pure_hup_eof {
                    self.cancelled = true;
                    return Err(std::io::Error::new(
                        ErrorKind::Other,
                        "madc-reader-cancelled",
                    ));
                }
            }
            if (c_rev & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL)) != 0 {
                self.cancel_fd_error = true;
                return Err(std::io::Error::new(
                    ErrorKind::BrokenPipe,
                    "madc-cancel-fd-error",
                ));
            }
            // Erratum 1 §3.3 item 4: socket reports any event -> perform blocking read() on socket.
            if pfds[0].revents != 0 {
                return self.stream.read(buf);
            }
        }
    }
}

#[cfg(unix)]
struct StopInFlight {
    done: Arc<(Mutex<bool>, Condvar)>,
    shared_child: Option<SharedChild>,
    hooks: Option<Arc<TestStopHooks>>,
}

#[cfg(unix)]
pub(crate) struct StopState {
    /// Cancel-pipe write end: lives as long as the client (`Erratum 1 §3.2, §3.6`), closed only
    /// when `StopState` drops after `Closed`.
    cancel_write: Option<Arc<OwnedFd>>,
    cancel_stream: Option<UnixStream>,
    spawned: Option<SpawnedServe>,
    in_flight: Option<Arc<StopInFlight>>,
    #[allow(dead_code)]
    reader_done: Arc<AtomicBool>,
    hooks: Option<Arc<TestStopHooks>>,
}

/// Start (or join) bounded L7 stop work and wait up to `deadline`, issuing a single lock-guarded
/// `Child::kill()` on expiry (`Erratum 2 §3.2–§3.4`). Used by waiting callers (`RunEvent::Exit`,
/// `disconnect_engine`, R4 cleanup, `Drop`).
#[cfg(unix)]
pub(crate) fn stop_child(stop_arc: &Arc<Mutex<StopState>>, deadline: Instant) {
    stop_child_inner(stop_arc, deadline, true);
}

/// Hand off L7 stop work to the stop thread (worker -> fallback thread -> non-blocking inline last
/// resort) and return promptly without blocking the Tauri event loop (`Erratum 2 §3.2, §3.4`).
#[cfg(unix)]
pub(crate) fn stop_child_async(stop_arc: &Arc<Mutex<StopState>>, deadline: Instant) {
    stop_child_inner(stop_arc, deadline, false);
}

#[cfg(unix)]
fn stop_child_inner(
    stop_arc: &Arc<Mutex<StopState>>,
    deadline: Instant,
    wait_for_done: bool,
) {
    let existing_or_start = {
        let mut g = match stop_arc.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(existing) = g.in_flight.clone() {
            Err(existing)
        } else {
            // Clone Arc<OwnedFd> so StopState retains ownership for the client's lifetime
            // (Erratum 1 §3.2, §3.6) while the stop path issues the non-blocking cancel-pipe write.
            let cancel_write = g.cancel_write.clone();
            let cancel_stream = g.cancel_stream.take();
            let spawned = g.spawned.take();
            let shared_child = spawned.as_ref().map(|s| s.child.clone());
            let done = Arc::new((Mutex::new(false), Condvar::new()));
            let hooks = g.hooks.clone();
            let record = Arc::new(StopInFlight {
                done: Arc::clone(&done),
                shared_child,
                hooks: hooks.clone(),
            });
            g.in_flight = Some(Arc::clone(&record));
            Ok((record, cancel_write, cancel_stream, spawned, done, hooks))
        }
    };
    // `stop_state` guard is dropped before thread spawn or inline last resort.

    let in_flight = match existing_or_start {
        Err(existing) => existing,
        Ok((record, cancel_write, cancel_stream, spawned, done, hooks)) => {
            type L7Payload = (Option<Arc<OwnedFd>>, Option<UnixStream>, Option<SpawnedServe>);
            let work_slot: Arc<Mutex<Option<L7Payload>>> =
                Arc::new(Mutex::new(Some((cancel_write, cancel_stream, spawned))));

            // Tier 1: dedicated worker thread (`Erratum 2 §3.4` item 1).
            let slot_for_worker = Arc::clone(&work_slot);
            let done_for_worker = Arc::clone(&done);
            let hooks_for_worker = hooks.clone();
            let worker_fn: Box<dyn FnOnce() + Send + 'static> = Box::new(move || {
                let work = slot_for_worker
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .take();
                if let Some((cw, cs, s)) = work {
                    run_l7_work(
                        cw,
                        cs,
                        s,
                        deadline,
                        &done_for_worker,
                        hooks_for_worker.as_deref(),
                    );
                }
            });

            let spawn_res = if let Some(spawner) = hooks.as_ref().and_then(|h| h.spawner.as_ref()) {
                spawner(worker_fn)
            } else {
                thread::Builder::new()
                    .name("madc-l7-stop".to_string())
                    .spawn(worker_fn)
            };

            match spawn_res {
                Ok(_jh) => record,
                Err(_) => {
                    // Tier 2: dedicated fallback thread running the same L7 + deadline (`Erratum 2 §3.4` item 2).
                    let slot_for_fb = Arc::clone(&work_slot);
                    let done_for_fb = Arc::clone(&done);
                    let hooks_for_fb = hooks.clone();
                    let fallback_fn: Box<dyn FnOnce() + Send + 'static> = Box::new(move || {
                        if let Some(cb) = hooks_for_fb
                            .as_ref()
                            .and_then(|h| h.on_fallback_thread.as_ref())
                        {
                            cb(thread::current().id());
                        }
                        let work = slot_for_fb
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .take();
                        if let Some((cw, cs, s)) = work {
                            run_l7_work(
                                cw,
                                cs,
                                s,
                                deadline,
                                &done_for_fb,
                                hooks_for_fb.as_deref(),
                            );
                        }
                    });

                    let fb_res =
                        if let Some(spawner) = hooks.as_ref().and_then(|h| h.spawner.as_ref()) {
                            spawner(fallback_fn)
                        } else {
                            thread::Builder::new()
                                .name("madc-l7-stop-fallback".to_string())
                                .spawn(fallback_fn)
                        };

                    match fb_res {
                        Ok(_jh) => record,
                        Err(_) => {
                            // Tier 3: non-blocking inline last resort (`Erratum 2 §3.4` item 3).
                            // Never holds `owner` or `stop_state`; runs (a) cancel-pipe write +
                            // (b) shutdown(Shutdown::Both) + (c') immediate lock-guarded kill()
                            // with NO stdin-EOF grace, NO try_wait poll loop, NO blocking reap.
                            if let Some(cb) = hooks
                                .as_ref()
                                .and_then(|h| h.on_inline_last_resort.as_ref())
                            {
                                cb(thread::current().id());
                            }
                            let work = work_slot.lock().unwrap_or_else(|p| p.into_inner()).take();
                            if let Some((cw, cs, s)) = work {
                                run_l7_last_resort_inline(cw, cs, s, &done, hooks.as_deref());
                            } else {
                                let (lk, cv) = &*done;
                                let mut d = lk.lock().unwrap_or_else(|p| p.into_inner());
                                *d = true;
                                cv.notify_all();
                            }
                            return;
                        }
                    }
                }
            }
        }
    };

    if !wait_for_done {
        return;
    }

    let now = || {
        in_flight
            .hooks
            .as_ref()
            .and_then(|h| h.now_fn.as_ref())
            .map(|f| f())
            .unwrap_or_else(Instant::now)
    };
    let uses_fake_clock = in_flight
        .hooks
        .as_ref()
        .and_then(|h| h.now_fn.as_ref())
        .is_some();

    let (lk, cv) = &*in_flight.done;
    let mut finished = match lk.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    while !*finished {
        let rem = deadline.saturating_duration_since(now());
        if rem.is_zero() {
            if let Some(ref shared_child) = in_flight.shared_child {
                shared_child.kill_once();
                let _ = shared_child.reap_bounded(Duration::from_millis(100));
            }
            return;
        }
        let wait_slice = if uses_fake_clock {
            rem.min(Duration::from_millis(10))
        } else {
            rem
        };
        let (next, _) = match cv.wait_timeout(finished, wait_slice) {
            Ok(v) => v,
            Err(p) => p.into_inner(),
        };
        finished = next;
    }
}

/// Issue Unix L7 wake steps (a) cancel-pipe write and (b) `shutdown(Shutdown::Both)` independently.
/// Failure of one is logged and skips neither the other nor step (c)/(c') (`Erratum 1 §3.4`).
#[cfg(unix)]
fn run_l7_wake(
    cancel_write: Option<Arc<OwnedFd>>,
    cancel_stream: Option<UnixStream>,
    hooks: Option<&TestStopHooks>,
) {
    if let Some(write_fd) = cancel_write {
        let stubbed = hooks.is_some_and(|h| h.stub_cancel_pipe_write);
        if !stubbed {
            let res = if let Some(msg) = hooks.and_then(|h| h.inject_cancel_pipe_write_err.as_ref())
            {
                Err(std::io::Error::new(ErrorKind::Other, msg.clone()))
            } else {
                write_cancel_pipe(write_fd.as_raw_fd())
            };
            if let Err(ref e) = res {
                eprintln!("madc-desktop: L7 cancel-pipe write failed: {e}");
            }
            if let Some(cb) = hooks.and_then(|h| h.on_cancel_pipe_write.as_ref()) {
                cb(res.map_err(|e| e.to_string()));
            }
        }
        drop(write_fd);
    }
    if let Some(stream) = cancel_stream {
        let stubbed = hooks.is_some_and(|h| h.stub_shutdown);
        if !stubbed {
            let res = if let Some(msg) = hooks.and_then(|h| h.inject_shutdown_err.as_ref()) {
                Err(std::io::Error::new(ErrorKind::Other, msg.clone()))
            } else {
                stream.shutdown(Shutdown::Both)
            };
            if let Err(ref e) = res {
                eprintln!("madc-desktop: L7 cancel socket shutdown failed: {e}");
            }
            if let Some(cb) = hooks.and_then(|h| h.on_shutdown.as_ref()) {
                cb(res.map_err(|e| e.to_string()));
            }
        }
        drop(stream);
    }
}

#[cfg(unix)]
fn run_l7_work(
    cancel_write: Option<Arc<OwnedFd>>,
    cancel_stream: Option<UnixStream>,
    mut spawned: Option<SpawnedServe>,
    deadline: Instant,
    done: &(Mutex<bool>, Condvar),
    hooks: Option<&TestStopHooks>,
) {
    if let Some(h) = hooks {
        if let Some(cb) = &h.on_l7_thread {
            cb(thread::current().id());
        }
    }
    run_l7_wake(cancel_write, cancel_stream, hooks);
    if let Some(h) = hooks {
        if let Some(d) = h.delay_l7 {
            thread::sleep(d);
        }
    }
    if let Some(ref mut child) = spawned {
        let _ = child.stop_with_deadline_hooks(deadline, hooks);
    }
    let (lk, cv) = done;
    let mut g = lk.lock().unwrap_or_else(|p| p.into_inner());
    *g = true;
    cv.notify_all();
}

/// Non-blocking inline last resort (`Erratum 2 §3.4` item 3):
/// Runs (a) cancel-pipe write + (b) `shutdown(Shutdown::Both)` + (c') immediate lock-guarded
/// `kill()` (no stdin-EOF grace, no `try_wait` poll loop, no blocking reap), then marks stop done.
#[cfg(unix)]
fn run_l7_last_resort_inline(
    cancel_write: Option<Arc<OwnedFd>>,
    cancel_stream: Option<UnixStream>,
    spawned: Option<SpawnedServe>,
    done: &(Mutex<bool>, Condvar),
    hooks: Option<&TestStopHooks>,
) {
    run_l7_wake(cancel_write, cancel_stream, hooks);
    if let Some(mut child) = spawned {
        child.child.kill_once();
        drop(child.stdin.take());
        child.skip_drop_stop = true;
        drop(child);
    }
    let (lk, cv) = done;
    let mut g = lk.lock().unwrap_or_else(|p| p.into_inner());
    *g = true;
    cv.notify_all();
}

#[cfg(unix)]
struct HandshakeClient {
    reader: Option<BufReader<UnixStream>>,
    writer: Option<UnixStream>,
    next_id: u64,
    line_buf: Vec<u8>,
    owner: Arc<Mutex<ClientOwner>>,
    sink: Arc<dyn EventSink>,
    info: ConnectionInfo,
}

#[cfg(unix)]
impl Drop for HandshakeClient {
    fn drop(&mut self) {
        if let Ok(mut o) = self.owner.lock() {
            if matches!(o.phase, LifecyclePhase::Handshake) {
                o.close_to_closed("handshake-drop", &*self.sink);
            }
        }
    }
}

#[cfg(unix)]
struct SocketClientInner {
    owner: Arc<Mutex<ClientOwner>>,
    drain_cv: Arc<Condvar>,
    write_half: Mutex<Option<UnixStream>>,
    next_id: AtomicU64,
    stop_state: Arc<Mutex<StopState>>,
    sink: Arc<dyn EventSink>,
}

#[cfg(unix)]
impl Drop for SocketClientInner {
    fn drop(&mut self) {
        let already_stopping = self
            .stop_state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .in_flight
            .is_some();
        if already_stopping {
            if let Ok(mut o) = self.owner.try_lock() {
                o.close_to_closed("disconnect", &*self.sink);
            }
            self.drain_cv.notify_all();
            return;
        }
        if let Ok(mut o) = self.owner.lock() {
            o.close_to_closed("disconnect", &*self.sink);
        }
        self.drain_cv.notify_all();
        stop_child(&self.stop_state, Instant::now() + DISCONNECT_STOP_BOUND);
    }
}

#[cfg(unix)]
#[derive(Clone)]
pub struct SocketClient {
    inner: Arc<SocketClientInner>,
    pub info: ConnectionInfo,
}

#[cfg(unix)]
fn connect_unix_with_deadline_using<F>(
    socket_path: &str,
    deadline: Instant,
    connector: F,
) -> Result<UnixStream, String>
where
    F: FnOnce(&str) -> std::io::Result<UnixStream> + Send + 'static,
{
    let rem = deadline.saturating_duration_since(Instant::now());
    if rem.is_zero() {
        return Err(format!("connect({socket_path}) timed out before connect"));
    }
    let path_owned = socket_path.to_string();
    let (tx, rx) = mpsc::sync_channel::<std::io::Result<UnixStream>>(1);
    thread::spawn(move || {
        let res = connector(&path_owned);
        let _ = tx.send(res);
    });
    match rx.recv_timeout(rem) {
        Ok(Ok(stream)) => Ok(stream),
        Ok(Err(e)) => Err(format!("connect({socket_path}) failed: {e}")),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(format!("connect({socket_path}) timed out")),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            Err(format!("connect({socket_path}) thread exited unexpectedly"))
        }
    }
}

#[cfg(unix)]
impl HandshakeClient {
    fn handshake_request_with_deadline(
        &mut self,
        method: &str,
        params: Value,
        deadline: Instant,
    ) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = json!({
            "id": id,
            "method": method,
            "params": params
        });
        let mut line = serde_json::to_string(&payload)
            .map_err(|e| format!("failed to serialize request: {e}"))?;
        line.push('\n');

        let write_rem = deadline.saturating_duration_since(Instant::now());
        if write_rem.is_zero() {
            return Err(format!("RPC {method} timed out before write"));
        }
        let writer = self
            .writer
            .as_mut()
            .ok_or_else(|| "handshake writer unavailable".to_string())?;
        writer
            .set_write_timeout(Some(write_rem))
            .map_err(|e| format!("set_write_timeout failed: {e}"))?;
        writer
            .write_all(line.as_bytes())
            .map_err(|e| format!("socket write failed: {e}"))?;
        writer
            .flush()
            .map_err(|e| format!("socket flush failed: {e}"))?;

        loop {
            let read_rem = deadline.saturating_duration_since(Instant::now());
            if read_rem.is_zero() {
                return Err(format!("RPC {method} timed out waiting for reply"));
            }
            let reader = self
                .reader
                .as_mut()
                .ok_or_else(|| "handshake reader unavailable".to_string())?;
            reader
                .get_ref()
                .set_read_timeout(Some(read_rem))
                .map_err(|e| format!("set_read_timeout failed: {e}"))?;

            match read_bounded_line(reader, &mut self.line_buf) {
                BoundedLine::Line(resp_line) => {
                    if resp_line.trim().is_empty() {
                        continue;
                    }
                    match classify_incoming_frame(&resp_line) {
                        FrameClass::ResponseError { id: resp_id, error } => {
                            if resp_id != id {
                                if let Ok(mut o) = self.owner.lock() {
                                    o.late_reply_count += 1;
                                }
                                continue;
                            }
                            return Err(format!("engine RPC error: {error}"));
                        }
                        FrameClass::ResponseOk { id: resp_id, result } => {
                            if resp_id != id {
                                if let Ok(mut o) = self.owner.lock() {
                                    o.late_reply_count += 1;
                                }
                                continue;
                            }
                            return Ok(result);
                        }
                        FrameClass::Notification(verdict) => {
                            let mut o = self
                                .owner
                                .lock()
                                .map_err(|_| "owner lock poisoned".to_string())?;
                            match verdict {
                                NotificationVerdict::Forwardable { method: m, params: p } => {
                                    o.enqueue_forwardable(m, p)?;
                                }
                                NotificationVerdict::Discard => {
                                    o.discarded_notification_count += 1;
                                }
                                NotificationVerdict::UnknownNotification => {
                                    o.record_drop_and_maybe_enqueue(
                                        "unknown-notification",
                                        Instant::now(),
                                    )?;
                                }
                                NotificationVerdict::InvalidNotification { terminal } => {
                                    if terminal {
                                        return Err(
                                            "invalid-frame: malformed turn/completed notification"
                                                .to_string(),
                                        );
                                    }
                                    o.record_drop_and_maybe_enqueue(
                                        "invalid-notification",
                                        Instant::now(),
                                    )?;
                                }
                            }
                        }
                        FrameClass::InvalidFrame(msg) => return Err(msg),
                    }
                }
                BoundedLine::Eof => {
                    return Err("engine socket closed before response".to_string());
                }
                BoundedLine::Oversize => {
                    return Err("oversize-frame: line exceeded 8388608 bytes".to_string());
                }
                BoundedLine::InvalidUtf8 => {
                    return Err("invalid-frame: non-UTF-8 byte sequence".to_string());
                }
                BoundedLine::ReadError(_, msg) => {
                    return Err(format!("socket read failed: {msg}"));
                }
            }
        }
    }

    fn publish_open(
        mut self,
        spawned: Option<SpawnedServe>,
        hooks: Option<Arc<TestStopHooks>>,
    ) -> Result<SocketClient, String> {
        let reader_ref = self
            .reader
            .as_ref()
            .ok_or_else(|| "handshake reader missing".to_string())?;
        let writer_ref = self
            .writer
            .as_ref()
            .ok_or_else(|| "handshake writer missing".to_string())?;

        // AM2 §2.2 (iii): clear read timeout once before reader starts; never re-arm SO_RCVTIMEO.
        // Note: on macOS, if peer closed right after initialize, setsockopt returns EINVAL; reader immediately observes EOF.
        let _ = reader_ref.get_ref().set_read_timeout(None);
        let _ = writer_ref.set_write_timeout(Some(INTERACTIVE_RPC_TIMEOUT));
        let cancel_stream = reader_ref
            .get_ref()
            .try_clone()
            .map_err(|e| format!("socket clone for cancel handle failed: {e}"))?;

        // Erratum 1 §3.2: create Unix cancel pipe BEFORE entering Open; failure fails pre-Open.
        if hooks.as_ref().is_some_and(|h| h.fail_cancel_pipe_create) {
            return Err("failed to create reader cancel pipe: injected failure".to_string());
        }
        let (cancel_read, cancel_write) =
            create_cancel_pipe().map_err(|e| format!("failed to create reader cancel pipe: {e}"))?;

        let owner = Arc::clone(&self.owner);
        let sink = Arc::clone(&self.sink);
        let info = self.info.clone();
        let next_id = self.next_id;

        {
            let mut o = owner
                .lock()
                .map_err(|_| "owner lock poisoned".to_string())?;
            if !matches!(o.phase, LifecyclePhase::Handshake) {
                return Err("handshake already ended before Open".to_string());
            }
            o.phase = LifecyclePhase::Open;
        }

        // Phase is now Open, so HandshakeClient::drop is a no-op and owns no fds after take().
        let old_reader = self
            .reader
            .take()
            .ok_or_else(|| "handshake reader missing".to_string())?;
        let initial_buf = old_reader.buffer().to_vec();
        let read_stream = old_reader.into_inner();
        let writer = self
            .writer
            .take()
            .ok_or_else(|| "handshake writer missing".to_string())?;
        let line_buf = std::mem::take(&mut self.line_buf);

        let before_relock = hooks
            .as_ref()
            .and_then(|h| h.on_before_response_relock.clone());
        let on_before_poll = hooks.as_ref().and_then(|h| h.on_before_poll.clone());
        let poll_seam = hooks.as_ref().and_then(|h| h.poll_seam.clone());
        let reader = BufReader::new(PollCancelReader::new(
            read_stream,
            initial_buf,
            cancel_read,
            on_before_poll,
            poll_seam,
        ));

        let drain_cv = Arc::new(Condvar::new());
        let reader_done = Arc::new(AtomicBool::new(false));
        let stop_state = Arc::new(Mutex::new(StopState {
            cancel_write: Some(Arc::new(cancel_write)),
            cancel_stream: Some(cancel_stream),
            spawned,
            in_flight: None,
            reader_done: Arc::clone(&reader_done),
            hooks,
        }));

        let inner = Arc::new(SocketClientInner {
            owner: Arc::clone(&owner),
            drain_cv: Arc::clone(&drain_cv),
            write_half: Mutex::new(Some(writer)),
            next_id: AtomicU64::new(next_id),
            stop_state: Arc::clone(&stop_state),
            sink: Arc::clone(&sink),
        });

        // Spawn single emitter/drain thread (waits cleanly via Condvar on owner mutex).
        thread::Builder::new()
            .name("madc-drain".to_string())
            .spawn({
                let owner_d = Arc::clone(&owner);
                let cv_d = Arc::clone(&drain_cv);
                let sink_d = Arc::clone(&sink);
                move || {
                    drain_thread_loop(owner_d, cv_d, sink_d);
                }
            })
            .map_err(|e| format!("failed to spawn drain thread: {e}"))?;

        // Wake drain immediately if handshake staged any notifications (L2 / T-L2).
        drain_cv.notify_all();

        // Spawn dedicated reader thread (sole owner of read half and cancel pipe read end).
        thread::Builder::new()
            .name("madc-reader".to_string())
            .spawn({
                let owner_r = Arc::clone(&owner);
                let cv_r = Arc::clone(&drain_cv);
                let done_r = Arc::clone(&reader_done);
                move || {
                    reader_thread_loop(reader, line_buf, owner_r, cv_r, done_r, before_relock);
                }
            })
            .map_err(|e| format!("failed to spawn reader thread: {e}"))?;

        Ok(SocketClient { inner, info })
    }
}

#[cfg(unix)]
fn drain_thread_loop(
    owner: Arc<Mutex<ClientOwner>>,
    cv: Arc<Condvar>,
    sink: Arc<dyn EventSink>,
) {
    let mut guard = match owner.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    loop {
        match guard.drain_step(&*sink) {
            None => return,
            Some(true) => {
                // Release lock briefly between items so desktop close / reader can interleave (L5).
                drop(guard);
                thread::yield_now();
                guard = match owner.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
            }
            Some(false) => {
                guard = match cv.wait(guard) {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
            }
        }
    }
}

#[cfg(unix)]
fn reader_thread_loop(
    mut reader: BufReader<PollCancelReader>,
    mut line_buf: Vec<u8>,
    owner: Arc<Mutex<ClientOwner>>,
    cv: Arc<Condvar>,
    reader_done: Arc<AtomicBool>,
    before_response_relock: Option<Arc<dyn Fn() + Send + Sync>>,
) {
    let mut should_shutdown_socket = false;
    loop {
        let terminal_reason: Option<&'static str> = match read_bounded_line(&mut reader, &mut line_buf)
        {
            BoundedLine::Line(line) => {
                if line.trim().is_empty() {
                    let mut o = owner.lock().unwrap_or_else(|p| p.into_inner());
                    let _ = o.flush_due_drops(Instant::now());
                    cv.notify_all();
                    continue;
                }
                match classify_incoming_frame(&line) {
                    FrameClass::ResponseOk { id, result } => {
                        let entry_opt = {
                            let mut o = owner.lock().unwrap_or_else(|p| p.into_inner());
                            let _ = o.flush_due_drops(Instant::now());
                            if !matches!(o.phase, LifecyclePhase::Open) {
                                break;
                            }
                            let popped = o.pending.remove(&id);
                            if popped.is_none() {
                                o.late_reply_count += 1;
                                cv.notify_all();
                            }
                            popped
                        };
                        if let Some(entry) = entry_opt {
                            // Closed shape validation OUTSIDE owner lock (L1).
                            let valid = validate_rpc_result(&entry.method, &entry.params, &result);
                            if let Some(ref hook) = before_response_relock {
                                hook();
                            }
                            let mut o = owner.lock().unwrap_or_else(|p| p.into_inner());
                            // L-4: Re-check phase after relocking; if no longer Open, fail waiter
                            // with the exact L6 string and do not admit any turn or deliver success.
                            if !matches!(o.phase, LifecyclePhase::Open) {
                                let _ = entry.reply_tx.send(Err(
                                    "engine socket closed before response".to_string(),
                                ));
                                cv.notify_all();
                                break;
                            }
                            if !valid {
                                if let Some(ref tid) = entry.thread_id {
                                    if entry.method == "turn/start" {
                                        let _ = o.finish_pending_turn_start(id, tid, None);
                                    }
                                }
                                should_shutdown_socket = o.enter_terminated("invalid-frame");
                                let _ = entry.reply_tx.send(Err(format!(
                                    "invalid-frame: {} result failed closed shape check",
                                    entry.method
                                )));
                                cv.notify_all();
                                break;
                            }
                            if entry.method == "turn/start" {
                                if let Some(ref tid) = entry.thread_id {
                                    let turn_id = result["turn"]["id"].as_str();
                                    if let Err(dup_err) =
                                        o.finish_pending_turn_start(id, tid, turn_id)
                                    {
                                        // Erratum 2 §6: duplicate admitted or buffered turn.id -> F2 invalid-frame.
                                        should_shutdown_socket =
                                            o.enter_terminated("invalid-frame");
                                        let _ = entry.reply_tx.send(Err(dup_err));
                                        cv.notify_all();
                                        break;
                                    }
                                }
                            }
                            let _ = entry.reply_tx.send(Ok(result));
                            cv.notify_all();
                        }
                        None
                    }
                    FrameClass::ResponseError { id, error } => {
                        let mut o = owner.lock().unwrap_or_else(|p| p.into_inner());
                        let _ = o.flush_due_drops(Instant::now());
                        if !matches!(o.phase, LifecyclePhase::Open) {
                            break;
                        }
                        if let Some(entry) = o.pending.remove(&id) {
                            if entry.method == "turn/start" {
                                if let Some(ref tid) = entry.thread_id {
                                    let _ = o.finish_pending_turn_start(id, tid, None);
                                }
                            }
                            let _ = entry.reply_tx.send(Err(format!("engine RPC error: {error}")));
                        } else {
                            o.late_reply_count += 1;
                        }
                        cv.notify_all();
                        None
                    }
                    FrameClass::Notification(verdict) => {
                        let mut o = owner.lock().unwrap_or_else(|p| p.into_inner());
                        if matches!(o.flush_due_drops(Instant::now()), Ok(true)) {
                            should_shutdown_socket = true;
                            cv.notify_all();
                            break;
                        }
                        let mut overflowed = false;
                        let mut term: Option<&'static str> = None;
                        match verdict {
                            NotificationVerdict::Forwardable { method, params } => {
                                if method == "turn/started" || method == "turn/completed" {
                                    if o.observe_turn_notification(&method, &params).is_err() {
                                        // Erratum 2 §6 item 4: pre-id buffer overflow -> F2 invalid-frame.
                                        should_shutdown_socket =
                                            o.enter_terminated("invalid-frame");
                                        cv.notify_all();
                                        break;
                                    }
                                }
                                if matches!(o.enqueue_forwardable(method, params), Ok(true)) {
                                    overflowed = true;
                                }
                            }
                            NotificationVerdict::Discard => {
                                o.discarded_notification_count += 1;
                            }
                            NotificationVerdict::UnknownNotification => {
                                if matches!(
                                    o.record_drop_and_maybe_enqueue(
                                        "unknown-notification",
                                        Instant::now()
                                    ),
                                    Ok(true)
                                ) {
                                    overflowed = true;
                                }
                            }
                            NotificationVerdict::InvalidNotification { terminal } => {
                                if terminal {
                                    term = Some("invalid-frame");
                                } else if matches!(
                                    o.record_drop_and_maybe_enqueue(
                                        "invalid-notification",
                                        Instant::now()
                                    ),
                                    Ok(true)
                                ) {
                                    overflowed = true;
                                }
                            }
                        }
                        if overflowed {
                            should_shutdown_socket = true;
                            cv.notify_all();
                            break;
                        }
                        if term.is_none() && !o.fifo.is_empty() {
                            cv.notify_all();
                        }
                        term
                    }
                    FrameClass::InvalidFrame(_) => Some("invalid-frame"),
                }
            }
            BoundedLine::Eof => Some("eof"),
            BoundedLine::Oversize => Some("oversize-frame"),
            BoundedLine::InvalidUtf8 => Some("invalid-frame"),
            BoundedLine::ReadError(_, _) => {
                if reader.get_ref().was_cancelled() {
                    // Erratum 1 §3.5: POLLIN on cancel fd -> exit immediately;
                    // never take owner, never emit, never call shutdown on reader socket.
                    reader_done.store(true, Ordering::Release);
                    return;
                }
                if reader.get_ref().had_cancel_fd_error() {
                    // Erratum 1 §3.3 item 3 & §3.5: cancel-fd POLLHUP/POLLERR/POLLNVAL.
                    // Take owner and re-check phase: Open -> read-error; else no-op.
                    let transitioned = {
                        let mut o = owner.lock().unwrap_or_else(|p| p.into_inner());
                        if matches!(o.phase, LifecyclePhase::Open) {
                            let changed = o.enter_terminated("read-error");
                            cv.notify_all();
                            changed
                        } else {
                            false
                        }
                    };
                    if transitioned {
                        reader.get_ref().shutdown_socket();
                    }
                    reader_done.store(true, Ordering::Release);
                    return;
                }
                Some("read-error")
            }
        };

        if let Some(reason) = terminal_reason {
            let mut o = owner.lock().unwrap_or_else(|p| p.into_inner());
            should_shutdown_socket = o.enter_terminated(reason);
            cv.notify_all();
            break;
        }
    }
    if should_shutdown_socket {
        reader.get_ref().shutdown_socket();
    }
    reader_done.store(true, Ordering::Release);
}

#[cfg(unix)]
impl SocketClient {
    #[cfg(test)]
    pub fn connect_existing_for_test(socket_path: &str) -> Result<Self, String> {
        Self::connect_existing_with_sink(socket_path, Arc::new(NullEventSink))
    }

    #[cfg(test)]
    pub fn connect_existing_with_sink(
        socket_path: &str,
        sink: Arc<dyn EventSink>,
    ) -> Result<Self, String> {
        Self::connect_existing_with_sink_and_hooks(socket_path, sink, None, None)
    }

    #[cfg(test)]
    fn connect_existing_with_sink_and_hooks(
        socket_path: &str,
        sink: Arc<dyn EventSink>,
        spawned: Option<SpawnedServe>,
        hooks: Option<Arc<TestStopHooks>>,
    ) -> Result<Self, String> {
        let started_at = Instant::now();
        let hs = Self::handshake_with_connector(
            socket_path,
            Duration::from_secs(2),
            spawned.is_none(),
            started_at,
            sink,
            |p| UnixStream::connect(p),
        )?;
        hs.publish_open(spawned, hooks)
    }

    #[cfg(test)]
    fn connect_and_initialize(
        socket_path: &str,
        timeout: Duration,
        reused_existing: bool,
        started_at: Instant,
    ) -> Result<Self, String> {
        Self::connect_and_initialize_with_connector(
            socket_path,
            timeout,
            reused_existing,
            started_at,
            |p| UnixStream::connect(p),
        )
    }

    #[cfg(test)]
    fn connect_and_initialize_with_connector<F>(
        socket_path: &str,
        timeout: Duration,
        reused_existing: bool,
        started_at: Instant,
        connector: F,
    ) -> Result<Self, String>
    where
        F: FnOnce(&str) -> std::io::Result<UnixStream> + Send + 'static,
    {
        Self::handshake_with_connector(
            socket_path,
            timeout,
            reused_existing,
            started_at,
            Arc::new(NullEventSink),
            connector,
        )?
        .publish_open(None, None)
    }

    fn handshake_and_initialize(
        socket_path: &str,
        timeout: Duration,
        reused_existing: bool,
        started_at: Instant,
        sink: Arc<dyn EventSink>,
    ) -> Result<HandshakeClient, String> {
        Self::handshake_with_connector(
            socket_path,
            timeout,
            reused_existing,
            started_at,
            sink,
            |p| UnixStream::connect(p),
        )
    }

    fn handshake_with_connector<F>(
        socket_path: &str,
        timeout: Duration,
        reused_existing: bool,
        started_at: Instant,
        sink: Arc<dyn EventSink>,
        connector: F,
    ) -> Result<HandshakeClient, String>
    where
        F: FnOnce(&str) -> std::io::Result<UnixStream> + Send + 'static,
    {
        let deadline = Instant::now() + timeout;
        let stream = connect_unix_with_deadline_using(socket_path, deadline, connector)?;

        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err("initialize probe timed out after connect".to_string());
        }
        stream
            .set_read_timeout(Some(rem))
            .map_err(|e| format!("set_read_timeout failed: {e}"))?;
        stream
            .set_write_timeout(Some(rem))
            .map_err(|e| format!("set_write_timeout failed: {e}"))?;

        let writer = stream
            .try_clone()
            .map_err(|e| format!("socket clone failed: {e}"))?;
        let epoch = NEXT_EPOCH.fetch_add(1, Ordering::Relaxed);
        let mut hs = HandshakeClient {
            reader: Some(BufReader::new(stream)),
            writer: Some(writer),
            next_id: 1,
            line_buf: Vec::new(),
            owner: Arc::new(Mutex::new(ClientOwner::new(epoch))),
            sink,
            info: ConnectionInfo {
                socket_path: socket_path.to_string(),
                reused_existing,
                protocol_version: String::new(),
                server_name: String::new(),
                server_version: String::new(),
                cold_start_ms: 0,
                connection_epoch: epoch,
            },
        };

        let init_result = hs.handshake_request_with_deadline(
            "initialize",
            json!({
                "clientInfo": { "name": "madc-desktop", "version": "0.0.0" },
                "capabilities": { "subscribeRoom": true }
            }),
            deadline,
        )?;

        let (protocol_version, server_name, server_version) =
            validate_initialize_result(&init_result)?;

        hs.info = ConnectionInfo {
            socket_path: socket_path.to_string(),
            reused_existing,
            protocol_version,
            server_name,
            server_version,
            cold_start_ms: started_at.elapsed().as_millis() as u64,
            connection_epoch: epoch,
        };
        Ok(hs)
    }

    pub fn is_open(&self) -> bool {
        self.inner
            .owner
            .lock()
            .map(|o| matches!(o.phase, LifecyclePhase::Open))
            .unwrap_or(false)
    }

    #[cfg(test)]
    pub fn reader_done(&self) -> bool {
        self.inner
            .stop_state
            .lock()
            .map(|s| s.reader_done.load(Ordering::Acquire))
            .unwrap_or(true)
    }

    #[cfg(test)]
    pub fn close_cancel_write_for_test(&self) {
        let mut g = self
            .inner
            .stop_state
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let _ = g.cancel_write.take();
    }

    #[cfg(test)]
    pub fn late_reply_count(&self) -> u64 {
        self.inner
            .owner
            .lock()
            .map(|o| o.late_reply_count)
            .unwrap_or(0)
    }

    #[cfg(test)]
    pub fn discarded_notification_count(&self) -> u64 {
        self.inner
            .owner
            .lock()
            .map(|o| o.discarded_notification_count)
            .unwrap_or(0)
    }

    pub fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        self.request_with_deadline(method, params, Instant::now() + INTERACTIVE_RPC_TIMEOUT)
    }

    fn request_with_deadline(
        &self,
        method: &str,
        params: Value,
        deadline: Instant,
    ) -> Result<Value, String> {
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let payload = json!({
            "id": id,
            "method": method,
            "params": params
        });
        let mut line = serde_json::to_string(&payload)
            .map_err(|e| format!("failed to serialize request: {e}"))?;
        line.push('\n');

        let (reply_tx, reply_rx) = mpsc::sync_channel::<Result<Value, String>>(1);
        let thread_id = if method == "turn/start" {
            params
                .get("threadId")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        } else {
            None
        };

        {
            let mut o = self
                .inner
                .owner
                .lock()
                .map_err(|_| "owner lock poisoned".to_string())?;
            if !matches!(o.phase, LifecyclePhase::Open) {
                return Err("engine socket closed before response".to_string());
            }
            if method == "turn/start" {
                if let Some(ref tid) = thread_id {
                    o.register_pending_turn_start(id, tid);
                }
            }
            o.pending.insert(
                id,
                PendingRpc {
                    method: method.to_string(),
                    params,
                    thread_id: thread_id.clone(),
                    reply_tx,
                },
            );
        }

        let write_res = {
            match lock_with_deadline(&self.inner.write_half, deadline) {
                None => Err(format!("RPC {method} timed out before write")),
                Some(mut w_guard) => {
                    // H-1: compute remaining write timeout AFTER acquiring write_half so a queued
                    // writer never exceeds the request deadline.
                    let write_rem = deadline.saturating_duration_since(Instant::now());
                    if write_rem.is_zero() {
                        Err(format!("RPC {method} timed out before write"))
                    } else {
                        match w_guard.as_mut() {
                            None => Err("engine socket closed before response".to_string()),
                            Some(stream) => {
                                let _ = stream.set_write_timeout(Some(write_rem));
                                stream
                                    .write_all(line.as_bytes())
                                    .map_err(|e| format!("socket write failed: {e}"))
                                    .and_then(|_| {
                                        stream
                                            .flush()
                                            .map_err(|e| format!("socket flush failed: {e}"))
                                    })
                            }
                        }
                    }
                }
            }
        };

        if let Err(err_msg) = write_res {
            let mut o = self.inner.owner.lock().unwrap_or_else(|p| p.into_inner());
            if o.pending.remove(&id).is_some() && method == "turn/start" {
                if let Some(ref tid) = thread_id {
                    let _ = o.finish_pending_turn_start(id, tid, None);
                }
            }
            return Err(err_msg);
        }

        let wait_rem = deadline.saturating_duration_since(Instant::now());
        match reply_rx.recv_timeout(wait_rem) {
            Ok(res) => res,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let mut o = self.inner.owner.lock().unwrap_or_else(|p| p.into_inner());
                if o.pending.remove(&id).is_some() && method == "turn/start" {
                    if let Some(ref tid) = thread_id {
                        let _ = o.finish_pending_turn_start(id, tid, None);
                    }
                }
                Err(format!("RPC {method} timed out waiting for reply"))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err("engine socket closed before response".to_string())
            }
        }
    }

    pub fn close_and_stop(&self, desktop_reason: &'static str, deadline: Instant) {
        let _published = {
            let mut o = self.inner.owner.lock().unwrap_or_else(|p| p.into_inner());
            o.close_to_closed(desktop_reason, &*self.inner.sink)
        };
        self.inner.drain_cv.notify_all();
        // H-1: never wait on write_half without a deadline; on expiry proceed to stop_child.
        let now_fn = self
            .inner
            .stop_state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .hooks
            .as_ref()
            .and_then(|h| h.now_fn.clone());
        let now = now_fn.as_ref().map(|f| f()).unwrap_or_else(Instant::now);
        let write_lock_deadline = deadline.min(now + EXIT_LOCK_WAIT);
        if let Some(mut wg) = lock_with_deadline_using(
            &self.inner.write_half,
            write_lock_deadline,
            now_fn.as_deref(),
        ) {
            let _ = wg.take();
        }
        stop_child(&self.inner.stop_state, deadline);
    }

    #[cfg(test)]
    pub fn disconnect(self) {
        self.close_and_stop("disconnect", Instant::now() + DISCONNECT_STOP_BOUND);
    }
}

#[cfg(all(unix, test))]
pub fn connect_or_spawn(config: &LaunchConfig) -> Result<SocketClient, String> {
    connect_or_spawn_with_sink(config, Arc::new(NullEventSink))
}

#[cfg(unix)]
pub fn connect_or_spawn_with_sink(
    config: &LaunchConfig,
    sink: Arc<dyn EventSink>,
) -> Result<SocketClient, String> {
    connect_or_spawn_with_timeouts(config, PROBE_TIMEOUT, START_WINDOW, sink)
}

#[cfg(all(unix, test))]
fn connect_or_spawn_with_window(
    config: &LaunchConfig,
    start_window: Duration,
) -> Result<SocketClient, String> {
    connect_or_spawn_with_timeouts(
        config,
        PROBE_TIMEOUT,
        start_window,
        Arc::new(NullEventSink),
    )
}

#[cfg(unix)]
fn connect_or_spawn_with_timeouts(
    config: &LaunchConfig,
    probe_timeout: Duration,
    start_window: Duration,
    sink: Arc<dyn EventSink>,
) -> Result<SocketClient, String> {
    let started_at = Instant::now();

    if let Some(socket_path) = try_engine_socket_path(&config.home)? {
        if let Ok(hs) = SocketClient::handshake_and_initialize(
            &socket_path,
            probe_timeout,
            true,
            started_at,
            Arc::clone(&sink),
        ) {
            return hs.publish_open(None, None);
        }
    }

    let mut child = Command::new(&config.runtime_bin)
        .arg(&config.engine_entry)
        .arg("serve")
        .env("MADC_HOME", &config.home)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn madc-engine serve: {e}"))?;

    let stdin = child.stdin.take();
    let stderr_buf = Arc::new(Mutex::new(String::new()));
    let (done_tx, done_rx) = mpsc::sync_channel::<()>(1);
    let stderr_thread = child.stderr.take().map(|mut stderr| {
        let buf_clone = Arc::clone(&stderr_buf);
        thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            loop {
                match stderr.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let s = String::from_utf8_lossy(&chunk[..n]);
                        if let Ok(mut guard) = buf_clone.lock() {
                            push_stderr_capped(&mut guard, &s, MAX_STDERR_RETAINED_BYTES);
                        }
                    }
                }
            }
            let _ = done_tx.send(());
        })
    });

    let mut spawned = SpawnedServe {
        child: SharedChild::new(child),
        stdin,
        stderr_buf,
        stderr_done: if stderr_thread.is_some() {
            Some(done_rx)
        } else {
            None
        },
        stderr_thread,
        initialized: false,
        skip_drop_stop: false,
    };

    let deadline = Instant::now() + start_window;
    while Instant::now() < deadline {
        if let Some(status) = spawned.try_wait_status() {
            let code = status.code();
            let signal = status.signal();
            let class = classify_exit(code, signal, false);
            if code == Some(20) {
                while Instant::now() < deadline {
                    if let Ok(Some(socket_path)) = try_engine_socket_path(&config.home) {
                        let rem = deadline
                            .saturating_duration_since(Instant::now())
                            .min(PROBE_TIMEOUT);
                        if !rem.is_zero() {
                            if let Ok(hs) = SocketClient::handshake_and_initialize(
                                &socket_path,
                                rem,
                                true,
                                started_at,
                                Arc::clone(&sink),
                            ) {
                                return hs.publish_open(None, None);
                            }
                        }
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                let stderr_text = spawned.drain_stderr(STDERR_DRAIN_TIMEOUT);
                if let Some(guidance) = format_lock_owner_guidance(&stderr_text) {
                    return Err(format!(
                        "madc-engine serve exited 20 ({class:?}). {guidance}\nstderr:\n{stderr_text}"
                    ));
                }
                return Err(format!(
                    "madc-engine serve exited 20 ({class:?}) and re-probe found no listener.\nstderr:\n{stderr_text}"
                ));
            }
            let stderr_text = spawned.drain_stderr(STDERR_DRAIN_TIMEOUT);
            return Err(format!(
                "madc-engine serve exited before initialize (code={code:?}, signal={signal:?}, class={class:?}).\nstderr:\n{stderr_text}"
            ));
        }

        if let Ok(Some(socket_path)) = try_engine_socket_path(&config.home) {
            let rem = deadline
                .saturating_duration_since(Instant::now())
                .min(PROBE_TIMEOUT);
            if !rem.is_zero() {
                if let Ok(hs) = SocketClient::handshake_and_initialize(
                    &socket_path,
                    rem,
                    false,
                    started_at,
                    Arc::clone(&sink),
                ) {
                    spawned.initialized = true;
                    return hs.publish_open(Some(spawned), None);
                }
            }
        }
        thread::sleep(Duration::from_millis(20));
    }

    let status = spawned.stop();
    let code = status.and_then(|s| s.code());
    let signal = status.and_then(|s| s.signal());
    let stderr_text = spawned.drain_stderr(STDERR_DRAIN_TIMEOUT);
    Err(format!(
        "madc-engine serve did not complete initialize within {} ms (exit code={code:?}, signal={signal:?}).\nstderr:\n{stderr_text}",
        start_window.as_millis()
    ))
}

#[cfg(unix)]
fn lock_with_deadline<'a, T>(
    m: &'a Mutex<T>,
    deadline: Instant,
) -> Option<std::sync::MutexGuard<'a, T>> {
    lock_with_deadline_using(m, deadline, None)
}

#[cfg(unix)]
fn lock_with_deadline_using<'a, T>(
    m: &'a Mutex<T>,
    deadline: Instant,
    now_fn: Option<&(dyn Fn() -> Instant + Send + Sync)>,
) -> Option<std::sync::MutexGuard<'a, T>> {
    loop {
        match m.try_lock() {
            Ok(g) => return Some(g),
            Err(std::sync::TryLockError::Poisoned(p)) => return Some(p.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => {
                let now = now_fn.map(|f| f()).unwrap_or_else(Instant::now);
                if now >= deadline {
                    return None;
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

#[cfg(unix)]
pub struct DesktopController {
    pub exit_started: AtomicBool,
    pub shutting_down: AtomicBool,
    pub connect_mutex: Mutex<()>,
    pub client: Mutex<Option<SocketClient>>,
    pub(crate) stop_fallback: Mutex<Option<Arc<Mutex<StopState>>>>,
    pub first_starter_at: Mutex<Option<Instant>>,
    #[cfg(test)]
    test_clock: Mutex<Option<Arc<dyn Fn() -> Instant + Send + Sync>>>,
}

#[cfg(unix)]
impl Default for DesktopController {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(unix)]
impl DesktopController {
    pub fn new() -> Self {
        Self {
            exit_started: AtomicBool::new(false),
            shutting_down: AtomicBool::new(false),
            connect_mutex: Mutex::new(()),
            client: Mutex::new(None),
            stop_fallback: Mutex::new(None),
            first_starter_at: Mutex::new(None),
            #[cfg(test)]
            test_clock: Mutex::new(None),
        }
    }

    #[cfg(test)]
    pub fn set_client_for_test(&self, client: SocketClient) {
        *self.stop_fallback.lock().unwrap_or_else(|p| p.into_inner()) =
            Some(Arc::clone(&client.inner.stop_state));
        *self.client.lock().unwrap_or_else(|p| p.into_inner()) = Some(client);
    }

    #[cfg(test)]
    pub fn set_clock_for_test(&self, clock: Arc<dyn Fn() -> Instant + Send + Sync>) {
        *self.test_clock.lock().unwrap_or_else(|p| p.into_inner()) = Some(clock);
    }

    fn test_now_fn(&self) -> Option<Arc<dyn Fn() -> Instant + Send + Sync>> {
        #[cfg(test)]
        {
            self.test_clock
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
        }
        #[cfg(not(test))]
        {
            None
        }
    }

    fn peek_first_starter(&self) -> Option<Instant> {
        *self
            .first_starter_at
            .lock()
            .unwrap_or_else(|p| p.into_inner())
    }

    fn record_or_get_first_starter(&self, now: Instant) -> Instant {
        let mut g = self
            .first_starter_at
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        match *g {
            Some(t) => t,
            None => {
                *g = Some(now);
                now
            }
        }
    }

    /// Erratum 2 §3.1 (r27 L3, r28 L5): `EXIT_LOCK_WAIT` is counted per handler from its own
    /// first ask `now`; once `exit_started` is set, capped at `first_seen + EXIT_BOUND`.
    fn handler_lock_deadline(&self, now: Instant) -> Instant {
        let own = now + EXIT_LOCK_WAIT;
        if self.exit_started.load(Ordering::Acquire) {
            if let Some(first_seen) = self.peek_first_starter() {
                return own.min(first_seen + EXIT_BOUND);
            }
        }
        own
    }

    pub fn connect_engine_blocking(
        &self,
        config: &LaunchConfig,
        sink: Arc<dyn EventSink>,
    ) -> Result<ConnectionInfo, String> {
        if self.shutting_down.load(Ordering::Acquire) {
            return Err("desktop shutting down".to_string());
        }
        let _connect_guard = self
            .connect_mutex
            .lock()
            .map_err(|_| "connect lock poisoned".to_string())?;
        if self.shutting_down.load(Ordering::Acquire) {
            return Err("desktop shutting down".to_string());
        }

        let stale = {
            let mut guard = self
                .client
                .lock()
                .map_err(|_| "engine state lock poisoned".to_string())?;
            if let Some(existing) = guard.as_ref() {
                if existing.is_open() {
                    return Ok(existing.info.clone());
                }
            }
            guard.take()
        };

        if let Some(stale_client) = stale {
            stale_client.close_and_stop("disconnect", Instant::now() + DISCONNECT_STOP_BOUND);
        }

        if self.shutting_down.load(Ordering::Acquire) {
            return Err("desktop shutting down".to_string());
        }

        let new_client = connect_or_spawn_with_sink(config, sink)?;
        if self.shutting_down.load(Ordering::Acquire) {
            new_client.close_and_stop("exit", Instant::now() + DISCONNECT_STOP_BOUND);
            return Err("desktop shutting down".to_string());
        }
        if !new_client.is_open() {
            new_client.close_and_stop("disconnect", Instant::now() + DISCONNECT_STOP_BOUND);
            return Err("engine socket closed during connect".to_string());
        }
        let info = new_client.info.clone();
        *self.stop_fallback.lock().unwrap_or_else(|p| p.into_inner()) =
            Some(Arc::clone(&new_client.inner.stop_state));
        *self
            .client
            .lock()
            .map_err(|_| "engine state lock poisoned".to_string())? = Some(new_client);
        Ok(info)
    }

    pub fn rpc_request_blocking(&self, method: &str, params: Value) -> Result<Value, String> {
        validate_rpc_method(method)?;
        validate_rpc_params(method, &params)?;
        if self.shutting_down.load(Ordering::Acquire) {
            return Err("desktop shutting down".to_string());
        }
        let client_opt = {
            let guard = self
                .client
                .lock()
                .map_err(|_| "engine state lock poisoned".to_string())?;
            guard.clone()
        };
        let Some(client) = client_opt else {
            return Err("not connected to @madc/engine".to_string());
        };
        if !client.is_open() {
            return Err("engine socket closed before response".to_string());
        }
        client.request(method, params)
    }

    pub fn disconnect_engine_blocking(&self) -> Result<(), String> {
        let taken = {
            let mut guard = self
                .client
                .lock()
                .map_err(|_| "engine state lock poisoned".to_string())?;
            guard.take()
        };
        if let Some(client) = taken {
            let now = self
                .test_now_fn()
                .map(|f| f())
                .unwrap_or_else(Instant::now);
            client.close_and_stop("disconnect", now + DISCONNECT_STOP_BOUND);
        }
        Ok(())
    }

    /// Close/exit request decision (`CloseRequested` or `ExitRequested` on the Tauri event loop).
    /// Counts `EXIT_LOCK_WAIT` per handler across `client`, `owner`, and `write_half`; hands off
    /// `stop_child_async` and returns promptly on `AllowExit` or wedge fallback (`Erratum 2 §3.1–§3.2`).
    /// Never starts `EXIT_BOUND` when opening or refocusing the quit dialog (`T-L13s`).
    pub fn handle_close_or_exit_at(&self, sink: &dyn EventSink, now: Instant) -> CloseDecision {
        if self.exit_started.load(Ordering::Acquire) {
            return CloseDecision::Coalesce;
        }
        let now_fn = self.test_now_fn();
        let lock_deadline = self.handler_lock_deadline(now);
        let client_opt = match lock_with_deadline_using(&self.client, lock_deadline, now_fn.as_deref()) {
            Some(g) => g.clone(),
            None => {
                // Wedged past EXIT_LOCK_WAIT: treat as allow & hand off stop within EXIT_BOUND.
                let first_seen = self.record_or_get_first_starter(now);
                self.shutting_down.store(true, Ordering::Release);
                self.exit_started.store(true, Ordering::Release);
                if let Some(fb) = self
                    .stop_fallback
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
                {
                    stop_child_async(&fb, first_seen + EXIT_BOUND);
                }
                return CloseDecision::AllowExit;
            }
        };

        let Some(client) = client_opt else {
            let first_seen = self.record_or_get_first_starter(now);
            self.shutting_down.store(true, Ordering::Release);
            self.exit_started.store(true, Ordering::Release);
            if let Some(fb) = self
                .stop_fallback
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
            {
                stop_child_async(&fb, first_seen + EXIT_BOUND);
            }
            return CloseDecision::AllowExit;
        };

        let decision = {
            let Some(mut owner_g) =
                lock_with_deadline_using(&client.inner.owner, lock_deadline, now_fn.as_deref())
            else {
                let first_seen = self.record_or_get_first_starter(now);
                self.shutting_down.store(true, Ordering::Release);
                self.exit_started.store(true, Ordering::Release);
                let stop_arc = Arc::clone(&client.inner.stop_state);
                drop(client);
                stop_child_async(&stop_arc, first_seen + EXIT_BOUND);
                return CloseDecision::AllowExit;
            };
            let already_exiting = self.exit_started.load(Ordering::Acquire);
            let dec = owner_g.evaluate_close_request_at(already_exiting, sink, now);
            if dec == CloseDecision::AllowExit {
                self.record_or_get_first_starter(now);
                self.shutting_down.store(true, Ordering::Release);
                self.exit_started.store(true, Ordering::Release);
            }
            dec
        };

        if decision == CloseDecision::AllowExit {
            client.inner.drain_cv.notify_all();
            let first_seen = self.record_or_get_first_starter(now);
            let write_deadline = lock_deadline.min(first_seen + EXIT_BOUND);
            if let Some(mut wg) =
                lock_with_deadline_using(&client.inner.write_half, write_deadline, now_fn.as_deref())
            {
                let _ = wg.take();
            }
            stop_child_async(&client.inner.stop_state, first_seen + EXIT_BOUND);
        }
        decision
    }

    pub fn quit_dialog_shown_at(
        &self,
        epoch: u64,
        request_id: u64,
        now: Instant,
    ) -> QuitCommandResult {
        if self.exit_started.load(Ordering::Acquire) {
            return QuitCommandResult { accepted: false };
        }
        let client_opt = self
            .client
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let Some(client) = client_opt else {
            return QuitCommandResult { accepted: false };
        };
        let mut o = client.inner.owner.lock().unwrap_or_else(|p| p.into_inner());
        QuitCommandResult {
            accepted: o.quit_dialog_shown_at(epoch, request_id, now),
        }
    }

    pub fn ack_quit_at(&self, epoch: u64, request_id: u64, now: Instant) -> QuitCommandResult {
        if self.exit_started.load(Ordering::Acquire) {
            return QuitCommandResult { accepted: false };
        }
        let client_opt = self
            .client
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let Some(client) = client_opt else {
            return QuitCommandResult { accepted: false };
        };
        let mut o = client.inner.owner.lock().unwrap_or_else(|p| p.into_inner());
        QuitCommandResult {
            accepted: o.ack_quit_at(epoch, request_id, now),
        }
    }

    /// Accepted `confirm_quit` command (`Erratum 2 §3.1–§3.2`): shares per-handler `EXIT_LOCK_WAIT`
    /// with the same wedge fallback, hands off `stop_child_async`, and returns promptly (never blocks
    /// on the stop; `RunEvent::Exit` is the waiting callback).
    pub fn confirm_quit_at(
        &self,
        epoch: u64,
        request_id: u64,
        sink: &dyn EventSink,
        now: Instant,
    ) -> QuitCommandResult {
        if self.exit_started.load(Ordering::Acquire) {
            return QuitCommandResult { accepted: false };
        }
        let now_fn = self.test_now_fn();
        let lock_deadline = self.handler_lock_deadline(now);
        let client_opt = match lock_with_deadline_using(&self.client, lock_deadline, now_fn.as_deref()) {
            Some(g) => g.clone(),
            None => {
                // Wedge fallback (Erratum 2 §3.1): treat as allow & hand off stop without owner.
                let first_seen = self.record_or_get_first_starter(now);
                self.shutting_down.store(true, Ordering::Release);
                self.exit_started.store(true, Ordering::Release);
                if let Some(fb) = self
                    .stop_fallback
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
                {
                    stop_child_async(&fb, first_seen + EXIT_BOUND);
                }
                return QuitCommandResult { accepted: true };
            }
        };
        let Some(client) = client_opt else {
            return QuitCommandResult { accepted: false };
        };
        let accepted = {
            let Some(mut o) =
                lock_with_deadline_using(&client.inner.owner, lock_deadline, now_fn.as_deref())
            else {
                // Wedge fallback on owner (Erratum 2 §3.1).
                let first_seen = self.record_or_get_first_starter(now);
                self.shutting_down.store(true, Ordering::Release);
                self.exit_started.store(true, Ordering::Release);
                let stop_arc = Arc::clone(&client.inner.stop_state);
                drop(client);
                stop_child_async(&stop_arc, first_seen + EXIT_BOUND);
                return QuitCommandResult { accepted: true };
            };
            if self.exit_started.load(Ordering::Acquire) {
                return QuitCommandResult { accepted: false };
            }
            let ok = o.confirm_quit_at(epoch, request_id, sink, now);
            if ok {
                self.record_or_get_first_starter(now);
                self.shutting_down.store(true, Ordering::Release);
                self.exit_started.store(true, Ordering::Release);
            }
            ok
        };
        if accepted {
            client.inner.drain_cv.notify_all();
            let first_seen = self.record_or_get_first_starter(now);
            let write_deadline = lock_deadline.min(first_seen + EXIT_BOUND);
            if let Some(mut wg) =
                lock_with_deadline_using(&client.inner.write_half, write_deadline, now_fn.as_deref())
            {
                let _ = wg.take();
            }
            stop_child_async(&client.inner.stop_state, first_seen + EXIT_BOUND);
        }
        QuitCommandResult { accepted }
    }

    /// `RunEvent::Exit`: NEVER dropped (`Erratum 2 §3.1–§3.2`, `L13`). Shares one per-handler
    /// `EXIT_LOCK_WAIT` (2 s) capped at `first_seen + EXIT_BOUND` across `client`, `owner`, and
    /// `write_half`; falls back to `stop_fallback` if wedged; waits bounded by remaining `EXIT_BOUND`.
    pub fn handle_run_event_exit(&self, sink: &dyn EventSink, now: Instant) {
        let now_fn = self.test_now_fn();
        let first_seen = self.record_or_get_first_starter(now);
        let bound_deadline = first_seen + EXIT_BOUND;
        let lock_deadline = (now + EXIT_LOCK_WAIT).min(bound_deadline);

        self.shutting_down.store(true, Ordering::Release);

        let client_opt = lock_with_deadline_using(&self.client, lock_deadline, now_fn.as_deref())
            .and_then(|mut g| g.take());
        let mut stop_target = self
            .stop_fallback
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();

        if let Some(ref client) = client_opt {
            stop_target = Some(Arc::clone(&client.inner.stop_state));
            if !self.exit_started.load(Ordering::Acquire) {
                if let Some(mut owner_g) =
                    lock_with_deadline_using(&client.inner.owner, lock_deadline, now_fn.as_deref())
                {
                    if !self.exit_started.swap(true, Ordering::AcqRel) {
                        owner_g.close_to_closed("exit", sink);
                    }
                } else {
                    self.exit_started.store(true, Ordering::Release);
                }
            }
            client.inner.drain_cv.notify_all();
            if let Some(mut wg) =
                lock_with_deadline_using(&client.inner.write_half, lock_deadline, now_fn.as_deref())
            {
                let _ = wg.take();
            }
        } else {
            self.exit_started.store(true, Ordering::Release);
        }

        if let Some(stop_arc) = stop_target {
            stop_child(&stop_arc, bound_deadline);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    #[cfg(unix)]
    use std::os::unix::net::UnixListener;

    #[test]
    fn rpc_allowlist_permits_only_m3_a4_methods() {
        for allowed in [
            "initialize",
            "room/inspect",
            "session/search",
            "session/read",
            "seat/list",
            "thread/start",
            "turn/start",
            "turn/interrupt",
        ] {
            assert!(
                validate_rpc_method(allowed).is_ok(),
                "expected allowed method {allowed}"
            );
        }
        for denied in [
            "thread/resume",
            "thread/list",
            "thread/handoff",
            "provider/list",
            "auth/status",
            "auth/remove",
            "auth/set",
            "decision/raise",
            "decision/list",
            "decision/resolve",
            "room/inspect ",
            "turn/start ",
            "TURN/START",
            "",
        ] {
            let err = validate_rpc_method(denied).expect_err("expected disallowed method");
            assert!(
                err.starts_with("RPC method not allowed by M3-A2 desktop shell: "),
                "unexpected err prefix: {err}"
            );
        }
    }

    #[test]
    fn validate_rpc_params_enforces_r5_without_echoing_keys() {
        assert!(validate_rpc_params("seat/list", &json!({})).is_ok());
        assert!(validate_rpc_params("room/inspect", &json!({})).is_ok());
        let seat_extra = validate_rpc_params("seat/list", &json!({ "secretExtraKey": 1 }))
            .expect_err("seat/list rejects unknown keys");
        assert!(seat_extra.starts_with("RPC params refused by desktop shell for seat/list: "));
        assert!(!seat_extra.contains("secretExtraKey"));

        assert!(validate_rpc_params("thread/start", &json!({})).is_ok());
        assert!(
            validate_rpc_params(
                "thread/start",
                &json!({ "seatId": "seat-1", "cwd": "/tmp/work" })
            )
            .is_ok()
        );
        let rel_cwd = validate_rpc_params("thread/start", &json!({ "cwd": "relative/dir" }))
            .expect_err("relative cwd must be rejected");
        assert!(rel_cwd.starts_with("RPC params refused by desktop shell for thread/start: "));
        assert!(validate_rpc_params("thread/start", &json!({ "cwd": "" })).is_err());
        assert!(validate_rpc_params("thread/start", &json!({ "cwd": "/tmp/\0bad" })).is_err());
        assert!(
            validate_rpc_params("thread/start", &json!({ "cwd": format!("/{}", "a".repeat(4096)) }))
                .is_err()
        );
        assert!(validate_rpc_params("thread/start", &json!({ "seatId": "../bad" })).is_err());
        let ts_extra =
            validate_rpc_params("thread/start", &json!({ "unknownFieldProbe": true }))
                .expect_err("unknown key must be rejected");
        assert!(!ts_extra.contains("unknownFieldProbe"));

        assert!(
            validate_rpc_params(
                "turn/start",
                &json!({
                    "threadId": "thr_1",
                    "input": [{ "type": "text", "text": "hello" }]
                })
            )
            .is_ok()
        );
        assert!(
            validate_rpc_params(
                "turn/start",
                &json!({
                    "threadId": "thr_1",
                    "input": [{ "type": "text", "text": "hello" }],
                    "mode": "headless"
                })
            )
            .is_ok()
        );
        let mode_int = validate_rpc_params(
            "turn/start",
            &json!({
                "threadId": "thr_1",
                "input": [{ "type": "text", "text": "hello" }],
                "mode": "interactive"
            }),
        )
        .expect_err("interactive mode must be refused");
        assert_eq!(
            mode_int,
            "RPC params refused by desktop shell for turn/start: mode must be absent or \"headless\""
        );
        assert!(
            validate_rpc_params(
                "turn/start",
                &json!({
                    "threadId": "thr_1",
                    "input": [{ "type": "text", "text": "   " }]
                })
            )
            .is_err()
        );
        assert!(
            validate_rpc_params(
                "turn/start",
                &json!({
                    "threadId": "thr_1",
                    "input": [
                        { "type": "text", "text": "a" },
                        { "type": "text", "text": "b" }
                    ]
                })
            )
            .is_err()
        );
        assert!(
            validate_rpc_params(
                "turn/start",
                &json!({
                    "threadId": "thr_1",
                    "input": [{ "type": "text", "text": "a", "extra": 1 }]
                })
            )
            .is_err()
        );
        assert!(
            validate_rpc_params(
                "turn/start",
                &json!({
                    "threadId": "thr_1",
                    "input": [{ "type": "text", "text": "x".repeat(65_537) }]
                })
            )
            .is_err()
        );

        assert!(
            validate_rpc_params(
                "turn/interrupt",
                &json!({ "threadId": "thr_1", "turnId": "turn_1" })
            )
            .is_ok()
        );
        assert!(
            validate_rpc_params(
                "turn/interrupt",
                &json!({ "threadId": "thr_1", "turnId": "turn_1", "extra": 1 })
            )
            .is_err()
        );
        assert!(validate_rpc_params("turn/interrupt", &json!({ "threadId": "thr_1" })).is_err());

        // Static source check: R5 params validator must never reference disconnect.
        let src = include_str!("launcher.rs");
        let start = src.find("pub fn validate_rpc_params").unwrap();
        let end = src[start..].find("\n/// Append a chunk").unwrap() + start;
        assert!(
            !src[start..end].contains("disconnect"),
            "validate_rpc_params must not contain disconnect"
        );
    }

    #[test]
    fn windows_pipe_name_strips_verbatim_prefix_and_matches_node_sha256() {
        assert_eq!(
            strip_windows_verbatim_prefix(r"\\?\C:\Users\m\.madc"),
            r"C:\Users\m\.madc"
        );
        assert_eq!(
            strip_windows_verbatim_prefix(r"\\?\UNC\server\share\.madc"),
            r"\\server\share\.madc"
        );
        assert_eq!(
            strip_windows_verbatim_prefix(r"C:\Users\m\.madc"),
            r"C:\Users\m\.madc"
        );

        let from_verbatim = windows_pipe_name_from_realpath(r"\\?\C:\Users\m\.madc");
        let from_plain = windows_pipe_name_from_realpath(r"C:\Users\m\.madc");
        assert_eq!(
            from_verbatim, from_plain,
            "verbatim \\\\?\\ prefix must hash identically to Node realpathSync.native"
        );
        assert!(from_plain.starts_with(r"\\.\pipe\madc-"));
        assert_eq!(from_plain.len(), r"\\.\pipe\madc-".len() + 16);
    }

    #[test]
    fn stderr_retention_caps_to_tail_and_preserves_final_reason_line() {
        let mut buf = String::new();
        let filler = "x".repeat(4096);
        for _ in 0..32 {
            push_stderr_capped(&mut buf, &filler, MAX_STDERR_RETAINED_BYTES);
        }
        let reason = "\nmadc-engine serve: home owned by pid 7777: /tmp/h/engine.lock\n";
        push_stderr_capped(&mut buf, reason, MAX_STDERR_RETAINED_BYTES);
        assert!(
            buf.len() <= MAX_STDERR_RETAINED_BYTES,
            "buf len {} exceeded cap {}",
            buf.len(),
            MAX_STDERR_RETAINED_BYTES
        );
        let guidance = format_lock_owner_guidance(&buf).expect("final reason line preserved in tail");
        assert!(guidance.contains("7777"));
        assert!(guidance.contains("/tmp/h/engine.lock"));
    }

    #[test]
    fn exit_classification_matches_amendment_1_section_6() {
        assert_eq!(classify_exit(Some(0), None, false), ServeExitClass::Clean { code: 0 });
        assert_eq!(classify_exit(Some(130), None, false), ServeExitClass::Clean { code: 130 });
        assert_eq!(classify_exit(Some(143), None, false), ServeExitClass::Clean { code: 143 });
        assert_eq!(classify_exit(Some(2), None, false), ServeExitClass::UsageOrHome { code: 2 });
        assert_eq!(classify_exit(Some(20), None, false), ServeExitClass::Owned { code: 20 });
        assert_eq!(classify_exit(Some(21), None, false), ServeExitClass::UnsafePath { code: 21 });
        assert_eq!(classify_exit(Some(22), None, false), ServeExitClass::ListenError { code: 22 });
        assert_eq!(
            classify_exit(Some(23), None, false),
            ServeExitClass::ShutdownDeadline { code: 23 }
        );
        assert_eq!(
            classify_exit(Some(1), None, false),
            ServeExitClass::InternalFault {
                code: 24,
                raw_code: Some(1)
            }
        );
        assert_eq!(
            classify_exit(None, Some(9), false),
            ServeExitClass::Stopped {
                code: None,
                signal: Some(9)
            }
        );
    }

    #[test]
    fn parses_section_2a_lock_owner_guidance() {
        let stderr = "[madc-engine] starting\nmadc-engine serve: home owned by pid 9123: /tmp/h/engine.lock\n";
        let g = format_lock_owner_guidance(stderr).expect("guidance");
        assert!(g.contains("9123"));
        assert!(g.contains("/tmp/h/engine.lock"));
        assert!(g.contains("manually remove /tmp/h/engine.lock"));
    }

    #[cfg(unix)]
    #[test]
    fn connect_and_initialize_enforces_single_total_deadline_across_chatty_reads() {
        let home = PathBuf::from(format!("/tmp/madc-dt-l1-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("mkdir home");
        let sock_path = home.join("engine.sock");
        let listener = UnixListener::bind(&sock_path).expect("bind test listener");

        let server_thread = thread::spawn(move || {
            if let Ok((mut conn, _)) = listener.accept() {
                // Keep sending asynchronous notifications every 40 ms without ever replying to
                // `initialize`. A per-read timeout would reset on every notification and wait
                // forever; one total deadline must terminate within ~250 ms.
                for _ in 0..40 {
                    let note = "{\"method\":\"room/updated\",\"params\":{\"reason\":\"thread\",\"threadId\":\"thr_1\"}}\n";
                    if conn.write_all(note.as_bytes()).is_err() {
                        break;
                    }
                    let _ = conn.flush();
                    thread::sleep(Duration::from_millis(40));
                }
            }
        });

        let started = Instant::now();
        let res = SocketClient::connect_and_initialize(
            &sock_path.to_string_lossy(),
            Duration::from_millis(250),
            true,
            started,
        );
        let elapsed = started.elapsed();
        assert!(res.is_err(), "expected timeout against chatty server");
        assert!(
            elapsed < Duration::from_millis(600),
            "single total deadline exceeded: elapsed={elapsed:?}"
        );

        let _ = server_thread.join();
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn connect_and_initialize_bounds_connect_on_full_backlog_and_stalled_connect_l1() {
        // 1. Cross-platform Unix check (macOS + Linux): a stalled connect respects the single
        //    deadline and returns Err within deadline + 500 ms (never hangs).
        {
            let (release_tx, release_rx) = mpsc::sync_channel::<()>(1);
            let probe_timeout = Duration::from_millis(200);
            let watchdog_timeout = probe_timeout + Duration::from_millis(800);
            let (done_tx, done_rx) = mpsc::sync_channel::<Result<(), String>>(1);

            let t0 = Instant::now();
            thread::spawn(move || {
                let res = SocketClient::connect_and_initialize_with_connector(
                    "/tmp/madc-dt-l1-stall.sock",
                    probe_timeout,
                    true,
                    Instant::now(),
                    move |_| {
                        let _ = release_rx.recv_timeout(Duration::from_secs(5));
                        Err(std::io::Error::new(ErrorKind::TimedOut, "stalled"))
                    },
                )
                .map(|_| ());
                let _ = done_tx.send(res);
            });

            let result = done_rx.recv_timeout(watchdog_timeout);
            let elapsed = t0.elapsed();
            let _ = release_tx.send(());
            let err = result
                .expect("connect_and_initialize hung past watchdog timeout")
                .expect_err("expected Err on stalled connect");
            assert!(
                err.contains("timed out"),
                "expected connect timeout error, got: {err}"
            );
            assert!(
                elapsed < probe_timeout + Duration::from_millis(500),
                "stalled connect exceeded deadline + 500 ms: elapsed={elapsed:?}"
            );
        }

        // 2. Full AF_UNIX listen backlog (backlog=1, never accept): on Linux, a blocking
        //    `UnixStream::connect` waits in the kernel once the backlog is full; on macOS/XNU it
        //    returns ECONNREFUSED immediately. Both platforms compile and exercise the exact
        //    `connect_and_initialize` path under a bounded watchdog.
        struct RawFdGuard(libc::c_int);
        impl Drop for RawFdGuard {
            fn drop(&mut self) {
                unsafe {
                    libc::close(self.0);
                }
            }
        }

        let home = PathBuf::from(format!("/tmp/madc-dt-l1-bl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("mkdir home");
        let sock_path = home.join("engine.sock");
        let sock_str = sock_path.to_string_lossy().into_owned();

        let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
        assert!(fd >= 0, "socket(AF_UNIX) failed");
        let _listener_guard = RawFdGuard(fd);

        let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
        addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
        let path_bytes = sock_str.as_bytes();
        assert!(path_bytes.len() < addr.sun_path.len());
        unsafe {
            std::ptr::copy_nonoverlapping(
                path_bytes.as_ptr(),
                addr.sun_path.as_mut_ptr().cast::<u8>(),
                path_bytes.len(),
            );
            let rc_bind = libc::bind(
                fd,
                (&addr as *const libc::sockaddr_un).cast::<libc::sockaddr>(),
                std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t,
            );
            assert_eq!(rc_bind, 0, "bind failed: {}", std::io::Error::last_os_error());
            let rc_listen = libc::listen(fd, 1);
            assert_eq!(rc_listen, 0, "listen(1) failed: {}", std::io::Error::last_os_error());
        }

        // Fill the listen backlog without calling accept() using non-blocking sockets.
        let mut fillers: Vec<RawFdGuard> = Vec::new();
        let mut hit_would_block = false;
        for _ in 0..32 {
            let cfd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
            assert!(cfd >= 0);
            unsafe {
                let flags = libc::fcntl(cfd, libc::F_GETFL, 0);
                libc::fcntl(cfd, libc::F_SETFL, flags | libc::O_NONBLOCK);
                let rc = libc::connect(
                    cfd,
                    (&addr as *const libc::sockaddr_un).cast::<libc::sockaddr>(),
                    std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t,
                );
                if rc == 0 {
                    fillers.push(RawFdGuard(cfd));
                } else {
                    let err = std::io::Error::last_os_error();
                    libc::close(cfd);
                    if err.kind() == ErrorKind::WouldBlock {
                        hit_would_block = true;
                    }
                    break;
                }
            }
        }
        assert!(!fillers.is_empty(), "expected at least one backlog filler connection");

        let probe_timeout = Duration::from_millis(200);
        let watchdog_timeout = probe_timeout + Duration::from_millis(800);
        let (done_tx, done_rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let sock_for_thread = sock_str.clone();
        let t0 = Instant::now();
        thread::spawn(move || {
            let res = SocketClient::connect_and_initialize(
                &sock_for_thread,
                probe_timeout,
                true,
                Instant::now(),
            )
            .map(|_| ());
            let _ = done_tx.send(res);
        });

        let result = done_rx.recv_timeout(watchdog_timeout);
        let elapsed = t0.elapsed();
        drop(fillers);
        drop(_listener_guard);
        let _ = std::fs::remove_dir_all(&home);

        let err = result
            .expect("connect_and_initialize hung past watchdog timeout on full backlog")
            .expect_err("expected Err on full backlog");
        if cfg!(target_os = "linux") {
            assert!(hit_would_block, "expected EAGAIN/WouldBlock on full Linux AF_UNIX backlog");
            assert!(
                err.contains("timed out"),
                "expected connect timeout on full Linux backlog, got: {err}"
            );
        }
        assert!(
            elapsed < probe_timeout + Duration::from_millis(500),
            "full-backlog connect exceeded deadline + 500 ms: elapsed={elapsed:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn exit_20_drains_delayed_stderr_before_returning_guidance_m3a2_n4() {
        // M3A2-N4: fake `serve` exits 20 immediately while a subshell still holding stderr open
        // writes the pinned exit-20 reason line after 150 ms. With a 60 ms start_window, the
        // re-probe loop ends BEFORE the reason line is written, so this test fails without the
        // bounded stderr drain wait/join in `SpawnedServe::drain_stderr`.
        let home = PathBuf::from(format!("/tmp/madc-dt-n4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("mkdir home");

        let fake_serve = home.join("fake-serve.sh");
        std::fs::write(
            &fake_serve,
            "#!/bin/sh\n(sleep 0.15; printf 'madc-engine serve: home owned by pid 4242: %s/engine.lock\\n' \"$MADC_HOME\" >&2) &\nexit 20\n",
        )
        .expect("write fake serve");
        std::fs::set_permissions(&fake_serve, std::fs::Permissions::from_mode(0o700))
            .expect("chmod fake serve");

        let cfg = LaunchConfig {
            home: home.clone(),
            runtime_bin: "/bin/sh".to_string(),
            engine_entry: fake_serve,
        };

        let err = match connect_or_spawn_with_window(&cfg, Duration::from_millis(60)) {
            Ok(_) => panic!("expected exit 20 failure"),
            Err(e) => e,
        };
        assert!(err.contains("exited 20"), "got: {err}");
        assert!(
            err.contains("Home lock held by PID 4242"),
            "expected delayed stderr reason line to be drained via bounded join, got: {err}"
        );
        assert!(err.contains("Manual recovery:"), "got: {err}");

        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn drain_stderr_respects_timeout_when_grandchild_holds_pipe_open() {
        let child = Command::new("/bin/sh")
            .arg("-c")
            .arg("(sleep 5) & echo early >&2; exit 20")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn sh");
        let mut child = child;
        let stdin = child.stdin.take();
        let stderr_buf = Arc::new(Mutex::new(String::new()));
        let (done_tx, done_rx) = mpsc::sync_channel::<()>(1);
        let stderr_thread = child.stderr.take().map(|mut stderr| {
            let buf_clone = Arc::clone(&stderr_buf);
            thread::spawn(move || {
                let mut chunk = [0u8; 4096];
                loop {
                    match stderr.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let s = String::from_utf8_lossy(&chunk[..n]);
                            if let Ok(mut guard) = buf_clone.lock() {
                                push_stderr_capped(&mut guard, &s, MAX_STDERR_RETAINED_BYTES);
                            }
                        }
                    }
                }
                let _ = done_tx.send(());
            })
        });
        let _ = child.wait();
        let mut spawned = SpawnedServe {
            child: SharedChild::new(child),
            stdin,
            stderr_buf,
            stderr_done: Some(done_rx),
            stderr_thread,
            initialized: false,
            skip_drop_stop: false,
        };
        let t0 = Instant::now();
        let text = spawned.drain_stderr(Duration::from_millis(120));
        let elapsed = t0.elapsed();
        assert!(
            elapsed < Duration::from_millis(1000),
            "bounded drain_stderr hung waiting on grandchild: {elapsed:?}"
        );
        assert!(text.contains("early"), "got: {text}");
    }

    #[cfg(unix)]
    #[test]
    fn start_timeout_reports_child_exit_status_and_stderr() {
        let home = PathBuf::from(format!("/tmp/madc-dt-l9-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("mkdir home");

        let fake_serve = home.join("hang-serve.sh");
        std::fs::write(
            &fake_serve,
            "#!/bin/sh\necho '[madc-engine] slow-boot-marker' >&2\nexec sleep 10\n",
        )
        .expect("write hang serve");
        std::fs::set_permissions(&fake_serve, std::fs::Permissions::from_mode(0o700))
            .expect("chmod hang serve");

        let cfg = LaunchConfig {
            home: home.clone(),
            runtime_bin: "/bin/sh".to_string(),
            engine_entry: fake_serve,
        };

        let err = match connect_or_spawn_with_window(&cfg, Duration::from_millis(150)) {
            Ok(_) => panic!("expected start timeout"),
            Err(e) => e,
        };
        assert!(
            err.contains("did not complete initialize"),
            "expected timeout message, got: {err}"
        );
        assert!(
            err.contains("exit code=") && err.contains("signal=Some(15)"),
            "expected child exit status (SIGTERM=15) in start-timeout report, got: {err}"
        );
        assert!(
            err.contains("slow-boot-marker"),
            "expected drained stderr in start-timeout report, got: {err}"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn cold_start_connects_to_real_madc_engine_serve_and_reuses_listener() {
        // Keep path well under macOS sun_path 104-byte limit (`env::temp_dir()` on macOS is ~49 bytes).
        let home = PathBuf::from(format!("/tmp/madc-dt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let runtime_bin = env::var("MADC_ENGINE_RUNTIME").unwrap_or_else(|_| "node".to_string());
        let engine_entry = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../engine/src/bin.ts");

        let cfg = LaunchConfig {
            home: home.clone(),
            runtime_bin,
            engine_entry,
        };

        // 1. Cold start from fresh empty $MADC_HOME: spawns serve, initializes madc-m1/1.
        let c1 = connect_or_spawn(&cfg).expect("cold-start connect_or_spawn");
        assert!(!c1.info.reused_existing, "first launch must spawn serve");
        assert_eq!(c1.info.protocol_version, PROTOCOL_VERSION);
        assert!(c1.info.cold_start_ms < 5000, "cold start within 5 s window");
        println!(
            "cold-start verified: protocol={}, cold_start_ms={}",
            c1.info.protocol_version, c1.info.cold_start_ms
        );

        let room = c1.request("room/inspect", json!({})).expect("room/inspect");
        assert!(room.get("room").is_some());

        // 2. Second launcher reuses the live listener without spawning.
        let c2 = connect_or_spawn(&cfg).expect("second launcher reuse");
        assert!(c2.info.reused_existing, "second launch must reuse live listener");
        let room2 = c2.request("room/inspect", json!({})).expect("room/inspect 2");
        assert!(room2.get("room").is_some());
        c2.disconnect();

        // 3. Disconnecting the owner closes serve's stdin -> clean exit 0 & cleanup.
        let sock = home.join("engine.sock");
        let lock = home.join("engine.lock");
        c1.disconnect();
        assert!(!sock.exists(), "engine.sock removed on clean shutdown");
        assert!(!lock.exists(), "engine.lock removed on clean shutdown");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn exit_20_drains_stderr_and_surfaces_manual_lock_guidance_without_removing_lock() {
        let home = PathBuf::from(format!("/tmp/madc-dt-lk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("mkdir home");
        let lock = home.join("engine.lock");
        let pid = std::process::id();
        std::fs::write(
            &lock,
            format!(
                "{{\"pid\":{pid},\"startedAt\":1,\"token\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"}}"
            ),
        )
        .expect("write live lock");

        let runtime_bin = env::var("MADC_ENGINE_RUNTIME").unwrap_or_else(|_| "node".to_string());
        let engine_entry = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../engine/src/bin.ts");
        let cfg = LaunchConfig {
            home: home.clone(),
            runtime_bin,
            engine_entry,
        };

        let err = match connect_or_spawn(&cfg) {
            Ok(_) => panic!("expected exit 20 failure when live engine.lock has no listener"),
            Err(e) => e,
        };
        assert!(err.contains("exited 20"), "got: {err}");
        assert!(
            err.contains(&format!("Home lock held by PID {pid}")),
            "expected §2a lock holder guidance, got: {err}"
        );
        assert!(
            err.contains("Manual recovery:"),
            "expected manual recovery instructions, got: {err}"
        );
        assert!(lock.exists(), "launcher must never delete engine.lock");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn probe_timeout_is_pinned_at_1s_and_enforced_by_connect_or_spawn_a3_r4() {
        // Pin amendment 1 §2 line 47: "within 1 s (connect plus reply)".
        assert_eq!(PROBE_TIMEOUT, Duration::from_secs(1));

        let home = PathBuf::from(format!("/tmp/madc-dt-a3-r4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("mkdir home");
        let sock_path = home.join("engine.sock");
        // Helper: bind a stalled listener at `engine.sock` that accepts ONE probe connection,
        // keeps that connection open without replying (forcing the probe to hit its timeout), and
        // immediately drops the listener + removes `engine.sock` so the post-spawn loop does not
        // re-probe the stale test listener after `connect_or_spawn` falls through to spawning.
        let spawn_one_shot_stalled_listener = |sock: PathBuf| {
            let listener = UnixListener::bind(&sock).expect("bind stalled listener");
            let (stop_tx, stop_rx) = mpsc::sync_channel::<()>(1);
            let handle = thread::spawn(move || {
                let _ = listener.set_nonblocking(true);
                let mut held: Option<UnixStream> = None;
                let deadline = Instant::now() + Duration::from_secs(5);
                while Instant::now() < deadline {
                    if stop_rx.try_recv().is_ok() {
                        break;
                    }
                    if held.is_none() {
                        if let Ok((conn, _)) = listener.accept() {
                            held = Some(conn);
                            // Remove the socket path now that the initial probe holds `conn` open;
                            // `listener` is not accepted again, so post-spawn probing sees ENOENT.
                            let _ = std::fs::remove_file(&sock);
                            break;
                        }
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                // Drop `listener` while keeping `held` open until the test stops us or deadline.
                drop(listener);
                let _ = stop_rx.recv_timeout(deadline.saturating_duration_since(Instant::now()));
                drop(held);
            });
            (stop_tx, handle)
        };

        let fake_serve = home.join("exit2-serve.sh");
        std::fs::write(&fake_serve, "#!/bin/sh\necho 'fallback-spawn-marker' >&2\nexit 2\n")
            .expect("write fake serve");
        std::fs::set_permissions(&fake_serve, std::fs::Permissions::from_mode(0o700))
            .expect("chmod fake serve");
        let cfg = LaunchConfig {
            home: home.clone(),
            runtime_bin: "/bin/sh".to_string(),
            engine_entry: fake_serve,
        };

        // 1. Production `connect_or_spawn` cuts off a stalled listener at PROBE_TIMEOUT (1 s)
        //    and falls through to spawning `serve` (guards N14a production wiring at :566).
        let (stop1, handle1) = spawn_one_shot_stalled_listener(sock_path.clone());
        let t0 = Instant::now();
        let err = match connect_or_spawn(&cfg) {
            Ok(_) => panic!("expected fake serve exit 2 after stalled 1 s probe"),
            Err(e) => e,
        };
        let elapsed_prod = t0.elapsed();
        let _ = stop1.send(());
        let _ = handle1.join();
        assert!(err.contains("fallback-spawn-marker"), "got: {err}");
        assert!(
            elapsed_prod >= Duration::from_millis(850) && elapsed_prod <= Duration::from_millis(1500),
            "production PROBE_TIMEOUT (1 s) not honored by connect_or_spawn: elapsed={elapsed_prod:?}"
        );

        // 2. Injectable shorter probe timeout (200 ms) cuts off stalled listener at ~200 ms,
        //    proving connect_or_spawn_with_timeouts honors its timeout parameter.
        let (stop2, handle2) = spawn_one_shot_stalled_listener(sock_path);
        let t1 = Instant::now();
        let err2 = match connect_or_spawn_with_timeouts(
            &cfg,
            Duration::from_millis(200),
            Duration::from_millis(200),
            Arc::new(NullEventSink),
        ) {
            Ok(_) => panic!("expected fake serve exit 2 after stalled 200 ms probe"),
            Err(e) => e,
        };
        let elapsed_short = t1.elapsed();
        let _ = stop2.send(());
        let _ = handle2.join();
        assert!(err2.contains("fallback-spawn-marker"), "got: {err2}");
        assert!(
            elapsed_short >= Duration::from_millis(170) && elapsed_short < Duration::from_millis(750),
            "injectable probe timeout (200 ms) not honored: elapsed={elapsed_short:?}"
        );

        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn initialized_kill_grace_is_pinned_at_7s_and_enforced_by_stop_a3_r5() {
        // Pin amendment 1 §5 line 131: wait 7 s before SIGKILL for an initialized child.
        assert_eq!(INITIALIZED_KILL_GRACE, Duration::from_secs(7));
        assert_eq!(UNINITIALIZED_KILL_GRACE, Duration::from_secs(2));

        // 1. Production `stop()` waits through a ~3 s post-EOF shutdown (strictly between
        //    UNINITIALIZED_KILL_GRACE = 2 s and INITIALIZED_KILL_GRACE = 7 s) without killing
        //    early (guards N14b production wiring at :282).
        {
            let mut child = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat >/dev/null; sleep 3; exit 0")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn clean-after-eof child");
            let stdin = child.stdin.take();
            let mut spawned = SpawnedServe {
                child: SharedChild::new(child),
                stdin,
                stderr_buf: Arc::new(Mutex::new(String::new())),
                stderr_done: None,
                stderr_thread: None,
                initialized: true,
                skip_drop_stop: false,
            };
            let t0 = Instant::now();
            let status = spawned.stop().expect("child exit status");
            let elapsed = t0.elapsed();
            assert_eq!(
                status.code(),
                Some(0),
                "expected clean exit 0 within 7 s grace, got {status:?}"
            );
            assert!(
                elapsed >= Duration::from_millis(2700) && elapsed < Duration::from_secs(6),
                "unexpected clean stop duration: {elapsed:?}"
            );
        }

        // 2. An initialized child that ignores stdin EOF is cut off with SIGKILL at the grace bound.
        {
            let mut child = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat >/dev/null; exec sleep 10")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn stuck-after-eof child");
            let stdin = child.stdin.take();
            let mut spawned = SpawnedServe {
                child: SharedChild::new(child),
                stdin,
                stderr_buf: Arc::new(Mutex::new(String::new())),
                stderr_done: None,
                stderr_thread: None,
                initialized: true,
                skip_drop_stop: false,
            };
            let t0 = Instant::now();
            let status = spawned
                .stop_with_grace(Duration::from_millis(200), UNINITIALIZED_KILL_GRACE)
                .expect("killed child exit status");
            let elapsed = t0.elapsed();
            assert_eq!(
                status.signal(),
                Some(libc::SIGKILL),
                "expected SIGKILL after grace elapsed, got {status:?}"
            );
            assert!(
                elapsed >= Duration::from_millis(180) && elapsed < Duration::from_millis(1000),
                "stop_with_grace(200 ms) did not enforce bound: elapsed={elapsed:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn start_window_is_pinned_at_5s_and_enforced_by_connect_or_spawn_b1a() {
        // Pin amendment 1 §5 line 128: wait up to 5 s for `initialize` after spawning.
        assert_eq!(START_WINDOW, Duration::from_secs(5));

        let home = PathBuf::from(format!("/tmp/madc-dt-b1a-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("mkdir home");

        let fake_serve = home.join("never-binds-serve.sh");
        std::fs::write(
            &fake_serve,
            "#!/bin/sh\necho 'never-binds-b1a' >&2\nexec sleep 40\n",
        )
        .expect("write fake serve");
        std::fs::set_permissions(&fake_serve, std::fs::Permissions::from_mode(0o700))
            .expect("chmod fake serve");

        let cfg = LaunchConfig {
            home: home.clone(),
            runtime_bin: "/bin/sh".to_string(),
            engine_entry: fake_serve,
        };

        let t0 = Instant::now();
        let err = match connect_or_spawn(&cfg) {
            Ok(_) => panic!("expected START_WINDOW timeout when spawned serve never binds socket"),
            Err(e) => e,
        };
        let elapsed = t0.elapsed();

        assert!(
            err.contains("did not complete initialize within 5000 ms"),
            "expected 5000 ms START_WINDOW timeout message, got: {err}"
        );
        assert!(
            err.contains("never-binds-b1a"),
            "expected drained stderr marker, got: {err}"
        );
        assert!(
            elapsed >= Duration::from_millis(4500) && elapsed <= Duration::from_millis(6500),
            "production connect_or_spawn did not enforce START_WINDOW (5 s): elapsed={elapsed:?}"
        );

        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn uninitialized_child_ignoring_sigterm_and_eof_is_killed_at_2s_grace_b1b() {
        // Pin amendment 1 §5 line 130: SIGTERM, then SIGKILL 2 s later for never-initialized child.
        assert_eq!(UNINITIALIZED_KILL_GRACE, Duration::from_secs(2));

        let mut child = Command::new("/bin/sh")
            .arg("-c")
            .arg("trap '' TERM; echo READY; exec sleep 40")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn uninitialized sigterm-ignoring child");

        let stdin = child.stdin.take();
        {
            let stdout = child.stdout.take().expect("piped stdout");
            let mut reader = BufReader::new(stdout);
            let mut ready = String::new();
            reader.read_line(&mut ready).expect("read READY line");
            assert_eq!(ready.trim(), "READY");
        }

        let mut spawned = SpawnedServe {
            child: SharedChild::new(child),
            stdin,
            stderr_buf: Arc::new(Mutex::new(String::new())),
            stderr_done: None,
            stderr_thread: None,
            initialized: false,
            skip_drop_stop: false,
        };

        let t0 = Instant::now();
        let status = spawned.stop().expect("killed child exit status");
        let elapsed = t0.elapsed();

        assert_eq!(
            status.signal(),
            Some(libc::SIGKILL),
            "expected SIGKILL after 2 s uninitialized grace, got {status:?}"
        );
        assert!(
            elapsed >= Duration::from_millis(1800) && elapsed <= Duration::from_millis(3200),
            "production stop() did not enforce 2 s uninitialized grace: elapsed={elapsed:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn initialized_child_ignoring_eof_is_killed_at_7s_grace_b2() {
        // Pin amendment 1 §5 line 131: wait 7 s after stdin EOF before SIGKILL.
        assert_eq!(INITIALIZED_KILL_GRACE, Duration::from_secs(7));

        let mut child = Command::new("/bin/sh")
            .arg("-c")
            .arg("cat >/dev/null; exec sleep 40")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn initialized eof-ignoring child");

        let stdin = child.stdin.take();
        let mut spawned = SpawnedServe {
            child: SharedChild::new(child),
            stdin,
            stderr_buf: Arc::new(Mutex::new(String::new())),
            stderr_done: None,
            stderr_thread: None,
            initialized: true,
            skip_drop_stop: false,
        };

        let t0 = Instant::now();
        let status = spawned.stop().expect("killed child exit status");
        let elapsed = t0.elapsed();

        assert_eq!(
            status.signal(),
            Some(libc::SIGKILL),
            "expected SIGKILL after 7 s initialized grace, got {status:?}"
        );
        assert!(
            elapsed >= Duration::from_millis(6500) && elapsed <= Duration::from_millis(8500),
            "production stop() did not enforce 7 s initialized grace (6.5..=8.5 s): elapsed={elapsed:?}"
        );
    }

    #[test]
    fn bounded_line_reader_enforces_8_mib_cap_and_handles_64_mib_unterminated_s2_4() {
        // M-6 (R2): pin literal 8_388_608 (8 MiB) accept and 8_388_609 Oversize so raising MAX_LINE_BYTES fails.
        assert_eq!(MAX_LINE_BYTES, 8_388_608);

        // Exact 8_388_608 bytes + \n passes.
        let mut exact = vec![b'a'; 8_388_608];
        exact.push(b'\n');
        let mut r_exact = BufReader::new(std::io::Cursor::new(exact));
        let mut buf = Vec::new();
        match read_bounded_line(&mut r_exact, &mut buf) {
            BoundedLine::Line(s) => assert_eq!(s.len(), 8_388_608),
            other => panic!("expected Line for exact 8_388_608 bytes, got {other:?}"),
        }
        assert!(buf.capacity() <= 8_388_608 + 1);

        // 8_388_609 bytes + \n fails immediately as Oversize.
        let mut over = vec![b'b'; 8_388_609];
        over.push(b'\n');
        let mut r_over = BufReader::new(std::io::Cursor::new(over));
        buf.clear();
        assert_eq!(
            read_bounded_line(&mut r_over, &mut buf),
            BoundedLine::Oversize
        );
        assert!(buf.capacity() <= 8_388_608 + 1);

        // Unterminated 64 MiB stream stops near 8_388_609 without reading the rest.
        struct HugeZeroReader {
            remaining: usize,
            total_read: usize,
        }
        impl Read for HugeZeroReader {
            fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
                if self.remaining == 0 {
                    return Ok(0);
                }
                let n = out.len().min(self.remaining);
                for b in &mut out[..n] {
                    *b = b'x';
                }
                self.remaining -= n;
                self.total_read += n;
                Ok(n)
            }
        }
        let chunk_reader = HugeZeroReader {
            remaining: 64 * 1024 * 1024,
            total_read: 0,
        };
        let mut br = BufReader::with_capacity(8192, chunk_reader);
        let mut fresh_buf = Vec::new();
        assert_eq!(
            read_bounded_line(&mut br, &mut fresh_buf),
            BoundedLine::Oversize
        );
        assert!(
            br.get_ref().total_read <= 8_388_609 + 8192,
            "reader consumed too much: {}",
            br.get_ref().total_read
        );
        assert!(
            fresh_buf.capacity() <= 8_388_609,
            "buffer capacity exceeded bound: {}",
            fresh_buf.capacity()
        );

        // Non-UTF-8 returns InvalidUtf8; unterminated followed by EOF returns Eof.
        let mut bad_utf8 = BufReader::new(std::io::Cursor::new(vec![0xff, 0xfe, b'\n']));
        assert_eq!(
            read_bounded_line(&mut bad_utf8, &mut fresh_buf),
            BoundedLine::InvalidUtf8
        );
        let mut partial_eof = BufReader::new(std::io::Cursor::new(b"{\"partial\":true".to_vec()));
        assert_eq!(
            read_bounded_line(&mut partial_eof, &mut fresh_buf),
            BoundedLine::Eof
        );

        // Killed mutation check: request_with_deadline / reader path must never use read_line.
        let src = include_str!("launcher.rs");
        let prod_end = src.find("#[cfg(test)]\nmod tests").unwrap();
        assert!(
            !src[..prod_end].contains(".read_line("),
            "production code must use read_bounded_line, never BufRead::read_line"
        );
    }

    #[cfg(unix)]
    #[test]
    fn handshake_and_request_preserve_notifications_and_ignore_late_replies_s2_3_3b() {
        let tmp = std::env::temp_dir().join(format!("madc-s2-3b-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let listener = UnixListener::bind(&tmp).unwrap();
        let peer = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut writer = stream.try_clone().unwrap();
            let mut reader = BufReader::new(stream);
            let mut lbuf = Vec::new();
            // Read initialize
            let BoundedLine::Line(req1) = read_bounded_line(&mut reader, &mut lbuf) else {
                panic!("expected init req");
            };
            let v1: Value = serde_json::from_str(&req1).unwrap();
            // Send a room/updated BEFORE replying to initialize (§2.3 / L2)
            writeln!(
                writer,
                "{}",
                json!({"method":"room/updated","params":{"reason":"thread","threadId":"thr_hs"}})
            )
            .unwrap();
            writeln!(
                writer,
                "{}",
                json!({"id": v1["id"], "result": {"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})
            )
            .unwrap();
            writer.flush().unwrap();

            // Read second RPC (seat/list)
            let BoundedLine::Line(req2) = read_bounded_line(&mut reader, &mut lbuf) else {
                panic!("expected seat/list req");
            };
            let v2: Value = serde_json::from_str(&req2).unwrap();
            // Send late reply for wrong id 999 + turn/started + item/agentMessage/delta + real reply
            writeln!(writer, "{}", json!({"id": 999, "result": {}})).unwrap();
            writeln!(
                writer,
                "{}",
                json!({"method":"turn/started","params":{"turn":{"id":"turn_1","threadId":"thr_hs","status":"inProgress","items":[],"error":null,"startedAt":100,"completedAt":null}}})
            )
            .unwrap();
            writeln!(
                writer,
                "{}",
                json!({"method":"item/agentMessage/delta","params":{"threadId":"thr_hs","turnId":"turn_1","itemId":"item_1","delta":"hi"}})
            )
            .unwrap();
            writeln!(writer, "{}", json!({"id": v2["id"], "result": {"data": []}})).unwrap();
            writer.flush().unwrap();

            // Read third RPC (room/inspect) that receives only notification and times out
            let BoundedLine::Line(_) = read_bounded_line(&mut reader, &mut lbuf) else {
                panic!("expected room/inspect req");
            };
            writeln!(
                writer,
                "{}",
                json!({"method":"room/updated","params":{"reason":"turn","threadId":"thr_hs"}})
            )
            .unwrap();
            writer.flush().unwrap();
            thread::sleep(Duration::from_millis(350));
        });

        #[derive(Default)]
        struct CaptureSink {
            events: Mutex<Vec<Value>>,
        }
        impl EventSink for CaptureSink {
            fn emit_engine_event(&self, payload: Value) -> Result<(), String> {
                self.events.lock().unwrap().push(payload);
                Ok(())
            }
            fn emit_quit_requested(&self, _payload: Value) -> Result<(), String> {
                Ok(())
            }
        }
        let sink = Arc::new(CaptureSink::default());
        let client = SocketClient::connect_existing_with_sink(
            tmp.to_str().unwrap(),
            Arc::clone(&sink) as Arc<dyn EventSink>,
        )
        .expect("connect must succeed with staged notification");

        let res = client
            .request("seat/list", json!({}))
            .expect("seat/list succeeds");
        assert_eq!(res, json!({"data": []}));
        assert_eq!(client.late_reply_count(), 1);
        assert_eq!(client.discarded_notification_count(), 1);

        let timeout_err = client
            .request_with_deadline(
                "room/inspect",
                json!({}),
                Instant::now() + Duration::from_millis(120),
            )
            .expect_err("expected timeout with no matching reply");
        assert!(
            timeout_err.contains("timed out") || timeout_err.contains("failed"),
            "got: {timeout_err}"
        );
        let wait_deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < wait_deadline {
            if sink.events.lock().unwrap().len() >= 3 {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let evs = sink.events.lock().unwrap();
        assert!(
            evs.len() >= 3 && evs.len() <= 4,
            "staged + in-flight + pre-timeout notifications (plus optional trailing eof) must emit, got {evs:?}"
        );
        assert_eq!(evs[0]["method"], "room/updated");
        assert_eq!(evs[0]["seq"], 1);
        assert_eq!(evs[1]["method"], "turn/started");
        assert_eq!(evs[1]["seq"], 2);
        assert_eq!(evs[2]["method"], "room/updated");
        assert_eq!(evs[2]["seq"], 3);
        if evs.len() == 4 {
            assert_eq!(evs[3]["method"], "madc/transport-closed");
            assert_eq!(evs[3]["seq"], 4);
        }
        drop(evs);
        peer.join().unwrap();
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn notifications_frames_and_drop_limiter_match_s3_2_1_f10_7g_7h_4b() {
        // F2 invalid frames
        assert!(matches!(classify_incoming_frame("not json"), FrameClass::InvalidFrame(_)));
        assert!(matches!(classify_incoming_frame("[]"), FrameClass::InvalidFrame(_)));
        assert!(matches!(classify_incoming_frame("{\"id\":1,\"method\":\"x\"}"), FrameClass::InvalidFrame(_)));
        assert!(matches!(classify_incoming_frame("{}"), FrameClass::InvalidFrame(_)));

        // F10 (7h): madc/* is UnknownNotification, never Forwardable
        for m in ["madc/transport-closed", "madc/events-dropped", "madc/anything"] {
            assert_eq!(
                validate_notification(m, &json!({"reason": "eof", "count": 1})),
                NotificationVerdict::UnknownNotification,
                "F10 failed for {m}"
            );
        }

        // Discarded notifications (§3.2)
        assert_eq!(
            validate_notification("item/started", &json!({})),
            NotificationVerdict::Discard
        );
        assert_eq!(
            validate_notification("item/agentMessage/delta", &json!({})),
            NotificationVerdict::Discard
        );

        // Shape table §3.2.1 (a)-(e)
        assert!(matches!(
            validate_notification("room/updated", &json!({"reason":"turn","threadId":"thr_1"})),
            NotificationVerdict::Forwardable { .. }
        ));
        assert_eq!(
            validate_notification("room/updated", &json!({"reason":"bogus","threadId":"thr_1"})),
            NotificationVerdict::InvalidNotification { terminal: false }
        );

        // turn/started only accepts inProgress and finite startedAt
        for bad in ["completed", "failed", "interrupted"] {
            assert_eq!(
                validate_notification("turn/started", &json!({"turn":{"id":"turn_1","threadId":"thr_1","status":bad,"items":[],"error":null,"startedAt":1,"completedAt":null}})),
                NotificationVerdict::InvalidNotification { terminal: false }
            );
        }
        assert_eq!(
            validate_notification("turn/started", &json!({"turn":{"id":"turn_1","threadId":"thr_1","status":"inProgress","items":[],"error":null,"completedAt":null}})),
            NotificationVerdict::InvalidNotification { terminal: false }
        );

        // turn/completed invalid is TERMINAL F2 (invalid-frame)
        for bad_turn in [
            json!({"id":"turn_1","threadId":"thr_1","status":"inProgress","items":[],"error":null,"startedAt":1,"completedAt":2}),
            json!({"id":"turn_1","threadId":"thr_1","status":"failed","items":[],"error":null,"startedAt":1,"completedAt":2}),
            json!({"id":"turn_1","threadId":"thr_1","status":"completed","items":[],"error":{"code":1,"message":"x"},"startedAt":1,"completedAt":2}),
            json!({"id":"turn_1","threadId":"thr_1","status":"completed","items":[],"error":null,"completedAt":2}),
        ] {
            assert_eq!(
                validate_notification("turn/completed", &json!({"turn": bad_turn})),
                NotificationVerdict::InvalidNotification { terminal: true }
            );
        }

        // item/completed: inProgress fails (non-terminal F4); failed passes (#finishTurn); empty servedModel strings pass; toolCall arguments:null passes; missing arguments fails
        assert_eq!(
            validate_notification("item/completed", &json!({"threadId":"thr_1","turnId":"turn_1","item":{"id":"it_1","kind":"agentMessage","status":"inProgress","text":"x"}})),
            NotificationVerdict::InvalidNotification { terminal: false }
        );
        assert!(matches!(
            validate_notification("item/completed", &json!({"threadId":"thr_1","turnId":"turn_1","item":{"id":"it_1","kind":"agentMessage","status":"failed","text":"x","extraKey":true}})),
            NotificationVerdict::Forwardable { .. }
        ));
        assert!(matches!(
            validate_notification("item/completed", &json!({"threadId":"thr_1","turnId":"turn_1","item":{"id":"it_2","kind":"toolCall","status":"completed","name":"t","arguments":null}})),
            NotificationVerdict::Forwardable { .. }
        ));
        assert_eq!(
            validate_notification("item/completed", &json!({"threadId":"thr_1","turnId":"turn_1","item":{"id":"it_2","kind":"toolCall","status":"completed","name":"t"}})),
            NotificationVerdict::InvalidNotification { terminal: false }
        );
        assert!(matches!(
            validate_notification("item/completed", &json!({"threadId":"thr_1","turnId":"turn_1","item":{"id":"it_3","kind":"servedModel","status":"completed","requestedModel":"","servedModel":"","backing":"","providerId":"","lane":"allowed-direct","mode":"headless","fallbackFrom":null,"vendorReported":false}})),
            NotificationVerdict::Forwardable { .. }
        ));
        assert_eq!(
            validate_notification("item/completed", &json!({"threadId":"thr_1","turnId":"turn_1","item":{"id":"it_3","kind":"servedModel","status":"completed","requestedModel":"","servedModel":"","backing":"","providerId":"","lane":"bogus","mode":"headless","fallbackFrom":null,"vendorReported":"yes"}})),
            NotificationVerdict::InvalidNotification { terminal: false }
        );

        // (7g) 1-second rate limiter per reason
        let t0 = Instant::now();
        let mut rl = DropRateLimiter::default();
        assert_eq!(rl.record_drop("unknown-notification", t0), Some(("unknown-notification", 1)));
        assert_eq!(rl.record_drop("unknown-notification", t0 + Duration::from_millis(200)), None);
        assert_eq!(rl.record_drop("unknown-notification", t0 + Duration::from_millis(800)), None);
        // Different reason emits independently
        assert_eq!(rl.record_drop("invalid-notification", t0 + Duration::from_millis(850)), Some(("invalid-notification", 1)));
        assert_eq!(rl.record_drop("unknown-notification", t0 + Duration::from_millis(1000)), Some(("unknown-notification", 3)));
    }

    #[test]
    fn rpc_result_validators_cover_7i_7k_7l_7m_7n_7o_7p_7q_and_7s_replay() {
        let h64_0 = GENESIS_HASH_ZEROS;
        let h64_1 = "a".repeat(64);
        let h64_2 = "b".repeat(64);
        let h64_3 = "c".repeat(64);
        let h64_4 = "d".repeat(64);
        let sha40 = "e".repeat(40);

        // (7o) initialize
        assert!(validate_initialize_result(&json!({"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}})).is_ok());
        for bad_init in [
            json!("str"),
            json!({}),
            json!({"protocolVersion":"madc-m1/2","serverInfo":{"name":"madc-engine","version":"0.0.0"}}),
            json!({"protocolVersion":1,"serverInfo":{"name":"madc-engine","version":"0.0.0"}}),
            json!({"protocolVersion":"madc-m1/1"}),
            json!({"protocolVersion":"madc-m1/1","serverInfo":"bad"}),
            json!({"protocolVersion":"madc-m1/1","serverInfo":{"version":"0.0.0"}}),
            json!({"protocolVersion":"madc-m1/1","serverInfo":{"name":"other-engine","version":"0.0.0"}}),
            json!({"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine"}}),
            json!({"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":123}}),
        ] {
            assert!(validate_initialize_result(&bad_init).is_err(), "expected err for {bad_init}");
        }

        // (7i) turn/start result
        let ts_params = json!({"threadId":"thr_1","input":[{"type":"text","text":"go"}]});
        assert!(validate_rpc_result("turn/start", &ts_params, &json!({"turn":{"id":"turn_1","threadId":"thr_1","status":"inProgress","items":[],"error":null,"startedAt":10,"completedAt":null}})));
        for bad_ts in [
            json!({"turn":{"id":"turn_1","threadId":"thr_other","status":"inProgress","items":[],"error":null,"startedAt":10,"completedAt":null}}),
            json!({"turn":{"id":"turn_1","threadId":"thr_1","status":"completed","items":[],"error":null,"startedAt":10,"completedAt":null}}),
            json!({"turn":{"id":"turn_1","threadId":"thr_1","status":"failed","items":[],"error":null,"startedAt":10,"completedAt":null}}),
            json!({"turn":{"id":"turn_1","threadId":"thr_1","status":"interrupted","items":[],"error":null,"startedAt":10,"completedAt":null}}),
            json!({"turn":{"id":"turn_1","threadId":"thr_1","status":"inProgress","items":[],"error":null,"completedAt":null}}),
            json!({"turn":{"id":"turn_1","threadId":"thr_1","status":"inProgress","items":"nope","error":null,"startedAt":10,"completedAt":null}}),
        ] {
            assert!(!validate_rpc_result("turn/start", &ts_params, &bad_ts), "expected false for {bad_ts}");
        }

        // (7k) thread/start result
        assert!(validate_rpc_result("thread/start", &json!({}), &json!({"thread":{"id":"thr_1","seatId":"madc-default","cwd":null,"createdAt":1,"updatedAt":1,"status":"idle","preview":""}})));
        for bad_thr in [
            json!({"thread":{"seatId":"madc-default","cwd":null,"createdAt":1,"updatedAt":1,"status":"idle","preview":""}}),
            json!({"thread":{"id":"thr_1","seatId":"madc-default","cwd":null,"createdAt":1,"updatedAt":1,"status":"active","preview":""}}),
            json!({"thread":{"id":"thr_1","seatId":"madc-default","cwd":null,"createdAt":1,"updatedAt":1,"status":"closed","preview":""}}),
            json!({"thread":{"id":"thr_1","seatId":"other","cwd":null,"createdAt":1,"updatedAt":1,"status":"idle","preview":""}}),
            json!({"thread":{"id":"thr_1","seatId":"madc-default","cwd":null,"createdAt":"bad","updatedAt":1,"status":"idle","preview":""}}),
        ] {
            assert!(!validate_rpc_result("thread/start", &json!({}), &bad_thr));
        }

        // (7l) seat/list result
        assert!(validate_rpc_result("seat/list", &json!({}), &json!({
            "data": [
                {"id":"v1-seat","ok":true,"path":"/s/v1.json","version":1,"displayName":null,"role":"r","pinnedModel":"m","preferredBacking":"b","fallbacks":[],"memory":{"mode":"in-session"},"tools":{"deny":[]},"policy":{"headlessOk":true},"warnings":[]},
                {"id":"bad","ok":false,"path":"/s/bad.json","code":-32006,"issues":[]}
            ]
        })));
        assert!(!validate_rpc_result("seat/list", &json!({}), &json!({"data":[{"id":"bad id","ok":false,"path":"/x","code":-1,"issues":[]}]})));
        assert!(!validate_rpc_result("seat/list", &json!({}), &json!({"data":[{"id":"a","ok":true,"path":"/x","version":2,"displayName":"A","role":"r","pinnedModel":"m","preferredBacking":"b","fallbacks":[],"memory":{"mode":"in-session"},"tools":{"deny":[]},"policy":{},"warnings":[]}]})));
        assert!(!validate_rpc_result("seat/list", &json!({}), &json!({"data":[{"id":"a","ok":false,"path":"/x","code":-1,"issues":"nope"}]})));

        // (7q) turn/interrupt
        assert!(validate_rpc_result("turn/interrupt", &json!({}), &json!({})));
        for bad_int in [json!({"ok":true}), json!(null), json!([]), json!("ok")] {
            assert!(!validate_rpc_result("turn/interrupt", &json!({}), &bad_int));
        }

        // (7p) session/search
        assert!(validate_rpc_result("session/search", &json!({}), &json!({"matches":[]})));
        assert!(validate_rpc_result("session/search", &json!({}), &json!({"matches":[
            {"threadId":"thr_1","seatId":"madc-default","seq":0,"hash":h64_1,"ts":1,"type":"item","snippet":""},
            {"threadId":"thr_2","seatId":"madc-default","seq":1,"hash":h64_2,"ts":2,"type":"future.event.kind","snippet":"hi"}
        ]})));
        let too_many: Vec<Value> = (0..201).map(|i| json!({"threadId":"thr_1","seatId":"s","seq":i,"hash":h64_1,"ts":1,"type":"item","snippet":""})).collect();
        assert!(!validate_rpc_result("session/search", &json!({}), &json!({"matches": too_many})));
        assert!(!validate_rpc_result("session/search", &json!({}), &json!({"matches":[{"threadId":"thr_1","seatId":"s","seq":-1,"hash":h64_1,"ts":1,"type":"item","snippet":""}]})));
        assert!(!validate_rpc_result("session/search", &json!({}), &json!({"matches":[{"threadId":"thr_1","seatId":"s","seq":1,"hash":h64_1,"ts":1,"type":"","snippet":""}]})));

        // (7m) session/read valid v1, chainOk:false, null open worktree, and full 13-kind v2
        assert!(validate_session_read_result(&json!({"threadId":"thr_1","chainOk":false,"events":[]}), "thr_1"));
        assert!(!validate_session_read_result(&json!({"threadId":"thr_1","chainOk":true,"events":[]}), "thr_1"));
        assert!(!validate_session_read_result(&json!({"threadId":"thr_1","chainOk":false,"events":[{"v":1}]}), "thr_1"));

        let v1_chain = json!({
            "threadId": "thr_v1",
            "chainOk": true,
            "events": [
                {"v":1,"seq":0,"ts":1,"type":"session.open","threadId":"thr_v1","seatId":"s1","prevHash":h64_0,"hash":h64_1,"payload":{"cwd":null,"backing":"b","providerId":"p","pinnedModel":"m"}},
                {"v":1,"seq":1,"ts":2,"type":"turn.start","threadId":"thr_v1","seatId":"s1","prevHash":h64_1,"hash":h64_2,"payload":{"turnId":"t1","inputText":"hi"}},
                {"v":1,"seq":2,"ts":3,"type":"session.close","threadId":"thr_v1","seatId":"s1","prevHash":h64_2,"hash":h64_3,"payload":{"reason":"shutdown"}}
            ]
        });
        assert!(validate_session_read_result(&v1_chain, "thr_v1"));

        let mk_ev = |seq: u64, typ: &str, prev: &str, h: &str, payload: Value| -> Value {
            json!({"v":1,"seq":seq,"ts":100+seq,"type":typ,"threadId":"thr_v2","seatId":"s2","prevHash":prev,"hash":h,"payload":payload})
        };
        let hashes: Vec<String> = (0..=13).map(|i| format!("{:064x}", i + 1)).collect();
        let v2_all13 = json!({
            "threadId": "thr_v2",
            "chainOk": true,
            "events": [
                mk_ev(0, "session.open", h64_0, &hashes[0], json!({"cwd":"/repo","backing":"b","providerId":"p","pinnedModel":"m","handoff":null,"worktree":{"topLevel":"/repo","remote":null,"head":sha40}})),
                mk_ev(1, "turn.start", &hashes[0], &hashes[1], json!({"turnId":"t1","inputText":"go","mode":"headless","presence":"absent","briefServed":{"handoffId":"ho_1","sourceSeq":0,"sourceHash":h64_1}})),
                mk_ev(2, "item", &hashes[1], &hashes[2], json!({"turnId":"t1","item":{"id":"it1","kind":"userMessage","status":"completed","content":[{"type":"text","text":"go"}]}})),
                mk_ev(3, "servedModel", &hashes[2], &hashes[3], json!({"turnId":"t1","requestedModel":"","servedModel":"","backing":"","providerId":"","lane":"allowed-direct","mode":"headless","fallbackFrom":null,"vendorReported":false})),
                mk_ev(4, "fallback.rejected", &hashes[3], &hashes[4], json!({"turnId":"t1","candidate":"c","assignedLane":{"status":"allowed-direct","credentialClass":"api"},"candidateLane":{"status":"forbidden","credentialClass":"none"},"reason":"fallback-lane-mismatch"})),
                mk_ev(5, "repo.decision", &hashes[4], &hashes[5], json!({"turnId":"t1","providerId":"p","remote":null,"topLevel":"/repo","decision":"allow","reason":"repo-allowed"})),
                mk_ev(6, "turn.end", &hashes[5], &hashes[6], json!({"turnId":"t1","status":"failed","error":{"code":-32007,"message":"denied"}})),
                mk_ev(7, "handoff.out", &hashes[6], &hashes[7], json!({"handoffId":"ho_1","turnId":null,"targetSeatId":"s3","brief":"take over"})),
                mk_ev(8, "handoff.link", &hashes[7], &hashes[8], json!({"handoffId":"ho_1","targetThreadId":"thr_t","targetSeatId":"s3","targetGenesisHash":h64_4})),
                mk_ev(9, "handoff.aborted", &hashes[8], &hashes[9], json!({"handoffId":"ho_2","reason":"interrupted","error":null})),
                mk_ev(10, "founderDecision", &hashes[9], &hashes[10], json!({"decisionId":"dec_1","turnId":"t1","question":"Q?","recommendedDefault":"A","evidenceRefs":[{"kind":"git","sha":sha40,"remote":null},{"kind":"session","path":"sessions/thr_v2.jsonl","seq":0,"hash":&hashes[0]}]})),
                mk_ev(11, "founderDecision.resolved", &hashes[10], &hashes[11], json!({"decisionId":"dec_1","decisionSeq":10,"decisionHash":&hashes[10],"outcome":"accepted-default","resolution":"A"})),
                mk_ev(12, "session.close", &hashes[11], &hashes[12], json!({"reason":"done","worktree":{"topLevel":"/repo","remote":null,"head":null}})),
            ]
        });
        assert!(validate_session_read_result(&v2_all13, "thr_v2"), "full 13-kind v2 chain must pass");

        // Targeted refused mutations for (7m)
        assert!(!validate_session_read_result(&v2_all13, "thr_other"));
        for drop_key in ["v","seq","ts","type","threadId","seatId","prevHash","hash","payload"] {
            let mut m = v1_chain.clone();
            m["events"][0].as_object_mut().unwrap().remove(drop_key);
            assert!(!validate_session_read_result(&m, "thr_v1"), "missing envelope key {drop_key} must fail");
        }
        let mut extra_env = v1_chain.clone();
        extra_env["events"][0]["extra"] = json!(1);
        assert!(!validate_session_read_result(&extra_env, "thr_v1"));
        let mut bad_prev = v1_chain.clone();
        bad_prev["events"][1]["prevHash"] = json!(h64_4);
        assert!(!validate_session_read_result(&bad_prev, "thr_v1"));
        let mut reserved_kind = v1_chain.clone();
        reserved_kind["events"][1]["type"] = json!("memory.write");
        assert!(!validate_session_read_result(&reserved_kind, "thr_v1"));
        let mut close_mismatch = v2_all13.clone();
        close_mismatch["events"][12]["payload"]["worktree"]["topLevel"] = json!("/other");
        assert!(!validate_session_read_result(&close_mismatch, "thr_v2"));
        let mut bad_fd = v2_all13.clone();
        bad_fd["events"][10]["payload"]["evidenceRefs"] = json!([]);
        assert!(!validate_session_read_result(&bad_fd, "thr_v2"));

        // (7n) room/inspect valid empty + mixed room & key refused fixtures
        assert!(validate_room_inspect_result(&json!({"room":{"home":"/h","threads":[],"counts":{"threads":0,"pass":0,"warn":0,"fail":0,"openDecisions":0}}})));
        let mixed_room = json!({"room":{
            "home":"/h",
            "counts":{"threads":3,"pass":1,"warn":1,"fail":1,"openDecisions":1},
            "threads":[
                {"threadId":"thr_a","path":"/h/sessions/thr_a.jsonl","seatId":"s1","level":"pass","chain":{"ok":true},"handoff":{"inbound":null,"outboundCount":0,"oneWay":false},"worktree":{"open":{"topLevel":"/repo","remote":null,"head":sha40},"close":{"topLevel":"/repo","remote":null,"head":null},"missing":false},"openDecisions":[],"findings":[]},
                {"threadId":"thr_b","path":"/h/sessions/thr_b.jsonl","seatId":"s1","level":"warn","chain":{"ok":true},"handoff":{"inbound":{"sourceThreadId":"thr_a","sourceSeatId":"s1","handoffId":"ho_1","sourceSeq":1,"sourceHash":h64_1},"outboundCount":2,"oneWay":true},"worktree":{"open":null,"close":null,"missing":true},"openDecisions":[{"threadId":"thr_b","seatId":"s1","seq":2,"hash":h64_2,"ts":5,"decisionId":"dec_1","turnId":"t1","question":"Q","recommendedDefault":"Y","evidenceRefs":[{"kind":"git","sha":sha40,"remote":null}]}],"findings":[{"level":"warn","code":"worktree-head-unreadable","detail":"missing"}]},
                {"threadId":"thr_c","path":"/h/sessions/thr_c.jsonl","seatId":null,"level":"fail","chain":{"ok":false,"line":3,"reason":"bad","kind":"integrity"},"handoff":{"inbound":null,"outboundCount":0,"oneWay":false},"worktree":{"open":null,"close":null,"missing":false},"openDecisions":[],"findings":[{"level":"fail","code":"integrity","detail":"bad"}]}
            ]
        }});
        assert!(validate_room_inspect_result(&mixed_room));
        let mut bad_counts = mixed_room.clone();
        bad_counts["room"]["counts"]["pass"] = json!(2);
        assert!(!validate_room_inspect_result(&bad_counts));
        let mut bad_wt = mixed_room.clone();
        bad_wt["room"]["threads"][0]["worktree"]["open"]["head"] = json!("1234");
        assert!(!validate_room_inspect_result(&bad_wt));
        let mut out_of_order = mixed_room.clone();
        out_of_order["room"]["threads"].as_array_mut().unwrap().swap(0, 1);
        assert!(!validate_room_inspect_result(&out_of_order));

        // (7s) Replay captured real engine output from commit 870c1f7e
        let raw_fixtures = include_str!("../../../../docs/plan/fixtures/m3-a4-closed-checks-870c1f7e/fixtures.json");
        let fx: Value = serde_json::from_str(raw_fixtures).expect("parse captured fixtures.json");
        assert!(validate_initialize_result(&fx["rpcs"]["initialize"]).is_ok());
        assert!(validate_rpc_result("seat/list", &json!({}), &fx["rpcs"]["seatList"]));
        assert!(validate_rpc_result("thread/start", &fx["rpcs"]["threadStart"]["params"], &fx["rpcs"]["threadStart"]["result"]));
        assert!(validate_rpc_result("turn/start", &json!({"threadId": fx["rpcs"]["turnStart"]["threadId"]}), &fx["rpcs"]["turnStart"]["result"]));
        assert!(validate_rpc_result("turn/interrupt", &json!({}), &fx["rpcs"]["turnInterrupt"]));
        assert!(validate_rpc_result("session/read", &json!({"threadId": fx["rpcs"]["sessionRead"]["threadId"]}), &fx["rpcs"]["sessionRead"]["result"]));
        assert!(validate_rpc_result("session/search", &json!({}), &fx["rpcs"]["sessionSearch"]));
        assert!(validate_rpc_result("room/inspect", &json!({}), &fx["rpcs"]["roomInspect"]));

        let notifs = fx["notifications"].as_array().expect("notifications array");
        assert!(!notifs.is_empty());
        let mut saw_failed_item_completed = false;
        let mut saw_discarded = false;
        for n in notifs {
            let m = n["method"].as_str().unwrap();
            let p = &n["params"];
            match validate_notification(m, p) {
                NotificationVerdict::Forwardable { .. } => {
                    if m == "item/completed" && p["item"]["status"].as_str() == Some("failed") {
                        saw_failed_item_completed = true;
                    }
                }
                NotificationVerdict::Discard => saw_discarded = true,
                other => panic!("unexpected verdict for captured {m}: {other:?}"),
            }
        }
        assert!(saw_failed_item_completed, "fixture must include #finishTurn item/completed status=failed");
        assert!(saw_discarded, "fixture must include discarded item/started or delta");
    }

    #[derive(Default)]
    struct TestSink {
        engine_events: Mutex<Vec<(Option<LifecyclePhase>, Value)>>,
        quit_events: Mutex<Vec<Value>>,
        assert_owner_locked: Mutex<Option<Arc<Mutex<ClientOwner>>>>,
        stall_once: Mutex<Option<(mpsc::SyncSender<()>, mpsc::Receiver<()>)>>,
    }

    impl EventSink for TestSink {
        fn emit_engine_event(&self, payload: Value) -> Result<(), String> {
            let phase_snap = self.assert_owner_locked.lock().unwrap().as_ref().map(|arc| {
                // Verify owner mutex is held by caller (non-reentrant try_lock must fail).
                assert!(arc.try_lock().is_err(), "L1 violation: emit started without holding owner!");
                // Return current phase sentinel for L5 check via payload inspection fallback
                LifecyclePhase::Open
            });
            if let Some((tx, rx)) = self.stall_once.lock().unwrap().take() {
                let _ = tx.send(());
                let _ = rx.recv_timeout(Duration::from_secs(2));
            }
            self.engine_events.lock().unwrap().push((phase_snap, payload));
            Ok(())
        }
        fn emit_quit_requested(&self, payload: Value) -> Result<(), String> {
            self.quit_events.lock().unwrap().push(payload);
            Ok(())
        }
    }

    #[cfg(unix)]
    #[test]
    fn connection_info_serializes_connection_epoch_and_events_match_epoch_s3_5() {
        let info = ConnectionInfo {
            socket_path: "/tmp/s.sock".to_string(),
            reused_existing: false,
            protocol_version: PROTOCOL_VERSION.to_string(),
            server_name: "madc-engine".to_string(),
            server_version: "0.0.0".to_string(),
            cold_start_ms: 10,
            connection_epoch: 42,
        };
        let v = serde_json::to_value(&info).unwrap();
        let obj = v.as_object().unwrap();
        assert_eq!(obj.get("connectionEpoch").and_then(|x| x.as_u64()), Some(42));
        assert!(!obj.contains_key("connection_epoch"), "must not emit snake_case key");

        let e1 = ClientOwner::new(NEXT_EPOCH.fetch_add(1, Ordering::Relaxed)).epoch;
        let e2 = ClientOwner::new(NEXT_EPOCH.fetch_add(1, Ordering::Relaxed)).epoch;
        assert!(e2 > e1, "sequential epochs must increase");
    }

    #[test]
    fn owner_randomized_10k_schedule_preserves_l1_l3_l4_l5_l6_l10_t_l1() {
        // T-L1: 10,000-seed randomized interleaving over ClientOwner operations checking L3-L6 + L1 + L10.
        struct L1CheckSink {
            owner: Arc<Mutex<ClientOwner>>,
            engine_events: Mutex<Vec<Value>>,
            quit_events: Mutex<Vec<Value>>,
        }
        impl EventSink for L1CheckSink {
            fn emit_engine_event(&self, payload: Value) -> Result<(), String> {
                assert!(
                    self.owner.try_lock().is_err(),
                    "T-L1 killed mutation: emit started outside owner!"
                );
                self.engine_events.lock().unwrap().push(payload);
                Ok(())
            }
            fn emit_quit_requested(&self, payload: Value) -> Result<(), String> {
                assert!(self.owner.try_lock().is_err());
                self.quit_events.lock().unwrap().push(payload);
                Ok(())
            }
        }

        for seed in 0u64..10_000 {
            let mut rng = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let mut next_u32 = || {
                rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (rng >> 32) as u32
            };

            let owner = Arc::new(Mutex::new(ClientOwner::new(seed + 1)));
            let sink = L1CheckSink {
                owner: Arc::clone(&owner),
                engine_events: Mutex::new(Vec::new()),
                quit_events: Mutex::new(Vec::new()),
            };
            let mut was_published = false;
            let mut exit_started_sim = false;
            let mut turn_counter = 0u64;
            let base_clock = Instant::now();
            let mut fake_ms = 0u64;
            let mut last_quit_req_id = 0u64;

            for _step in 0..20 {
                let op = next_u32() % 11;
                fake_ms += (next_u32() % 2500) as u64;
                let now = base_clock + Duration::from_millis(fake_ms);
                let mut o = owner.lock().unwrap();
                match op {
                    0 => {
                        if matches!(o.phase, LifecyclePhase::Handshake) {
                            o.phase = LifecyclePhase::Open;
                            was_published = true;
                        }
                    }
                    1 => {
                        let _ = o.enqueue_forwardable(
                            "room/updated".to_string(),
                            json!({"reason":"thread","threadId":"thr_1"}),
                        );
                    }
                    2 => {
                        let _ = o.drain_step(&sink);
                    }
                    3 => {
                        let _ = o.enter_terminated("eof");
                    }
                    4 => {
                        let _ = o.close_to_closed("disconnect", &sink);
                    }
                    5 => {
                        if matches!(o.phase, LifecyclePhase::Open) {
                            turn_counter += 1;
                            o.register_pending_turn_start(turn_counter, "thr_1");
                            let tid = format!("turn_{turn_counter}");
                            let _ = o.observe_turn_notification(
                                "turn/started",
                                &json!({"turn":{"id":tid,"threadId":"thr_1","status":"inProgress","items":[],"error":null,"startedAt":1,"completedAt":null}}),
                            );
                            let _ = o.finish_pending_turn_start(turn_counter, "thr_1", Some(&tid));
                        }
                    }
                    6 => {
                        if matches!(o.phase, LifecyclePhase::Open) {
                            let _ = o.observe_turn_notification(
                                "turn/completed",
                                &json!({"turn":{"id":format!("turn_{turn_counter}"),"threadId":"thr_1","status":"completed","items":[],"error":null,"startedAt":1,"completedAt":2}}),
                            );
                        }
                    }
                    7 => {
                        let dec = o.evaluate_close_request_at(exit_started_sim, &sink, now);
                        if dec == CloseDecision::AllowExit {
                            exit_started_sim = true;
                        } else if let CloseDecision::PreventQuitRequested { request_id, .. } = dec {
                            assert!(request_id >= last_quit_req_id, "L10 requestId must not decrease");
                            last_quit_req_id = request_id;
                        }
                    }
                    8 => {
                        let ep = o.epoch;
                        let _ = o.quit_dialog_shown_at(ep, last_quit_req_id, now);
                    }
                    9 => {
                        let ep = o.epoch;
                        let _ = o.ack_quit_at(ep, last_quit_req_id, now);
                    }
                    _ => {
                        let ep = o.epoch;
                        if o.confirm_quit_at(ep, last_quit_req_id, &sink, now) {
                            exit_started_sim = true;
                        }
                    }
                }
                if matches!(o.phase, LifecyclePhase::Terminated { .. } | LifecyclePhase::Closed) {
                    assert_eq!(o.guard_count(), 0);
                    assert!(o.quit_record.is_none());
                    assert!(o.quit_fallback_set_at.is_none());
                    assert!(o.pending.is_empty());
                }
            }
            {
                let mut o = owner.lock().unwrap();
                o.close_to_closed("exit", &sink);
            }
            let evs = sink.engine_events.lock().unwrap();
            if !was_published {
                assert!(evs.is_empty(), "L2 violated: unpublished epoch emitted!");
                assert!(sink.quit_events.lock().unwrap().is_empty());
            } else {
                let terminals: Vec<_> = evs
                    .iter()
                    .filter(|e| e["method"] == "madc/transport-closed")
                    .collect();
                assert_eq!(terminals.len(), 1, "L3 violated on seed {seed}: {evs:?}");
                assert_eq!(evs.last().unwrap()["method"], "madc/transport-closed", "L4 terminal must be last");
                let mut last_seq = 0u64;
                for e in evs.iter() {
                    let s = e["seq"].as_u64().unwrap();
                    assert!(s > last_seq, "L4 seq must strictly increase");
                    assert_eq!(e["epoch"].as_u64().unwrap(), seed + 1);
                    last_seq = s;
                }
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn published_epochs_and_handshake_failure_overflow_match_t_l2() {
        // 1. Handshake failure (protocol mismatch) emits zero events.
        let tmp = std::env::temp_dir().join(format!("madc-tl2-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let listener = UnixListener::bind(&tmp).unwrap();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let peer = thread::spawn(move || {
            let (s1, _) = listener.accept().unwrap();
            let mut w1 = s1.try_clone().unwrap();
            let mut r1 = BufReader::new(s1);
            let mut buf = Vec::new();
            let BoundedLine::Line(line) = read_bounded_line(&mut r1, &mut buf) else { panic!() };
            let req: Value = serde_json::from_str(&line).unwrap();
            writeln!(w1, "{}", json!({"id":req["id"],"result":{"protocolVersion":"madc-m0/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
            let _ = w1.flush();

            // Connection 2: sends 4097 notifications during handshake -> overflow & Closed with zero emits!
            let (s2, _) = listener.accept().unwrap();
            let mut w2 = s2.try_clone().unwrap();
            let mut r2 = BufReader::new(s2);
            let BoundedLine::Line(_) = read_bounded_line(&mut r2, &mut buf) else { panic!() };
            for i in 0..4097 {
                if writeln!(w2, "{}", json!({"method":"room/updated","params":{"reason":"thread","threadId":format!("thr_{i}")}})).is_err() {
                    break;
                }
            }
            let _ = w2.flush();
            let _ = done_rx.recv();
        });

        let sink = Arc::new(TestSink::default());
        let err1 = SocketClient::connect_existing_with_sink(
            tmp.to_str().unwrap(),
            Arc::clone(&sink) as Arc<dyn EventSink>,
        )
        .err()
        .expect("mismatch must fail handshake");
        assert!(err1.contains("protocol version mismatch"));
        assert!(sink.engine_events.lock().unwrap().is_empty(), "F11 emits nothing");

        let err2 = SocketClient::connect_existing_with_sink(
            tmp.to_str().unwrap(),
            Arc::clone(&sink) as Arc<dyn EventSink>,
        )
        .err()
        .expect("4097 notifications during handshake must fail");
        assert!(err2.contains("overflow"), "got: {err2}");
        assert!(sink.engine_events.lock().unwrap().is_empty(), "Handshake overflow emits nothing (L2)");

        let _ = done_tx.send(());
        peer.join().unwrap();
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn terminal_once_ordering_l3_l4_l5_and_1000_rep_barrier_race() {
        // 1000-rep barrier race between reader enter_terminated("eof") and disconnect close_to_closed
        for rep in 0..1000u64 {
            let owner = Arc::new(Mutex::new(ClientOwner::new(rep + 1)));
            {
                let mut o = owner.lock().unwrap();
                o.phase = LifecyclePhase::Open;
                let _ = o.enqueue_forwardable("room/updated".into(), json!({"reason":"thread","threadId":"thr_r"}));
            }
            let sink = Arc::new(TestSink::default());
            *sink.assert_owner_locked.lock().unwrap() = Some(Arc::clone(&owner));

            let barrier = Arc::new(std::sync::Barrier::new(3));
            let o1 = Arc::clone(&owner);
            let b1 = Arc::clone(&barrier);
            let s1 = Arc::clone(&sink);
            let t1 = thread::spawn(move || {
                b1.wait();
                let mut o = o1.lock().unwrap();
                o.enter_terminated("eof");
                while o.drain_step(&*s1).is_some() {}
            });

            let o2 = Arc::clone(&owner);
            let b2 = Arc::clone(&barrier);
            let s2 = Arc::clone(&sink);
            let t2 = thread::spawn(move || {
                b2.wait();
                let mut o = o2.lock().unwrap();
                o.close_to_closed("disconnect", &*s2);
            });

            barrier.wait();
            t1.join().unwrap();
            t2.join().unwrap();

            let evs = sink.engine_events.lock().unwrap();
            let terms: Vec<_> = evs.iter().filter(|(_, p)| p["method"] == "madc/transport-closed").collect();
            assert_eq!(terms.len(), 1, "T-L3 race rep {rep}: expected exactly 1 terminal, got {evs:?}");
            assert_eq!(evs.last().unwrap().1["method"], "madc/transport-closed");
            let count_before = evs.len();
            drop(evs);
            // Second close emits nothing (L3)
            owner.lock().unwrap().close_to_closed("disconnect", &*sink);
            assert_eq!(sink.engine_events.lock().unwrap().len(), count_before);
        }

        // L4 overflow gap + reserved reason preserved on mid-drain disconnect (Copilot 4725865918)
        let owner = Arc::new(Mutex::new(ClientOwner::new(77)));
        let sink = Arc::new(TestSink::default());
        {
            let mut o = owner.lock().unwrap();
            o.phase = LifecyclePhase::Open;
            for i in 0..FORWARD_QUEUE_CAPACITY {
                assert_eq!(
                    o.enqueue_forwardable("room/updated".into(), json!({"reason":"thread","threadId":format!("thr_{i}")})).unwrap(),
                    false
                );
            }
            // 4097th -> consumes seq 4097 (gap) and reserves seq 4098 terminal overflow
            assert_eq!(
                o.enqueue_forwardable("room/updated".into(), json!({"reason":"thread","threadId":"thr_overflow"})).unwrap(),
                true
            );
            assert_eq!(o.phase, LifecyclePhase::Terminated { reason: "overflow", seq: 4098 });
            // Drain 1 ordinary event then close mid-drain with disconnect
            assert_eq!(o.drain_step(&*sink), Some(true));
            o.close_to_closed("disconnect", &*sink);
        }
        let evs = sink.engine_events.lock().unwrap();
        assert_eq!(evs.len(), 2);
        assert_eq!(evs[0].1["seq"], 1);
        assert_eq!(evs[1].1["method"], "madc/transport-closed");
        assert_eq!(evs[1].1["params"]["reason"], "overflow", "must emit reserved overflow reason, not disconnect");
        assert_eq!(evs[1].1["seq"], 4098);
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_wakes_silent_reader_within_2s_and_kills_slow_child_t_l7() {
        let tmp = std::env::temp_dir().join(format!("madc-tl7-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let listener = UnixListener::bind(&tmp).unwrap();
        let hold_tx = Arc::new(Mutex::new(None));
        let hold_c = Arc::clone(&hold_tx);
        let _peer = thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut w = s.try_clone().unwrap();
            let mut r = BufReader::new(s);
            let mut buf = Vec::new();
            let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
            let v: Value = serde_json::from_str(&req).unwrap();
            writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
            let _ = w.flush();
            // Keep server end open silently forever until test ends
            *hold_c.lock().unwrap() = Some((w, r));
        });

        let sink = Arc::new(TestSink::default());
        let client = SocketClient::connect_existing_with_sink(
            tmp.to_str().unwrap(),
            Arc::clone(&sink) as Arc<dyn EventSink>,
        )
        .expect("connect");

        let client_ref = client.clone();
        client.disconnect();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && !client_ref.reader_done() {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(client_ref.reader_done(), "T-L7: shutdown(Shutdown::Both) must wake blocked reader within 2 s");
        // Verify new RPC fails cleanly without touching socket
        assert_eq!(
            client_ref.request("room/inspect", json!({})).unwrap_err(),
            "engine socket closed before response"
        );
        let evs = sink.engine_events.lock().unwrap();
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].1["method"], "madc/transport-closed");
        assert_eq!(evs[0].1["params"]["reason"], "disconnect");
        drop(hold_tx);
        let _ = std::fs::remove_file(&tmp);

        // Real spawn-failure fallback stops/kills child cleanly within caller's deadline
        let child = Command::new("/bin/sh")
            .arg("-c")
            .arg("exec sleep 30")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let child_pid = child.id();
        let shared = SharedChild::new(child);
        let spawned = SpawnedServe {
            child: shared.clone(),
            stdin: None,
            stderr_buf: Arc::new(Mutex::new(String::new())),
            stderr_done: None,
            stderr_thread: None,
            initialized: true,
            skip_drop_stop: false,
        };
        let fail_spawner: StopWorkerSpawner = Arc::new(|_| {
            Err(std::io::Error::new(
                ErrorKind::WouldBlock,
                "injected spawn failure",
            ))
        });
        let stop_arc = Arc::new(Mutex::new(StopState {
            cancel_write: None,
            cancel_stream: None,
            spawned: Some(spawned),
            in_flight: None,
            reader_done: Arc::new(AtomicBool::new(true)),
            hooks: Some(Arc::new(TestStopHooks {
                spawner: Some(fail_spawner),
                ..Default::default()
            })),
        }));
        let t_sf0 = Instant::now();
        stop_child(&stop_arc, t_sf0 + Duration::from_millis(150));
        let sf_elapsed = t_sf0.elapsed();
        assert!(
            sf_elapsed < Duration::from_secs(2),
            "double spawn-failure inline last resort must return promptly without blocking, got {sf_elapsed:?}"
        );
        assert_eq!(shared.kill_count(), 1, "must issue exactly one kill through SharedChild");
        assert!(
            shared.reap_bounded(Duration::from_secs(2)).is_some(),
            "killed child must exit after inline last resort kill()"
        );
        unsafe {
            let rc = libc::kill(child_pid as libc::pid_t, 0);
            assert!(rc != 0, "spawn_fail inline last resort must kill child");
        }
    }

    #[cfg(unix)]
    #[test]
    fn idle_reader_survives_over_10s_without_timeout_and_still_answers_t_l8_7b() {
        let tmp = std::env::temp_dir().join(format!("madc-tl8-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let listener = UnixListener::bind(&tmp).unwrap();
        let peer = thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut w = s.try_clone().unwrap();
            let mut r = BufReader::new(s);
            let mut buf = Vec::new();
            let BoundedLine::Line(req1) = read_bounded_line(&mut r, &mut buf) else { panic!() };
            let v1: Value = serde_json::from_str(&req1).unwrap();
            writeln!(w, "{}", json!({"id":v1["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
            let _ = w.flush();

            // Wait cleanly for room/inspect (arrives after > 10.5s idle)
            let BoundedLine::Line(req2) = read_bounded_line(&mut r, &mut buf) else { panic!() };
            let v2: Value = serde_json::from_str(&req2).unwrap();
            writeln!(w, "{}", json!({"id":v2["id"],"result":{"room":{"home":"/h","threads":[],"counts":{"threads":0,"pass":0,"warn":0,"fail":0,"openDecisions":0}}}})).unwrap();
            let _ = w.flush();
        });

        let sink = Arc::new(TestSink::default());
        let client = SocketClient::connect_existing_with_sink(
            tmp.to_str().unwrap(),
            Arc::clone(&sink) as Arc<dyn EventSink>,
        )
        .expect("connect");

        thread::sleep(Duration::from_millis(10_500));
        assert!(sink.engine_events.lock().unwrap().is_empty(), "idle connection must emit zero events");
        assert!(client.is_open(), "idle connection > 10s must remain Open (L8)");
        let res = client.request("room/inspect", json!({})).expect("room/inspect succeeds after 10.5s idle");
        assert_eq!(res["room"]["counts"]["threads"], 0);
        client.disconnect();
        peer.join().unwrap();
        let _ = std::fs::remove_file(&tmp);

        // Static source check: reader_thread_loop, stop_child, and post-handshake SocketClient methods never re-arm SO_RCVTIMEO.
        let src = include_str!("launcher.rs");
        let after_handshake = src.find("pub fn is_open(&self)").unwrap();
        let tests_start = src.find("#[cfg(test)]\nmod tests").unwrap();
        let reader_start = src.find("fn reader_thread_loop(").unwrap();
        let reader_end = src[reader_start..].find("\n#[cfg(unix)]\nimpl SocketClient").unwrap() + reader_start;
        assert!(
            !src[reader_start..reader_end].contains("set_read_timeout(Some("),
            "L8 violation: reader_thread_loop must NEVER call set_read_timeout(Some(..))"
        );
        assert!(
            !src[after_handshake..tests_start].contains("set_read_timeout(Some("),
            "L8 violation: post-handshake SocketClient/DesktopController must NEVER call set_read_timeout(Some(..))"
        );
    }

    #[cfg(unix)]
    #[test]
    fn desktop_controller_l14_never_returns_stale_or_post_shutdown_client_t_l14() {
        let ctrl = DesktopController::new();
        ctrl.shutting_down.store(true, Ordering::Release);
        let dummy_cfg = LaunchConfig {
            home: PathBuf::from("/tmp/nonexistent-madc-l14"),
            runtime_bin: "node".to_string(),
            engine_entry: PathBuf::from("none"),
        };
        assert_eq!(
            ctrl.connect_engine_blocking(&dummy_cfg, Arc::new(NullEventSink)).unwrap_err(),
            "desktop shutting down"
        );
        assert_eq!(
            ctrl.rpc_request_blocking("room/inspect", json!({})).unwrap_err(),
            "desktop shutting down"
        );

        // Stale Terminated client cached in controller is closed and replaced on next connect
        let tmp = std::env::temp_dir().join(format!("madc-tl14-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let listener = UnixListener::bind(&tmp).unwrap();
        let peer = thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut w = s.try_clone().unwrap();
            let mut r = BufReader::new(s);
            let mut buf = Vec::new();
            let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
            let v: Value = serde_json::from_str(&req).unwrap();
            writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
            let _ = w.flush();
            // Immediately drop peer -> Terminated/Closed
        });

        let ctrl2 = DesktopController::new();
        let sink = Arc::new(TestSink::default());
        let c1 = SocketClient::connect_existing_with_sink(
            tmp.to_str().unwrap(),
            Arc::clone(&sink) as Arc<dyn EventSink>,
        )
        .unwrap();
        let ep1 = c1.info.connection_epoch;
        let c1_check = c1.clone();
        *ctrl2.client.lock().unwrap() = Some(c1);
        peer.join().unwrap();
        let eof_dl = Instant::now() + Duration::from_secs(2);
        while c1_check.is_open() && Instant::now() < eof_dl {
            thread::yield_now();
        }
        assert!(
            !c1_check.is_open(),
            "T-L14: first client must leave Open after peer closes"
        );
        drop(c1_check);

        // Verify direct stale check via connect_or_spawn reusing a real socket path
        let home2 = PathBuf::from(format!("/tmp/madc-tl14h-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home2);
        std::fs::create_dir_all(&home2).unwrap();
        let sock2 = home2.join("engine.sock");
        let l2 = UnixListener::bind(&sock2).unwrap();
        let (p2_done_tx, p2_done_rx) = mpsc::sync_channel::<()>(1);
        let p2 = thread::spawn(move || {
            let (s, _) = l2.accept().unwrap();
            let mut w = s.try_clone().unwrap();
            let mut r = BufReader::new(s);
            let mut buf = Vec::new();
            let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
            let v: Value = serde_json::from_str(&req).unwrap();
            writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
            let _ = w.flush();
            let _ = p2_done_rx.recv_timeout(Duration::from_secs(5));
        });
        let cfg2 = LaunchConfig {
            home: home2.clone(),
            runtime_bin: "node".to_string(),
            engine_entry: PathBuf::from("unused"),
        };
        let info2 = ctrl2
            .connect_engine_blocking(&cfg2, Arc::clone(&sink) as Arc<dyn EventSink>)
            .expect("stale client replaced by live client");
        assert!(info2.connection_epoch > ep1);
        assert!(ctrl2.client.lock().unwrap().as_ref().unwrap().is_open());
        let _ = ctrl2.disconnect_engine_blocking();
        let _ = p2_done_tx.send(());
        p2.join().unwrap();
        let _ = std::fs::remove_dir_all(&home2);
        let _ = std::fs::remove_file(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn close_guard_t_l9_and_6_through_6e_prevent_only_for_admitted_turns() {
        // (6a)-(6e) and (T-L9) over real socket peer
        let tmp = std::env::temp_dir().join(format!("madc-tl9-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let listener = UnixListener::bind(&tmp).unwrap();
        let (hold_req2_tx, hold_req2_rx) = mpsc::sync_channel::<()>(1);
        let (send_late_tx, send_late_rx) = mpsc::sync_channel::<()>(1);
        let (peer_done_tx, peer_done_rx) = mpsc::sync_channel::<()>(1);
        let peer = thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut w = s.try_clone().unwrap();
            let mut r = BufReader::new(s);
            let mut buf = Vec::new();
            // 1. initialize
            let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
            let v: Value = serde_json::from_str(&req).unwrap();
            writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
            w.flush().unwrap();

            // 2. turn/start A (gap: NO turn/started sent yet!) -> (6a)
            let BoundedLine::Line(req1) = read_bounded_line(&mut r, &mut buf) else { panic!() };
            let v1: Value = serde_json::from_str(&req1).unwrap();
            writeln!(w, "{}", json!({"id":v1["id"],"result":{"turn":{"id":"turn_A","threadId":"thr_1","status":"inProgress","items":[],"error":null,"startedAt":10,"completedAt":null}}})).unwrap();
            w.flush().unwrap();

            // 3. turn/start C (6b: answered ONLY after test checks pendingStarts > 0, returns RPC error -> 6c)
            let BoundedLine::Line(req2) = read_bounded_line(&mut r, &mut buf) else { panic!() };
            let v2: Value = serde_json::from_str(&req2).unwrap();
            let _ = hold_req2_rx.recv_timeout(Duration::from_secs(2));
            writeln!(w, "{}", json!({"id":v2["id"],"error":{"code":-32004,"message":"turn already active"}})).unwrap();
            w.flush().unwrap();

            // 4. turn/start D that never replies before client timeout -> late reply sent only
            //    after the client signals timeout over channel (L8: zero sleep synchronization).
            let BoundedLine::Line(req3) = read_bounded_line(&mut r, &mut buf) else { panic!() };
            let v3: Value = serde_json::from_str(&req3).unwrap();
            let _ = send_late_rx.recv_timeout(Duration::from_secs(5));
            let _ = writeln!(w, "{}", json!({"id":v3["id"],"result":{"turn":{"id":"turn_late","threadId":"thr_1","status":"inProgress","items":[],"error":null,"startedAt":20,"completedAt":null}}}));
            let _ = writeln!(w, "{}", json!({"method":"turn/started","params":{"turn":{"id":"turn_late","threadId":"thr_1","status":"inProgress","items":[],"error":null,"startedAt":20,"completedAt":null}}}));
            let _ = w.flush();
            // H-3: keep peer socket open until the test explicitly signals completion (no EOF race).
            let _ = peer_done_rx.recv_timeout(Duration::from_secs(10));
        });

        let sink = Arc::new(TestSink::default());
        let client = SocketClient::connect_existing_with_sink(
            tmp.to_str().unwrap(),
            Arc::clone(&sink) as Arc<dyn EventSink>,
        )
        .unwrap();
        let ctrl = DesktopController::new();
        ctrl.set_client_for_test(client.clone());

        // (6a) turn/start A succeeds with no turn/started sent -> guard == 1
        let _ = ctrl
            .rpc_request_blocking(
                "turn/start",
                json!({"threadId":"thr_1","input":[{"type":"text","text":"a"}]}),
            )
            .unwrap();
        assert_eq!(client.inner.owner.lock().unwrap().guard_count(), 1);
        let t0 = Instant::now();
        let dec = ctrl.handle_close_or_exit_at(&*sink, t0);
        assert!(matches!(dec, CloseDecision::PreventQuitRequested { .. }));
        if let CloseDecision::PreventQuitRequested { epoch, request_id } = dec {
            assert!(ctrl.ack_quit_at(epoch, request_id, t0).accepted);
        }

        // (6d) No double count when turn/started arrives for already-admitted turn_A; un-admitted turn_B ignored!
        {
            let mut o = client.inner.owner.lock().unwrap();
            o.observe_turn_notification("turn/started", &json!({"turn":{"id":"turn_A","threadId":"thr_1","status":"inProgress","items":[],"error":null,"startedAt":10,"completedAt":null}})).unwrap();
            assert_eq!(o.guard_count(), 1, "6d: duplicate turn/started for admitted turn_A counts once");
            o.observe_turn_notification("turn/started", &json!({"turn":{"id":"turn_B","threadId":"thr_1","status":"inProgress","items":[],"error":null,"startedAt":10,"completedAt":null}})).unwrap();
            assert_eq!(o.guard_count(), 1, "T-L9: un-admitted turn_B must not enter guard");
            o.observe_turn_notification("turn/completed", &json!({"turn":{"id":"turn_B","threadId":"thr_1","status":"completed","items":[],"error":null,"startedAt":10,"completedAt":11}})).unwrap();
            assert_eq!(o.guard_count(), 1, "T-L9: turn/completed for B must not remove A");
            o.observe_turn_notification("turn/completed", &json!({"turn":{"id":"turn_A","threadId":"thr_1","status":"completed","items":[],"error":null,"startedAt":10,"completedAt":11}})).unwrap();
            assert_eq!(o.guard_count(), 0, "6c/6d: turn/completed for A returns guard to zero");
        }

        // (6b) turn/start C in flight while close decision runs -> guard == 1; error returns guard to 0 (6c)
        let client_bg = client.clone();
        let rpc_jh = thread::spawn(move || {
            client_bg.request("turn/start", json!({"threadId":"thr_1","input":[{"type":"text","text":"c"}]}))
        });
        let wait_guard = Instant::now() + Duration::from_secs(2);
        while client.inner.owner.lock().unwrap().guard_count() == 0 && Instant::now() < wait_guard {
            thread::yield_now();
        }
        assert_eq!(client.inner.owner.lock().unwrap().guard_count(), 1);
        let _ = hold_req2_tx.send(());
        assert!(rpc_jh.join().unwrap().is_err());
        assert_eq!(client.inner.owner.lock().unwrap().guard_count(), 0, "6c: error leaves guard at 0");

        // (6e, L8) timed-out turn/start decrements pendingStarts; late reply + turn/started signalled
        // deterministically via channel (zero sleep sync) and never admitted into guard.
        let to_err = client
            .request_with_deadline(
                "turn/start",
                json!({"threadId":"thr_1","input":[{"type":"text","text":"late"}]}),
                Instant::now() + Duration::from_millis(80),
            )
            .unwrap_err();
        assert!(to_err.contains("timed out"));
        assert_eq!(client.inner.owner.lock().unwrap().guard_count(), 0);
        let _ = send_late_tx.send(());
        let late_dl = Instant::now() + Duration::from_secs(2);
        while Instant::now() < late_dl
            && (client.late_reply_count() < 1
                || !sink.engine_events.lock().unwrap().iter().any(|(_, v)| {
                    v["method"] == "turn/started" && v["params"]["turn"]["id"] == "turn_late"
                }))
        {
            thread::yield_now();
        }
        assert!(client.late_reply_count() >= 1, "6e: late reply must be processed as late_reply");
        assert!(
            sink.engine_events.lock().unwrap().iter().any(|(_, v)| {
                v["method"] == "turn/started" && v["params"]["turn"]["id"] == "turn_late"
            }),
            "6e: late turn/started must be processed by reader"
        );
        assert_eq!(client.inner.owner.lock().unwrap().guard_count(), 0, "6e: late reply/turn/started never admitted");
        assert!(client.inner.owner.lock().unwrap().pre_id_buffers.is_empty(), "6e: late turn/started inserts no buffer entry");

        // Pre-response turn/started + turn/completed buffered for matching single pending start
        {
            let mut o = client.inner.owner.lock().unwrap();
            o.register_pending_turn_start(700, "thr_buf");
            o.observe_turn_notification("turn/completed", &json!({"turn":{"id":"turn_fast","threadId":"thr_buf","status":"completed","items":[],"error":null,"startedAt":1,"completedAt":2}})).unwrap();
            assert_eq!(o.guard_count(), 1);
            o.finish_pending_turn_start(700, "thr_buf", Some("turn_fast"))
                .expect("fresh turn_fast admitted");
            assert_eq!(o.guard_count(), 0, "buffered turn/completed must reconcile guard to 0 upon admission");
        }

        // 1,000-rep barrier race between finish_pending_turn_start (admitting reply) and close decision
        for _ in 0..1000 {
            let o_arc = Arc::new(Mutex::new(ClientOwner::new(1)));
            {
                let mut o = o_arc.lock().unwrap();
                o.phase = LifecyclePhase::Open;
                o.register_pending_turn_start(701, "thr_r");
            }
            let barrier = Arc::new(std::sync::Barrier::new(3));
            let o1 = Arc::clone(&o_arc);
            let b1 = Arc::clone(&barrier);
            let t1 = thread::spawn(move || {
                b1.wait();
                let _ = o1.lock().unwrap().finish_pending_turn_start(701, "thr_r", Some("turn_r"));
            });
            let o2 = Arc::clone(&o_arc);
            let b2 = Arc::clone(&barrier);
            let s2 = Arc::clone(&sink);
            let t2 = thread::spawn(move || {
                b2.wait();
                o2.lock().unwrap().evaluate_close_request_at(false, &*s2, Instant::now())
            });
            barrier.wait();
            t1.join().unwrap();
            let d = t2.join().unwrap();
            assert!(
                matches!(d, CloseDecision::PreventQuitRequested { .. }),
                "T-L9: close must NEVER see guard 0 across reply admission"
            );
        }

        let _ = ctrl.disconnect_engine_blocking();
        let _ = peer_done_tx.send(());
        peer.join().unwrap();
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn quit_lifecycle_fake_clock_t_l10() {
        #[derive(Default)]
        struct FailQuitSink {
            fail_quit: AtomicBool,
            engine: Mutex<Vec<Value>>,
            quits: Mutex<Vec<Value>>,
        }
        impl EventSink for FailQuitSink {
            fn emit_engine_event(&self, payload: Value) -> Result<(), String> {
                self.engine.lock().unwrap().push(payload);
                Ok(())
            }
            fn emit_quit_requested(&self, payload: Value) -> Result<(), String> {
                if self.fail_quit.load(Ordering::Acquire) {
                    return Err("webview missing".to_string());
                }
                self.quits.lock().unwrap().push(payload);
                Ok(())
            }
        }

        let t0 = Instant::now();
        let sink = FailQuitSink::default();
        let mut o = ClientOwner::new(10);
        o.phase = LifecyclePhase::Open;
        o.in_flight_turn_ids.insert("turn_1".into(), "thr_1".into());

        // 1. Guarded close -> { req1, Outstanding } + 1 emit
        let CloseDecision::PreventQuitRequested { epoch: e1, request_id: r1 } =
            o.evaluate_close_request_at(false, &sink, t0)
        else {
            panic!("expected PreventQuitRequested");
        };
        assert_eq!(e1, 10);
        assert_eq!(sink.quits.lock().unwrap().len(), 1);

        // 2. Second close while Outstanding emits nothing and does not exit
        assert_eq!(
            o.evaluate_close_request_at(false, &sink, t0 + Duration::from_secs(1)),
            CloseDecision::PreventAlreadyPending
        );
        assert_eq!(sink.quits.lock().unwrap().len(), 1);

        // 3. Stale/wrong epoch or wrong id rejected
        assert!(!o.quit_dialog_shown_at(9, r1, t0 + Duration::from_secs(1)));
        assert!(!o.quit_dialog_shown_at(10, r1 - 1, t0 + Duration::from_secs(1)));

        // 4. 3s expiry settles request & sets fallback; late commands return accepted=false; next close exits
        assert!(!o.quit_dialog_shown_at(10, r1, t0 + Duration::from_secs(3)));
        assert!(!o.ack_quit_at(10, r1, t0 + Duration::from_secs(4)));
        assert!(!o.confirm_quit_at(10, r1, &sink, t0 + Duration::from_secs(4)));
        assert_eq!(
            o.evaluate_close_request_at(false, &sink, t0 + Duration::from_secs(4)),
            CloseDecision::AllowExit
        );

        // 5. Reset & test TTL > 30s creates new greater requestId instead of exiting
        let mut o2 = ClientOwner::new(11);
        o2.phase = LifecyclePhase::Open;
        o2.in_flight_turn_ids.insert("turn_2".into(), "thr_1".into());
        let CloseDecision::PreventQuitRequested { request_id: r2a, .. } =
            o2.evaluate_close_request_at(false, &sink, t0)
        else { panic!() };
        // Expire at +3s -> fallback mark set at t0+3s
        assert!(!o2.quit_dialog_shown_at(11, r2a, t0 + Duration::from_secs(3)));
        // At t0 + 34s (31s after fallback set -> > QUIT_FALLBACK_TTL 30s) -> new dialog, NOT AllowExit!
        let CloseDecision::PreventQuitRequested { request_id: r2b, .. } =
            o2.evaluate_close_request_at(false, &sink, t0 + Duration::from_secs(34))
        else {
            panic!("after QUIT_FALLBACK_TTL, must show dialog again");
        };
        assert!(r2b > r2a);
        // Accepting shown cancels 3s bound; second close refocuses same id; ack_quit settles -> greater id
        assert!(o2.quit_dialog_shown_at(11, r2b, t0 + Duration::from_secs(35)));
        assert!(o2.quit_dialog_shown_at(11, r2b, t0 + Duration::from_secs(40)));
        assert_eq!(
            o2.evaluate_close_request_at(false, &sink, t0 + Duration::from_secs(40)),
            CloseDecision::PreventQuitRequested { epoch: 11, request_id: r2b }
        );
        assert!(o2.ack_quit_at(11, r2b, t0 + Duration::from_secs(41)));
        let CloseDecision::PreventQuitRequested { request_id: r2c, .. } =
            o2.evaluate_close_request_at(false, &sink, t0 + Duration::from_secs(42))
        else { panic!() };
        assert!(r2c > r2b);
        assert!(o2.ack_quit_at(11, r2c, t0 + Duration::from_secs(42)));

        // 6. Emit failure -> immediate expiry -> next close allows exit
        sink.fail_quit.store(true, Ordering::Release);
        let CloseDecision::PreventQuitRequested { request_id: r_fail, .. } =
            o2.evaluate_close_request_at(false, &sink, t0 + Duration::from_secs(43))
        else { panic!() };
        assert!(!o2.quit_dialog_shown_at(11, r_fail, t0 + Duration::from_secs(43)));
        assert_eq!(
            o2.evaluate_close_request_at(false, &sink, t0 + Duration::from_secs(44)),
            CloseDecision::AllowExit
        );

        // 7d: after transport-closed terminal, owner guard is 0 & close allows exit
        let mut o3 = ClientOwner::new(12);
        o3.phase = LifecyclePhase::Open;
        o3.in_flight_turn_ids.insert("turn_z".into(), "thr_1".into());
        assert!(o3.enter_terminated("eof"));
        assert_eq!(o3.guard_count(), 0);
        assert_eq!(o3.evaluate_close_request_at(false, &sink, t0), CloseDecision::AllowExit);
    }

    #[cfg(unix)]
    #[test]
    fn bounded_exit_path_wedges_and_l7_thread_checks_t_l13() {
        // 1. Pure order check: exit_started=true AND forced guard>0 still Coalesces (T-L13)
        let sink = Arc::new(TestSink::default());
        let mut o_pure = ClientOwner::new(1);
        o_pure.phase = LifecyclePhase::Open;
        o_pure.in_flight_turn_ids.insert("t_force".into(), "thr".into());
        assert_eq!(
            o_pure.evaluate_close_request_at(true, &*sink, Instant::now()),
            CloseDecision::Coalesce,
            "must check exit_started before guard"
        );

        // 2 & 3. Run the wedged-lock test and the stalled-L7 test concurrently with real current
        //    clocks (no backdated Instant) so both enforce the real EXIT_BOUND = 9 s in ~9.1 s wall time.
        let sink_w = Arc::clone(&sink);
        let h_wedge = thread::spawn(move || {
            let mut c_wedge = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat; exec sleep 40")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let wedge_pid = c_wedge.id();
            let wedge_stdin = c_wedge.stdin.take();
            let ctrl_w = Arc::new(DesktopController::new());
            let stop_wedge = Arc::new(Mutex::new(StopState {
                cancel_write: None,
                cancel_stream: None,
                spawned: Some(SpawnedServe {
                    child: SharedChild::new(c_wedge),
                    stdin: wedge_stdin,
                    stderr_buf: Arc::new(Mutex::new(String::new())),
                    stderr_done: None,
                    stderr_thread: None,
                    initialized: true,
                    skip_drop_stop: false,
                }),
                in_flight: None,
                reader_done: Arc::new(AtomicBool::new(true)),
                hooks: None,
            }));
            *ctrl_w.stop_fallback.lock().unwrap() = Some(Arc::clone(&stop_wedge));

            let hold_g = ctrl_w.client.lock().unwrap();
            let t_exit0 = Instant::now();
            ctrl_w.handle_run_event_exit(&*sink_w, t_exit0);
            let elapsed_w = t_exit0.elapsed();
            drop(hold_g);
            assert!(
                elapsed_w >= Duration::from_millis(8500) && elapsed_w <= Duration::from_millis(10_500),
                "T-L13 wedge bound must finish within EXIT_BOUND (2s lock wait + 7s kill grace = 9s), got {elapsed_w:?}"
            );
            unsafe {
                let mut st: libc::c_int = 0;
                let _ = libc::waitpid(wedge_pid as libc::pid_t, &mut st, libc::WNOHANG);
                let mut alive = libc::kill(wedge_pid as libc::pid_t, 0) == 0;
                if alive {
                    thread::sleep(Duration::from_millis(50));
                    let _ = libc::waitpid(wedge_pid as libc::pid_t, &mut st, libc::WNOHANG);
                    alive = libc::kill(wedge_pid as libc::pid_t, 0) == 0;
                }
                assert!(!alive, "wedged child must be dead");
            }
            assert!(ctrl_w.shutting_down.load(Ordering::Acquire));
            assert!(ctrl_w.exit_started.load(Ordering::Acquire));
        });

        let sink_s = Arc::clone(&sink);
        let h_stall = thread::spawn(move || {
            let caller_tid = thread::current().id();
            let l7_tid_rec: Arc<Mutex<Option<thread::ThreadId>>> = Arc::new(Mutex::new(None));
            let l7_tid_c = Arc::clone(&l7_tid_rec);
            let owner_op_during_l7 = Arc::new(AtomicBool::new(false));
            let owner_op_c = Arc::clone(&owner_op_during_l7);
            let real_owner_holder: Arc<Mutex<Option<Arc<Mutex<ClientOwner>>>>> =
                Arc::new(Mutex::new(None));
            let real_owner_c = Arc::clone(&real_owner_holder);

            let tmp_s = std::env::temp_dir().join(format!("madc-tl13-stall-{}.sock", std::process::id()));
            let _ = std::fs::remove_file(&tmp_s);
            let l_s = UnixListener::bind(&tmp_s).unwrap();
            let (ps_tx, ps_rx) = mpsc::sync_channel::<()>(1);
            let p_s = thread::spawn(move || {
                let (s, _) = l_s.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let _ = ps_rx.recv_timeout(Duration::from_secs(15));
            });

            let mut c_stall = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat; exec sleep 40")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let stall_pid = c_stall.id();
            let stall_stdin = c_stall.stdin.take();
            let stall_shared = SharedChild::new(c_stall);
            let (l7_entered_tx, l7_entered_rx) = mpsc::sync_channel::<()>(1);
            let hooks_s = Arc::new(TestStopHooks {
                delay_l7: Some(Duration::from_secs(12)), // exceeds EXIT_BOUND
                on_l7_thread: Some(Arc::new(move |tid| {
                    *l7_tid_c.lock().unwrap() = Some(tid);
                    let _ = l7_entered_tx.send(());
                })),
                ..Default::default()
            });
            let cli_s = SocketClient::connect_existing_with_sink_and_hooks(
                tmp_s.to_str().unwrap(),
                Arc::clone(&sink_s) as Arc<dyn EventSink>,
                Some(SpawnedServe {
                    child: stall_shared.clone(),
                    stdin: stall_stdin,
                    stderr_buf: Arc::new(Mutex::new(String::new())),
                    stderr_done: None,
                    stderr_thread: None,
                    initialized: true,
                    skip_drop_stop: false,
                }),
                Some(hooks_s),
            )
            .unwrap();
            *real_owner_holder.lock().unwrap() = Some(Arc::clone(&cli_s.inner.owner));
            let ctrl_s = DesktopController::new();
            ctrl_s.set_client_for_test(cli_s);

            // L6: lock the REAL client's owner concurrently DURING the stalled L7 work and
            // execute a real owner operation (guard_count + phase check) while L7 is stalled.
            let owner_probe_jh = thread::spawn(move || {
                l7_entered_rx
                    .recv_timeout(Duration::from_secs(3))
                    .expect("L6: L7 thread must start");
                let owner_arc = real_owner_c.lock().unwrap().clone().expect("real client owner");
                let dl = Instant::now() + Duration::from_secs(1);
                if let Some(o) = lock_with_deadline(&owner_arc, dl) {
                    let _ = o.guard_count();
                    owner_op_c.store(true, Ordering::Release);
                };
            });

            let t_s0 = Instant::now();
            // G-M1 audit: real current Instant (no backdated clock); enforces full EXIT_BOUND = 9 s.
            ctrl_s.handle_run_event_exit(&*sink_s, t_s0);
            let elapsed_s = t_s0.elapsed();
            owner_probe_jh.join().unwrap();
            assert!(
                owner_op_during_l7.load(Ordering::Acquire),
                "L6 / T-L13: real client's owner lock must be free and usable during stalled L7"
            );
            assert!(
                elapsed_s >= Duration::from_millis(8500) && elapsed_s <= Duration::from_millis(10_500),
                "T-L13 stalled L7 must expire at real EXIT_BOUND (9 s), got {elapsed_s:?}"
            );
            assert_ne!(
                *l7_tid_rec.lock().unwrap(),
                Some(caller_tid),
                "T-L13: L7 must NOT run on CloseRequested/event-loop thread"
            );
            assert_eq!(
                stall_shared.kill_count(),
                1,
                "stalled L7 expiry must kill exactly once through SharedChild"
            );
            unsafe {
                let mut st: libc::c_int = 0;
                let deadline_reap = Instant::now() + Duration::from_millis(250);
                let mut dead = false;
                while Instant::now() < deadline_reap {
                    let w = libc::waitpid(stall_pid as libc::pid_t, &mut st, libc::WNOHANG);
                    if w == stall_pid as libc::pid_t || libc::kill(stall_pid as libc::pid_t, 0) != 0 {
                        dead = true;
                        break;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                assert!(dead, "stalled L7 expiry must SIGKILL child");
            }
            let _ = ps_tx.send(());
            p_s.join().unwrap();
            let _ = std::fs::remove_file(&tmp_s);
        });

        h_wedge.join().unwrap();
        h_stall.join().unwrap();

        // 4. (L7) Allow -> Exit and confirm_quit -> Exit run with real SpawnedServe children,
        //    coalesce and emit exactly 1 terminal, Exit joins the in-flight stop (not a no-op
        //    before completion), and the child is reaped and gone within EXIT_BOUND.
        let tmp = std::env::temp_dir().join(format!("madc-tl13-allow-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let l = UnixListener::bind(&tmp).unwrap();
        let (p_done_tx, p_done_rx) = mpsc::sync_channel::<()>(1);
        let p = thread::spawn(move || {
            let mut held = Vec::new();
            for _ in 0..2 {
                let (s, _) = l.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                held.push((r, w));
            }
            let _ = p_done_rx.recv_timeout(Duration::from_secs(5));
        });

        // Allow -> Exit with real SpawnedServe + barrier proving Exit joins the in-flight stop
        {
            let mut c_a = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat >/dev/null; exit 0")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let pid_a = c_a.id();
            let stdin_a = c_a.stdin.take();
            let shared_a = SharedChild::new(c_a);
            let l7_runs_a = Arc::new(AtomicU64::new(0));
            let l7_runs_a_c = Arc::clone(&l7_runs_a);
            let (l7_in_tx, l7_in_rx) = mpsc::sync_channel::<()>(1);
            let (l7_go_tx, l7_go_rx) = mpsc::sync_channel::<()>(1);
            let l7_go_rx = Arc::new(Mutex::new(l7_go_rx));
            let hooks_a = Arc::new(TestStopHooks {
                on_l7_thread: Some(Arc::new(move |_| {
                    l7_runs_a_c.fetch_add(1, Ordering::AcqRel);
                    let _ = l7_in_tx.send(());
                    let _ = l7_go_rx.lock().unwrap().recv_timeout(Duration::from_secs(5));
                })),
                ..Default::default()
            });
            let sink_a = Arc::new(TestSink::default());
            let cli_a = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink_a) as Arc<dyn EventSink>,
                Some(SpawnedServe {
                    child: shared_a.clone(),
                    stdin: stdin_a,
                    stderr_buf: Arc::new(Mutex::new(String::new())),
                    stderr_done: None,
                    stderr_thread: None,
                    initialized: true,
                    skip_drop_stop: false,
                }),
                Some(hooks_a),
            )
            .unwrap();
            let ctrl_a = Arc::new(DesktopController::new());
            ctrl_a.set_client_for_test(cli_a);
            let t_a0 = Instant::now();
            assert_eq!(ctrl_a.handle_close_or_exit_at(&*sink_a, t_a0), CloseDecision::AllowExit);
            // Subsequent close coalesces.
            assert_eq!(ctrl_a.handle_close_or_exit_at(&*sink_a, Instant::now()), CloseDecision::Coalesce);
            l7_in_rx.recv_timeout(Duration::from_secs(2)).expect("L7: allow started L7 worker");
            assert!(!shared_a.is_reaped(), "L7: worker still held before Exit joins");

            let (exit_done_tx, exit_done_rx) = mpsc::sync_channel::<()>(1);
            let ctrl_a_bg = Arc::clone(&ctrl_a);
            let sink_a_bg = Arc::clone(&sink_a);
            let exit_jh = thread::spawn(move || {
                ctrl_a_bg.handle_run_event_exit(&*sink_a_bg, Instant::now());
                let _ = exit_done_tx.send(());
            });
            // Exit must NOT return while the in-flight stop is still running (proves join).
            assert!(
                exit_done_rx.recv_timeout(Duration::from_millis(60)).is_err(),
                "L7 (allow->Exit): Exit must join the in-flight stop, not return early"
            );
            let _ = l7_go_tx.send(());
            exit_done_rx.recv_timeout(Duration::from_secs(3)).expect("L7: Exit completes once joined stop finishes");
            exit_jh.join().unwrap();

            assert!(t_a0.elapsed() <= EXIT_BOUND, "L7 (allow->Exit): must finish within EXIT_BOUND");
            assert_eq!(l7_runs_a.load(Ordering::Acquire), 1, "L7 (allow->Exit): single L7 worker");
            assert!(shared_a.is_reaped(), "L7 (allow->Exit): child must be reaped upon Exit return");
            unsafe {
                assert_ne!(libc::kill(pid_a as libc::pid_t, 0), 0, "L7 (allow->Exit): child pid must be gone");
            }
            let evs_a = sink_a.engine_events.lock().unwrap();
            let terms_a: Vec<_> = evs_a.iter().filter(|(_, v)| v["method"] == "madc/transport-closed").collect();
            assert_eq!(terms_a.len(), 1);
            assert_eq!(terms_a[0].1["params"]["reason"], "exit");
        }

        // confirm_quit -> Exit with real SpawnedServe + barrier proving Exit joins the in-flight stop
        {
            let mut c_q = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat >/dev/null; exit 0")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let pid_q = c_q.id();
            let stdin_q = c_q.stdin.take();
            let shared_q = SharedChild::new(c_q);
            let l7_runs_q = Arc::new(AtomicU64::new(0));
            let l7_runs_q_c = Arc::clone(&l7_runs_q);
            let (l7_in_tx, l7_in_rx) = mpsc::sync_channel::<()>(1);
            let (l7_go_tx, l7_go_rx) = mpsc::sync_channel::<()>(1);
            let l7_go_rx = Arc::new(Mutex::new(l7_go_rx));
            let hooks_q = Arc::new(TestStopHooks {
                on_l7_thread: Some(Arc::new(move |_| {
                    l7_runs_q_c.fetch_add(1, Ordering::AcqRel);
                    let _ = l7_in_tx.send(());
                    let _ = l7_go_rx.lock().unwrap().recv_timeout(Duration::from_secs(5));
                })),
                ..Default::default()
            });
            let sink_q = Arc::new(TestSink::default());
            let cli_q = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink_q) as Arc<dyn EventSink>,
                Some(SpawnedServe {
                    child: shared_q.clone(),
                    stdin: stdin_q,
                    stderr_buf: Arc::new(Mutex::new(String::new())),
                    stderr_done: None,
                    stderr_thread: None,
                    initialized: true,
                    skip_drop_stop: false,
                }),
                Some(hooks_q),
            )
            .unwrap();
            cli_q.inner.owner.lock().unwrap().in_flight_turn_ids.insert("turn_q".into(), "thr_q".into());
            let ctrl_q = Arc::new(DesktopController::new());
            ctrl_q.set_client_for_test(cli_q);
            let now_q = Instant::now();
            let CloseDecision::PreventQuitRequested { epoch: eq, request_id: rq } =
                ctrl_q.handle_close_or_exit_at(&*sink_q, now_q)
            else { panic!() };
            assert!(ctrl_q.confirm_quit_at(eq, rq, &*sink_q, now_q).accepted);
            l7_in_rx.recv_timeout(Duration::from_secs(2)).expect("L7: confirm_quit started L7 worker");
            assert!(!shared_q.is_reaped(), "L7: worker still held before Exit joins");

            let (exit_done_tx, exit_done_rx) = mpsc::sync_channel::<()>(1);
            let ctrl_q_bg = Arc::clone(&ctrl_q);
            let sink_q_bg = Arc::clone(&sink_q);
            let exit_jh = thread::spawn(move || {
                ctrl_q_bg.handle_run_event_exit(&*sink_q_bg, Instant::now());
                let _ = exit_done_tx.send(());
            });
            assert!(
                exit_done_rx.recv_timeout(Duration::from_millis(60)).is_err(),
                "L7 (confirm_quit->Exit): Exit must join the in-flight stop, not return early"
            );
            let _ = l7_go_tx.send(());
            exit_done_rx.recv_timeout(Duration::from_secs(3)).expect("L7: Exit completes once joined stop finishes");
            exit_jh.join().unwrap();

            assert!(now_q.elapsed() <= EXIT_BOUND, "L7 (confirm_quit->Exit): must finish within EXIT_BOUND");
            assert_eq!(l7_runs_q.load(Ordering::Acquire), 1, "L7 (confirm_quit->Exit): single L7 worker");
            assert!(shared_q.is_reaped(), "L7 (confirm_quit->Exit): child must be reaped upon Exit return");
            unsafe {
                assert_ne!(libc::kill(pid_q as libc::pid_t, 0), 0, "L7 (confirm_quit->Exit): child pid must be gone");
            }
            let evs_q = sink_q.engine_events.lock().unwrap();
            let terms_q: Vec<_> = evs_q.iter().filter(|(_, v)| v["method"] == "madc/transport-closed").collect();
            assert_eq!(terms_q.len(), 1);
            assert_eq!(terms_q[0].1["params"]["reason"], "exit");
        }

        let _ = p_done_tx.send(());
        p.join().unwrap();
        let _ = std::fs::remove_file(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn exit_paths_bound_write_half_under_40_blocked_writers_h1() {
        // Helper: run one exit path (`exit`, `allow`, or `confirm_quit`) against a peer that
        // never reads after `initialize`, with 40 concurrent 60 KB `turn/start` writers saturating
        // the Unix socket send buffer and holding `write_half`.
        fn run_blocked_writers_scenario(mode: &'static str) {
            let tmp = std::env::temp_dir().join(format!(
                "madc-h1-{mode}-{}.sock",
                std::process::id()
            ));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let (peer_done_tx, peer_done_rx) = mpsc::sync_channel::<()>(1);
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else {
                    panic!("expected initialize");
                };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(
                    w,
                    "{}",
                    json!({
                        "id": v["id"],
                        "result": {
                            "protocolVersion": "madc-m1/1",
                            "serverInfo": { "name": "madc-engine", "version": "0.0.0" }
                        }
                    })
                )
                .unwrap();
                w.flush().unwrap();
                // NEVER read another byte from `r` until test finishes!
                let _ = peer_done_rx.recv_timeout(Duration::from_secs(20));
                drop((r, w));
            });

            let mut child = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat >/dev/null; exit 0")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let child_stdin = child.stdin.take();
            let shared = SharedChild::new(child);
            let spawned = SpawnedServe {
                child: shared.clone(),
                stdin: child_stdin,
                stderr_buf: Arc::new(Mutex::new(String::new())),
                stderr_done: None,
                stderr_thread: None,
                initialized: true,
                skip_drop_stop: false,
            };

            let sink = Arc::new(TestSink::default());
            let client = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                Some(spawned),
                None,
            )
            .expect("connect");
            let ctrl = Arc::new(DesktopController::new());
            ctrl.set_client_for_test(client.clone());

            let big_text = "x".repeat(60 * 1024);
            let mut writers = Vec::with_capacity(40);
            for _ in 0..40 {
                let c = client.clone();
                let txt = big_text.clone();
                writers.push(thread::spawn(move || {
                    let _ = c.request(
                        "turn/start",
                        json!({
                            "threadId": "thr_h1",
                            "input": [{ "type": "text", "text": txt }]
                        }),
                    );
                }));
            }

            // Wait deterministically until a writer is holding `write_half` inside `write_all`.
            let wait_lock = Instant::now() + Duration::from_secs(3);
            let mut contended = false;
            while Instant::now() < wait_lock {
                if client.inner.write_half.try_lock().is_err() {
                    contended = true;
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
            assert!(
                contended,
                "H-1 ({mode}): expected >= 1 of 40 60 KB writers to block holding write_half"
            );

            // Also verify a queued writer with a short deadline (250 ms) never exceeds its
            // deadline waiting for write_half or writing (H-1 post-lock write timeout).
            if mode == "exit" {
                let t_q = Instant::now();
                let q_err = client
                    .request_with_deadline(
                        "room/inspect",
                        json!({}),
                        t_q + Duration::from_millis(250),
                    )
                    .unwrap_err();
                let q_elapsed = t_q.elapsed();
                assert!(q_err.contains("timed out"), "unexpected queued err: {q_err}");
                assert!(
                    q_elapsed < Duration::from_millis(1200),
                    "H-1 queued writer exceeded its 250ms deadline: {q_elapsed:?}"
                );
            }

            let t0 = Instant::now();
            match mode {
                "exit" => {
                    ctrl.handle_run_event_exit(&*sink, t0);
                }
                "allow" => {
                    // Mark fallback live so `handle_close_or_exit_at` takes the real AllowExit
                    // branch even with 40 pending `turn/start` writers on `write_half`.
                    client.inner.owner.lock().unwrap().quit_fallback_set_at = Some(t0);
                    assert_eq!(
                        ctrl.handle_close_or_exit_at(&*sink, t0),
                        CloseDecision::AllowExit
                    );
                }
                "confirm_quit" => {
                    let CloseDecision::PreventQuitRequested { epoch, request_id } =
                        ctrl.handle_close_or_exit_at(&*sink, t0)
                    else {
                        panic!("expected PreventQuitRequested with 40 pending turn/start writers");
                    };
                    let res = ctrl.confirm_quit_at(epoch, request_id, &*sink, t0);
                    assert!(res.accepted, "confirm_quit must be accepted");
                }
                _ => unreachable!(),
            }
            let call_elapsed = t0.elapsed();
            assert!(
                call_elapsed <= EXIT_BOUND + Duration::from_millis(500),
                "H-1 ({mode}): exit path exceeded EXIT_BOUND ({EXIT_BOUND:?}): {call_elapsed:?}"
            );

            // Wait (within EXIT_BOUND + 500ms from t0) for both child reap and reader wake.
            let done_by = t0 + EXIT_BOUND + Duration::from_millis(500);
            while Instant::now() < done_by && (!shared.is_reaped() || !client.reader_done()) {
                thread::sleep(Duration::from_millis(10));
            }
            assert!(
                shared.is_reaped(),
                "H-1 ({mode}): child must be stopped/reaped within EXIT_BOUND"
            );
            assert!(
                client.reader_done(),
                "H-1 ({mode}): reader/socket must be stopped within EXIT_BOUND"
            );

            let _ = peer_done_tx.send(());
            for w in writers {
                let _ = w.join();
            }
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }

        // Run all 3 paths concurrently so wall-clock time stays ~2.3 s.
        let h_exit = thread::spawn(|| run_blocked_writers_scenario("exit"));
        let h_allow = thread::spawn(|| run_blocked_writers_scenario("allow"));
        let h_confirm = thread::spawn(|| run_blocked_writers_scenario("confirm_quit"));
        h_exit.join().unwrap();
        h_allow.join().unwrap();
        h_confirm.join().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn real_spawn_failure_fallback_covers_all_callers_and_respects_deadline_h2() {
        // Covers Erratum 2 §3.4 Tier 2 (fallback thread on single spawn failure) AND Tier 3
        // (non-blocking inline last resort on double spawn failure) across all callers with real
        // current `Instant::now()` (G-M1) and real Unix cancel pipe + shutdown (Erratum 1).
        fn run_spawn_fail_caller(
            caller: &'static str,
            hold_owner_30ms: bool,
            fail_both_spawns: bool,
        ) {
            let tmp = std::env::temp_dir().join(format!(
                "madc-h2-{caller}-{}-{}-{}.sock",
                if hold_owner_30ms { "contend" } else { "clean" },
                if fail_both_spawns { "t3" } else { "t2" },
                std::process::id()
            ));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let (peer_done_tx, peer_done_rx) = mpsc::sync_channel::<()>(1);
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else {
                    panic!();
                };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(
                    w,
                    "{}",
                    json!({
                        "id": v["id"],
                        "result": {
                            "protocolVersion": "madc-m1/1",
                            "serverInfo": { "name": "madc-engine", "version": "0.0.0" }
                        }
                    })
                )
                .unwrap();
                w.flush().unwrap();
                let _ = peer_done_rx.recv_timeout(Duration::from_secs(10));
            });

            let ignore_eof = caller == "disconnect_engine" || fail_both_spawns;
            let child_cmd = if ignore_eof {
                "cat >/dev/null; exec sleep 40"
            } else {
                "cat >/dev/null; exit 0"
            };
            let mut child = Command::new("/bin/sh")
                .arg("-c")
                .arg(child_cmd)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let child_pid = child.id();
            let child_stdin = child.stdin.take();
            let shared = SharedChild::new(child);
            let spawned = SpawnedServe {
                child: shared.clone(),
                stdin: child_stdin,
                stderr_buf: Arc::new(Mutex::new(String::new())),
                stderr_done: None,
                stderr_thread: None,
                initialized: true,
                skip_drop_stop: false,
            };

            let fallback_thread_ran = Arc::new(AtomicBool::new(false));
            let last_resort_ran = Arc::new(AtomicBool::new(false));
            let locks_free = Arc::new(AtomicBool::new(false));
            let pipe_written = Arc::new(AtomicBool::new(false));
            let shutdown_ran = Arc::new(AtomicBool::new(false));
            let grace_polls = Arc::new(AtomicU64::new(0));
            let stop_arc_holder: Arc<Mutex<Option<Arc<Mutex<StopState>>>>> =
                Arc::new(Mutex::new(None));
            let owner_arc_holder: Arc<Mutex<Option<Arc<Mutex<ClientOwner>>>>> =
                Arc::new(Mutex::new(None));

            let spawn_attempts = Arc::new(AtomicU64::new(0));
            let spawn_attempts_c = Arc::clone(&spawn_attempts);
            let spawner: StopWorkerSpawner = Arc::new(move |f| {
                let n = spawn_attempts_c.fetch_add(1, Ordering::AcqRel);
                if n == 0 || fail_both_spawns {
                    Err(std::io::Error::new(
                        ErrorKind::WouldBlock,
                        "injected OS thread spawn failure",
                    ))
                } else {
                    thread::Builder::new()
                        .name("madc-l7-stop-fallback-test".to_string())
                        .spawn(f)
                }
            });

            let caller_tid = thread::current().id();
            let l7_tid_rec: Arc<Mutex<Option<thread::ThreadId>>> = Arc::new(Mutex::new(None));
            let l7_tid_c = Arc::clone(&l7_tid_rec);
            let fb_ran_c = Arc::clone(&fallback_thread_ran);
            let lr_ran_c = Arc::clone(&last_resort_ran);
            let locks_free_c1 = Arc::clone(&locks_free);
            let locks_free_c2 = Arc::clone(&locks_free);
            let stop_h1 = Arc::clone(&stop_arc_holder);
            let owner_h1 = Arc::clone(&owner_arc_holder);
            let stop_h2 = Arc::clone(&stop_arc_holder);
            let owner_h2 = Arc::clone(&owner_arc_holder);
            let pipe_c = Arc::clone(&pipe_written);
            let shut_c = Arc::clone(&shutdown_ran);
            let grace_c = Arc::clone(&grace_polls);

            let hooks = Arc::new(TestStopHooks {
                spawner: Some(spawner),
                on_l7_thread: Some(Arc::new(move |tid| {
                    *l7_tid_c.lock().unwrap() = Some(tid);
                })),
                on_fallback_thread: Some(Arc::new(move |tid| {
                    assert_ne!(tid, caller_tid, "Tier 2 fallback thread must differ from caller");
                    fb_ran_c.store(true, Ordering::Release);
                    let dl = Instant::now() + Duration::from_millis(50);
                    let stop_ok = stop_h1
                        .lock()
                        .unwrap()
                        .as_ref()
                        .is_some_and(|s| lock_with_deadline(s, dl).is_some());
                    let owner_ok = owner_h1
                        .lock()
                        .unwrap()
                        .as_ref()
                        .is_some_and(|o| lock_with_deadline(o, dl).is_some());
                    if stop_ok && owner_ok {
                        locks_free_c1.store(true, Ordering::Release);
                    }
                })),
                on_inline_last_resort: Some(Arc::new(move |tid| {
                    assert_eq!(tid, caller_tid, "Tier 3 last resort runs inline on caller thread");
                    lr_ran_c.store(true, Ordering::Release);
                    let dl = Instant::now() + Duration::from_millis(50);
                    let stop_ok = stop_h2
                        .lock()
                        .unwrap()
                        .as_ref()
                        .is_some_and(|s| lock_with_deadline(s, dl).is_some());
                    let owner_ok = owner_h2
                        .lock()
                        .unwrap()
                        .as_ref()
                        .is_some_and(|o| lock_with_deadline(o, dl).is_some());
                    if stop_ok && owner_ok {
                        locks_free_c2.store(true, Ordering::Release);
                    }
                })),
                on_cancel_pipe_write: Some(Arc::new(move |res| {
                    if res.is_ok() {
                        pipe_c.store(true, Ordering::Release);
                    }
                })),
                on_shutdown: Some(Arc::new(move |res| {
                    if res.is_ok() {
                        shut_c.store(true, Ordering::Release);
                    }
                })),
                on_grace_poll_or_sleep: Some(Arc::new(move || {
                    grace_c.fetch_add(1, Ordering::AcqRel);
                })),
                ..Default::default()
            });

            let sink = Arc::new(TestSink::default());
            let client = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                Some(spawned),
                Some(hooks),
            )
            .expect("connect");
            *stop_arc_holder.lock().unwrap() = Some(Arc::clone(&client.inner.stop_state));
            *owner_arc_holder.lock().unwrap() = Some(Arc::clone(&client.inner.owner));

            let ctrl = DesktopController::new();
            ctrl.set_client_for_test(client.clone());

            // G-M1: Always drive *_at / handle_run_event_exit with a real current `Instant::now()`.
            let t0 = Instant::now();
            match caller {
                "allow_only" => {
                    let dec = ctrl.handle_close_or_exit_at(&*sink, Instant::now());
                    assert_eq!(dec, CloseDecision::AllowExit);
                }
                "confirm_quit_only" => {
                    client
                        .inner
                        .owner
                        .lock()
                        .unwrap()
                        .in_flight_turn_ids
                        .insert("turn_h2".into(), "thr_h2".into());

                    let mut holder_jh: Option<thread::JoinHandle<()>> = None;
                    if hold_owner_30ms {
                        let owner_c = Arc::clone(&client.inner.owner);
                        let (locked_tx, locked_rx) = mpsc::sync_channel::<()>(1);
                        holder_jh = Some(thread::spawn(move || {
                            let _g = owner_c.lock().unwrap();
                            let _ = locked_tx.send(());
                            thread::sleep(Duration::from_millis(30));
                        }));
                        locked_rx.recv().unwrap();
                    }
                    let CloseDecision::PreventQuitRequested { epoch, request_id } =
                        ctrl.handle_close_or_exit_at(&*sink, Instant::now())
                    else {
                        panic!("expected PreventQuitRequested");
                    };
                    if let Some(jh) = holder_jh.take() {
                        jh.join().unwrap();
                    }

                    if hold_owner_30ms {
                        let owner_c = Arc::clone(&client.inner.owner);
                        let (locked_tx, locked_rx) = mpsc::sync_channel::<()>(1);
                        holder_jh = Some(thread::spawn(move || {
                            let _g = owner_c.lock().unwrap();
                            let _ = locked_tx.send(());
                            thread::sleep(Duration::from_millis(30));
                        }));
                        locked_rx.recv().unwrap();
                    }
                    assert!(
                        ctrl.confirm_quit_at(epoch, request_id, &*sink, Instant::now())
                            .accepted,
                        "G-M1: confirm_quit_at with real clock must succeed across 30 ms owner contention"
                    );
                    if let Some(jh) = holder_jh {
                        jh.join().unwrap();
                    }
                }
                "disconnect_engine" => {
                    client.close_and_stop("disconnect", t0 + Duration::from_millis(350));
                }
                "exit" => {
                    ctrl.handle_run_event_exit(&*sink, Instant::now());
                }
                _ => unreachable!(),
            }
            let elapsed = t0.elapsed();

            assert_eq!(
                spawn_attempts.load(Ordering::Acquire),
                2,
                "H-2 ({caller}, t3={fail_both_spawns}): must attempt worker then fallback spawn"
            );

            if fail_both_spawns {
                assert!(
                    last_resort_ran.load(Ordering::Acquire),
                    "H-2 ({caller}): Tier 3 inline last resort must run when both spawns fail"
                );
                assert!(
                    !fallback_thread_ran.load(Ordering::Acquire),
                    "H-2 ({caller}): fallback thread must not run when both spawns fail"
                );
                assert_eq!(
                    grace_polls.load(Ordering::Acquire),
                    0,
                    "H-2 ({caller}): Tier 3 inline last resort must NEVER enter grace poll/sleep"
                );
                assert!(
                    elapsed < Duration::from_millis(500),
                    "H-2 ({caller}): Tier 3 inline last resort must return promptly, got {elapsed:?}"
                );
                assert_eq!(
                    shared.kill_count(),
                    1,
                    "H-2 ({caller}): Tier 3 inline last resort must issue exactly one lock-guarded kill()"
                );
                assert!(
                    !shared.is_reaped(),
                    "L3 / T-L13f ({caller}): Tier 3 inline last resort must NOT reap or run SpawnedServe::drop stop"
                );
                assert!(
                    shared.reap_bounded(Duration::from_secs(2)).is_some(),
                    "H-2 ({caller}): killed child must terminate"
                );
            } else {
                // Tier 2: dedicated fallback thread runs asynchronously for non-waiting starters.
                let wait_by = Instant::now() + Duration::from_secs(2);
                while Instant::now() < wait_by
                    && (!shared.is_reaped() || !fallback_thread_ran.load(Ordering::Acquire))
                {
                    thread::sleep(Duration::from_millis(10));
                }
                assert!(
                    fallback_thread_ran.load(Ordering::Acquire),
                    "H-2 ({caller}): Tier 2 fallback thread must run when worker spawn fails once"
                );
                assert!(
                    !last_resort_ran.load(Ordering::Acquire),
                    "H-2 ({caller}): Tier 3 inline last resort must not run when Tier 2 succeeds"
                );
                assert_ne!(
                    *l7_tid_rec.lock().unwrap(),
                    Some(caller_tid),
                    "H-2 ({caller}): Tier 2 fallback must not run on caller thread"
                );
                assert!(
                    elapsed < Duration::from_secs(2),
                    "H-2 ({caller}): must honor caller deadline, got {elapsed:?}"
                );
                assert!(
                    shared.is_reaped(),
                    "H-2 ({caller}): Tier 2 fallback thread must stop and reap child"
                );
                let expected_kills = if ignore_eof { 1 } else { 0 };
                assert_eq!(
                    shared.kill_count(),
                    expected_kills,
                    "H-2 ({caller}): unexpected kill count"
                );
            }

            assert!(
                locks_free.load(Ordering::Acquire),
                "H-2 ({caller}): stop_state and owner locks must NOT be held during fallback"
            );
            assert!(
                pipe_written.load(Ordering::Acquire),
                "H-2 ({caller}): cancel-pipe write must run on fallback path (Erratum 1 & Erratum 2 §3.4)"
            );
            assert!(
                shutdown_ran.load(Ordering::Acquire),
                "H-2 ({caller}): shutdown(Shutdown::Both) must run on fallback path"
            );
            assert!(
                !shared.kill_once(),
                "H-2 ({caller}): must never signal after reap"
            );
            unsafe {
                assert_ne!(
                    libc::kill(child_pid as libc::pid_t, 0),
                    0,
                    "H-2 ({caller}): child pid must be dead"
                );
            }

            let wait_reader = Instant::now() + Duration::from_secs(2);
            while Instant::now() < wait_reader && !client.reader_done() {
                thread::sleep(Duration::from_millis(5));
            }
            assert!(
                client.reader_done(),
                "H-2 ({caller}, t3={fail_both_spawns}): cancel pipe + shutdown must wake blocked reader"
            );

            let _ = peer_done_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }

        for caller in ["allow_only", "confirm_quit_only", "disconnect_engine", "exit"] {
            run_spawn_fail_caller(caller, false, false);
            run_spawn_fail_caller(caller, false, true);
        }
        // G-M1 deterministic regression: hold owner lock ~30 ms from another thread while
        // requesting & confirming quit with the real clock -> PreventQuitRequested + accepted == true.
        run_spawn_fail_caller("confirm_quit_only", true, false);
        run_spawn_fail_caller("confirm_quit_only", true, true);

        // Already-exited child must NOT receive SIGKILL in inline last resort.
        let mut quick = Command::new("/bin/sh")
            .arg("-c")
            .arg("exit 0")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let quick_stdin = quick.stdin.take();
        let quick_shared = SharedChild::new(quick);
        assert!(quick_shared.reap_bounded(Duration::from_secs(2)).is_some());
        let fail_spawner: StopWorkerSpawner = Arc::new(|_| {
            Err(std::io::Error::new(ErrorKind::WouldBlock, "spawn fail"))
        });
        let stop_arc = Arc::new(Mutex::new(StopState {
            cancel_write: None,
            cancel_stream: None,
            spawned: Some(SpawnedServe {
                child: quick_shared.clone(),
                stdin: quick_stdin,
                stderr_buf: Arc::new(Mutex::new(String::new())),
                stderr_done: None,
                stderr_thread: None,
                initialized: true,
                skip_drop_stop: false,
            }),
            in_flight: None,
            reader_done: Arc::new(AtomicBool::new(true)),
            hooks: Some(Arc::new(TestStopHooks {
                spawner: Some(fail_spawner),
                ..Default::default()
            })),
        }));
        stop_child(&stop_arc, Instant::now() + Duration::from_millis(100));
        assert_eq!(
            quick_shared.kill_count(),
            0,
            "H-2: already-reaped child must NEVER be signalled"
        );
    }

    #[cfg(unix)]
    #[test]
    fn allow_starter_hands_off_without_blocking_event_loop_m1() {
        let tmp = std::env::temp_dir().join(format!("madc-m1-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let listener = UnixListener::bind(&tmp).unwrap();
        let (peer_done_tx, peer_done_rx) = mpsc::sync_channel::<()>(1);
        let peer = thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut w = s.try_clone().unwrap();
            let mut r = BufReader::new(s);
            let mut buf = Vec::new();
            let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
            let v: Value = serde_json::from_str(&req).unwrap();
            writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
            w.flush().unwrap();
            let _ = peer_done_rx.recv_timeout(Duration::from_secs(10));
        });

        let mut child = Command::new("/bin/sh")
            .arg("-c")
            .arg("cat >/dev/null; exit 0")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let child_stdin = child.stdin.take();
        let shared = SharedChild::new(child);
        let spawned = SpawnedServe {
            child: shared.clone(),
            stdin: child_stdin,
            stderr_buf: Arc::new(Mutex::new(String::new())),
            stderr_done: None,
            stderr_thread: None,
            initialized: true,
            skip_drop_stop: false,
        };
        let hooks = Arc::new(TestStopHooks {
            delay_l7: Some(Duration::from_millis(1200)),
            ..Default::default()
        });
        let sink = Arc::new(TestSink::default());
        let client = SocketClient::connect_existing_with_sink_and_hooks(
            tmp.to_str().unwrap(),
            Arc::clone(&sink) as Arc<dyn EventSink>,
            Some(spawned),
            Some(hooks),
        )
        .unwrap();
        let ctrl = DesktopController::new();
        ctrl.set_client_for_test(client.clone());

        let t0 = Instant::now();
        let dec = ctrl.handle_close_or_exit_at(&*sink, t0);
        let elapsed = t0.elapsed();
        assert_eq!(dec, CloseDecision::AllowExit);
        assert!(
            elapsed < Duration::from_millis(350),
            "M-1: allow starter on event loop must hand off without waiting for stalled L7 worker (1200ms), got {elapsed:?}"
        );

        // Background L7 worker still finishes stopping the child and waking reader.
        let wait_by = Instant::now() + Duration::from_secs(4);
        while Instant::now() < wait_by && (!shared.is_reaped() || !client.reader_done()) {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(shared.is_reaped(), "M-1: background L7 worker must finish stopping child");
        assert!(client.reader_done(), "M-1: background L7 worker must wake reader");

        let _ = peer_done_tx.send(());
        peer.join().unwrap();
        let _ = std::fs::remove_file(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn buffered_turn_events_bounded_cleared_and_duplicate_turn_id_f2_m2() {
        // Erratum 2 §6 (T-L9, T-L9b):
        // 1. One entry per pending start keyed by JSON-RPC request id; holds at most one turn_id
        //    plus `started` and `completed` flags (no list of ids).
        let mut o = ClientOwner::new(1);
        o.phase = LifecyclePhase::Open;
        o.register_pending_turn_start(101, "thr_b");
        assert_eq!(o.pre_id_buffers.len(), 1);

        // Same turn.id updates flags idempotently (no error, no list growth).
        assert!(o
            .observe_turn_notification(
                "turn/started",
                &json!({"turn":{"id":"t_0","threadId":"thr_b","status":"inProgress","items":[],"error":null,"startedAt":1,"completedAt":null}}),
            )
            .is_ok());
        assert!(o
            .observe_turn_notification(
                "turn/started",
                &json!({"turn":{"id":"t_0","threadId":"thr_b","status":"inProgress","items":[],"error":null,"startedAt":1,"completedAt":null}}),
            )
            .is_ok());
        assert!(o
            .observe_turn_notification(
                "turn/completed",
                &json!({"turn":{"id":"t_0","threadId":"thr_b","status":"completed","items":[],"error":null,"startedAt":1,"completedAt":2}}),
            )
            .is_ok());
        let entry = o.pre_id_buffers.get(&101).unwrap();
        assert_eq!(entry.turn_id.as_deref(), Some("t_0"));
        assert!(entry.started && entry.completed);

        // Overflow (Erratum 2 §6 item 4 / T-L9b): a notification with a DIFFERENT turn.id for the
        // same entry is F2 (`invalid-frame`) — never overwrites, never drops silently, never grows a list.
        // Cover BOTH `turn/started` AND `turn/completed` (L5).
        let ov_err = o
            .observe_turn_notification(
                "turn/started",
                &json!({"turn":{"id":"t_other","threadId":"thr_b","status":"inProgress","items":[],"error":null,"startedAt":2,"completedAt":null}}),
            )
            .expect_err("T-L9b: different turn.id on turn/started for same pending start entry must be F2");
        assert!(ov_err.contains("invalid-frame"), "got: {ov_err}");
        assert_eq!(
            o.pre_id_buffers.get(&101).unwrap().turn_id.as_deref(),
            Some("t_0"),
            "T-L9b: overflow must not overwrite held turn_id"
        );
        let ov_comp_err = o
            .observe_turn_notification(
                "turn/completed",
                &json!({"turn":{"id":"t_other_comp","threadId":"thr_b","status":"completed","items":[],"error":null,"startedAt":2,"completedAt":3}}),
            )
            .expect_err("L5 / T-L9b: different turn.id on turn/completed for same pending start entry must be F2");
        assert!(ov_comp_err.contains("invalid-frame"), "got: {ov_comp_err}");
        assert_eq!(
            o.pre_id_buffers.get(&101).unwrap().turn_id.as_deref(),
            Some("t_0"),
            "L5 / T-L9b: turn/completed overflow must not overwrite held turn_id"
        );

        // Clear on refusal/error.
        assert!(o.finish_pending_turn_start(101, "thr_b", None).is_ok());
        assert!(o.pre_id_buffers.is_empty());

        // Mismatched response id drops buffered events without changing guard; clears entry.
        o.register_pending_turn_start(102, "thr_b");
        o.observe_turn_notification(
            "turn/completed",
            &json!({"turn":{"id":"t_mismatch","threadId":"thr_b","status":"completed","items":[],"error":null,"startedAt":1,"completedAt":2}}),
        )
        .unwrap();
        assert!(o.finish_pending_turn_start(102, "thr_b", Some("t_ok")).is_ok());
        assert!(o.pre_id_buffers.is_empty());
        assert_eq!(
            o.guard_count(),
            1,
            "mismatched buffered turn_id must be dropped and leave admitted t_ok in flight"
        );

        // Reply admitting a turn.id held by ANOTHER pending start's buffer entry -> F2 (`Erratum 2 §6` item 5).
        o.register_pending_turn_start(103, "thr_x");
        o.register_pending_turn_start(104, "thr_y");
        o.observe_turn_notification(
            "turn/started",
            &json!({"turn":{"id":"t_held_by_y","threadId":"thr_y","status":"inProgress","items":[],"error":null,"startedAt":1,"completedAt":null}}),
        )
        .unwrap();
        let held_err = o
            .finish_pending_turn_start(103, "thr_x", Some("t_held_by_y"))
            .expect_err("T-L9: response id held by another pending start's entry must be F2");
        assert!(held_err.contains("invalid-frame"), "got: {held_err}");
        assert!(!o.admitted_turn_ids.contains("t_held_by_y"));

        // Clear on leaving Open (Terminated).
        assert!(!o.pre_id_buffers.is_empty());
        assert!(o.enter_terminated("eof"));
        assert!(o.pre_id_buffers.is_empty());

        // 2. Live socket:
        //    - Case 0: timeout clears pre_id_buffers (and late turn/started inserts nothing: 6e);
        //      duplicate admitted turn.id is refused as F2 (`invalid-frame`).
        //    - Case 1: already-completed turn.id reused on same connection is F2.
        //    - Case 2 (T-L9b): two notifications with DIFFERENT turn.ids while a single turn/start
        //      is pending -> F2 (`invalid-frame`), 1 terminal, and pending turn/start fails (L6).
        let tmp = std::env::temp_dir().join(format!("madc-m2-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let listener = UnixListener::bind(&tmp).unwrap();
        let (peer_done_tx, peer_done_rx) = mpsc::sync_channel::<()>(1);
        let peer = thread::spawn(move || {
            for case in 0..4 {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();

                if case == 0 {
                    // Req 1: send pre-reply turn/started, then do NOT reply (client times out).
                    let BoundedLine::Line(_) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                    writeln!(w, "{}", json!({"method":"turn/started","params":{"turn":{"id":"turn_to","threadId":"thr_to","status":"inProgress","items":[],"error":null,"startedAt":1,"completedAt":null}}})).unwrap();
                    w.flush().unwrap();

                    // Req 2: admit turn_dup
                    let BoundedLine::Line(req2) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                    let v2: Value = serde_json::from_str(&req2).unwrap();
                    // Also send a late turn/started for timed-out thr_to (6e): must insert nothing!
                    writeln!(w, "{}", json!({"method":"turn/started","params":{"turn":{"id":"turn_to_late","threadId":"thr_to","status":"inProgress","items":[],"error":null,"startedAt":2,"completedAt":null}}})).unwrap();
                    writeln!(w, "{}", json!({"id":v2["id"],"result":{"turn":{"id":"turn_dup","threadId":"thr_1","status":"inProgress","items":[],"error":null,"startedAt":10,"completedAt":null}}})).unwrap();
                    w.flush().unwrap();

                    // Req 3: second turn/start returns the SAME already-admitted turn_dup -> F2!
                    let BoundedLine::Line(req3) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                    let v3: Value = serde_json::from_str(&req3).unwrap();
                    writeln!(w, "{}", json!({"id":v3["id"],"result":{"turn":{"id":"turn_dup","threadId":"thr_2","status":"inProgress","items":[],"error":null,"startedAt":11,"completedAt":null}}})).unwrap();
                    w.flush().unwrap();
                } else if case == 1 {
                    // Case 1: admit turn_done, complete it, then return turn_done AGAIN -> F2!
                    let BoundedLine::Line(req1) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                    let v1: Value = serde_json::from_str(&req1).unwrap();
                    writeln!(w, "{}", json!({"id":v1["id"],"result":{"turn":{"id":"turn_done","threadId":"thr_1","status":"inProgress","items":[],"error":null,"startedAt":10,"completedAt":null}}})).unwrap();
                    writeln!(w, "{}", json!({"method":"turn/completed","params":{"turn":{"id":"turn_done","threadId":"thr_1","status":"completed","items":[],"error":null,"startedAt":10,"completedAt":12}}})).unwrap();
                    w.flush().unwrap();

                    let BoundedLine::Line(req2) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                    let v2: Value = serde_json::from_str(&req2).unwrap();
                    writeln!(w, "{}", json!({"id":v2["id"],"result":{"turn":{"id":"turn_done","threadId":"thr_1","status":"inProgress","items":[],"error":null,"startedAt":13,"completedAt":null}}})).unwrap();
                    w.flush().unwrap();
                } else if case == 2 {
                    // Case 2 (T-L9b): while one turn/start is pending on thr_ov, send two
                    // turn/started notifications with DIFFERENT turn ids -> F2 invalid-frame!
                    let BoundedLine::Line(_) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                    writeln!(w, "{}", json!({"method":"turn/started","params":{"turn":{"id":"turn_ov_1","threadId":"thr_ov","status":"inProgress","items":[],"error":null,"startedAt":1,"completedAt":null}}})).unwrap();
                    writeln!(w, "{}", json!({"method":"turn/started","params":{"turn":{"id":"turn_ov_2","threadId":"thr_ov","status":"inProgress","items":[],"error":null,"startedAt":2,"completedAt":null}}})).unwrap();
                    w.flush().unwrap();
                } else {
                    // Case 3 (L5 / T-L9b): while one turn/start is pending on thr_ov_comp, send
                    // turn/started for turn_ovc_1 then turn/completed for a DIFFERENT turn id -> F2!
                    let BoundedLine::Line(_) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                    writeln!(w, "{}", json!({"method":"turn/started","params":{"turn":{"id":"turn_ovc_1","threadId":"thr_ov_comp","status":"inProgress","items":[],"error":null,"startedAt":1,"completedAt":null}}})).unwrap();
                    writeln!(w, "{}", json!({"method":"turn/completed","params":{"turn":{"id":"turn_ovc_2","threadId":"thr_ov_comp","status":"completed","items":[],"error":null,"startedAt":2,"completedAt":3}}})).unwrap();
                    w.flush().unwrap();
                }
                let _ = peer_done_rx.recv_timeout(Duration::from_secs(5));
            }
        });

        let sink1 = Arc::new(TestSink::default());
        let c1 = SocketClient::connect_existing_with_sink(
            tmp.to_str().unwrap(),
            Arc::clone(&sink1) as Arc<dyn EventSink>,
        )
        .unwrap();
        // Timeout must clear pre_id_buffers.
        let to_err = c1
            .request_with_deadline(
                "turn/start",
                json!({"threadId":"thr_to","input":[{"type":"text","text":"to"}]}),
                Instant::now() + Duration::from_millis(120),
            )
            .unwrap_err();
        assert!(to_err.contains("timed out"));
        assert!(
            c1.inner.owner.lock().unwrap().pre_id_buffers.is_empty(),
            "T-L9: pre_id_buffers must be cleared on turn/start timeout"
        );

        // First admission of turn_dup succeeds (and late turn/started for thr_to inserted nothing).
        assert!(c1
            .request(
                "turn/start",
                json!({"threadId":"thr_1","input":[{"type":"text","text":"1"}]})
            )
            .is_ok());
        {
            let o = c1.inner.owner.lock().unwrap();
            assert_eq!(o.guard_count(), 1);
            assert!(o.pre_id_buffers.is_empty(), "6e: late turn/started for timed-out start must insert nothing");
        }

        // Second admission of turn_dup fails as F2 invalid-frame (NOT Ok!).
        let dup_err = c1
            .request(
                "turn/start",
                json!({"threadId":"thr_2","input":[{"type":"text","text":"2"}]})
            )
            .expect_err("T-L9: duplicate admitted turn.id must be refused as F2 invalid-frame");
        assert!(
            dup_err.contains("invalid-frame"),
            "expected invalid-frame, got: {dup_err}"
        );
        let wait_term = Instant::now() + Duration::from_secs(2);
        while Instant::now() < wait_term
            && !sink1
                .engine_events
                .lock()
                .unwrap()
                .iter()
                .any(|(_, v)| v["method"] == "madc/transport-closed")
        {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            sink1.engine_events.lock().unwrap().iter().any(|(_, v)| {
                v["method"] == "madc/transport-closed" && v["params"]["reason"] == "invalid-frame"
            }),
            "T-L9: duplicate turn.id must emit madc/transport-closed(invalid-frame)"
        );
        assert_eq!(c1.inner.owner.lock().unwrap().guard_count(), 0);
        c1.disconnect();
        let _ = peer_done_tx.send(());

        // Case 1: already-completed turn.id reused on same connection is ALSO refused as F2.
        let sink2 = Arc::new(TestSink::default());
        let c2 = SocketClient::connect_existing_with_sink(
            tmp.to_str().unwrap(),
            Arc::clone(&sink2) as Arc<dyn EventSink>,
        )
        .unwrap();
        assert!(c2
            .request(
                "turn/start",
                json!({"threadId":"thr_1","input":[{"type":"text","text":"a"}]})
            )
            .is_ok());
        let wait_zero = Instant::now() + Duration::from_secs(2);
        while Instant::now() < wait_zero && c2.inner.owner.lock().unwrap().guard_count() != 0 {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(c2.inner.owner.lock().unwrap().guard_count(), 0);
        let dup_after_done = c2
            .request(
                "turn/start",
                json!({"threadId":"thr_1","input":[{"type":"text","text":"b"}]})
            )
            .expect_err("T-L9: previously admitted turn.id reused on same connection must be F2");
        assert!(dup_after_done.contains("invalid-frame"), "got: {dup_after_done}");
        c2.disconnect();
        let _ = peer_done_tx.send(());

        // Case 2 (T-L9b): live pre-id buffer overflow with second distinct turn.id -> F2, 1 terminal,
        // pending turn/start fails with L6 connection loss.
        let sink3 = Arc::new(TestSink::default());
        let c3 = SocketClient::connect_existing_with_sink(
            tmp.to_str().unwrap(),
            Arc::clone(&sink3) as Arc<dyn EventSink>,
        )
        .unwrap();
        let ov_rpc_err = c3
            .request(
                "turn/start",
                json!({"threadId":"thr_ov","input":[{"type":"text","text":"ov"}]}),
            )
            .expect_err("T-L9b: pre-id buffer overflow must fail pending turn/start");
        assert_eq!(ov_rpc_err, "engine socket closed before response");
        let wait_ov = Instant::now() + Duration::from_secs(2);
        while Instant::now() < wait_ov
            && !sink3
                .engine_events
                .lock()
                .unwrap()
                .iter()
                .any(|(_, v)| v["method"] == "madc/transport-closed")
        {
            thread::sleep(Duration::from_millis(10));
        }
        let terms3: Vec<_> = sink3
            .engine_events
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, v)| v["method"] == "madc/transport-closed")
            .cloned()
            .collect();
        assert_eq!(terms3.len(), 1, "T-L9b: exactly one terminal");
        assert_eq!(terms3[0].1["params"]["reason"], "invalid-frame");
        assert!(c3.inner.owner.lock().unwrap().pre_id_buffers.is_empty());
        c3.disconnect();
        let _ = peer_done_tx.send(());

        // Case 3 (L5 / T-L9b): live pre-id buffer overflow via `turn/completed` with a DIFFERENT
        // turn.id than the buffered `turn/started` -> F2 invalid-frame, 1 terminal, pending turn/start fails.
        let sink4 = Arc::new(TestSink::default());
        let c4 = SocketClient::connect_existing_with_sink(
            tmp.to_str().unwrap(),
            Arc::clone(&sink4) as Arc<dyn EventSink>,
        )
        .unwrap();
        let ov_comp_rpc_err = c4
            .request(
                "turn/start",
                json!({"threadId":"thr_ov_comp","input":[{"type":"text","text":"ovc"}]}),
            )
            .expect_err("L5 / T-L9b: pre-id buffer overflow on turn/completed must fail pending turn/start");
        assert_eq!(ov_comp_rpc_err, "engine socket closed before response");
        let wait_ovc = Instant::now() + Duration::from_secs(2);
        while Instant::now() < wait_ovc
            && !sink4
                .engine_events
                .lock()
                .unwrap()
                .iter()
                .any(|(_, v)| v["method"] == "madc/transport-closed")
        {
            thread::yield_now();
        }
        let terms4: Vec<_> = sink4
            .engine_events
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, v)| v["method"] == "madc/transport-closed")
            .cloned()
            .collect();
        assert_eq!(terms4.len(), 1, "L5 / T-L9b: exactly one terminal on turn/completed overflow");
        assert_eq!(terms4[0].1["params"]["reason"], "invalid-frame");
        assert!(c4.inner.owner.lock().unwrap().pre_id_buffers.is_empty());
        c4.disconnect();
        let _ = peer_done_tx.send(());

        peer.join().unwrap();
        let _ = std::fs::remove_file(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn shared_child_kill_semantics_worker_deadline_and_no_later_exit_m3() {
        // 1. SharedChild: never kills after reap; never kills twice.
        let c_fast = Command::new("/bin/sh")
            .arg("-c")
            .arg("exit 0")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let sc_fast = SharedChild::new(c_fast);
        assert!(sc_fast.reap_bounded(Duration::from_secs(2)).is_some());
        assert!(!sc_fast.kill_once(), "M-3: must never kill after reap");
        assert_eq!(sc_fast.kill_count(), 0);

        let c_slow = Command::new("/bin/sh")
            .arg("-c")
            .arg("exec sleep 30")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let sc_slow = SharedChild::new(c_slow);
        assert!(sc_slow.kill_once(), "first kill_once must issue kill");
        assert!(!sc_slow.kill_once(), "second kill_once must be a no-op");
        assert_eq!(sc_slow.kill_count(), 1);
        assert!(sc_slow.reap_bounded(Duration::from_secs(2)).is_some());

        // 2. Worker honors caller's short deadline (kills R11 mutation where worker used a fresh
        //    DISCONNECT_STOP_BOUND = 7 s instead of caller's deadline).
        let mut c_r11 = Command::new("/bin/sh")
            .arg("-c")
            .arg("cat >/dev/null; exec sleep 30")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let r11_stdin = c_r11.stdin.take();
        let r11_shared = SharedChild::new(c_r11);
        let r11_stop = Arc::new(Mutex::new(StopState {
            cancel_write: None,
            cancel_stream: None,
            spawned: Some(SpawnedServe {
                child: r11_shared.clone(),
                stdin: r11_stdin,
                stderr_buf: Arc::new(Mutex::new(String::new())),
                stderr_done: None,
                stderr_thread: None,
                initialized: true,
                skip_drop_stop: false,
            }),
            in_flight: None,
            reader_done: Arc::new(AtomicBool::new(true)),
            hooks: None,
        }));
        let t_r11 = Instant::now();
        // Use stop_child_async so ONLY the worker (not caller expiry) enforces the 300 ms deadline!
        stop_child_async(&r11_stop, t_r11 + Duration::from_millis(300));
        let deadline_r11 = t_r11 + Duration::from_secs(2);
        while Instant::now() < deadline_r11 && !r11_shared.is_reaped() {
            thread::sleep(Duration::from_millis(15));
        }
        let r11_elapsed = t_r11.elapsed();
        assert!(
            r11_shared.is_reaped() && r11_elapsed < Duration::from_secs(2),
            "M-3 (R11): worker must honor caller's 300 ms deadline (not fresh 7 s DISCONNECT_STOP_BOUND), elapsed={r11_elapsed:?}"
        );
        assert_eq!(r11_shared.kill_count(), 1);

        // 3. T-L7 stall past DISCONNECT_STOP_BOUND (expiry kills once through SharedChild) AND
        //    "no later Exit" cases (allow-only and confirm_quit-only with NO handle_run_event_exit)
        //    all run concurrently to keep wall-clock time within 8 s.
        let h_tl7 = thread::spawn(|| {
            let mut c = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat >/dev/null; exec sleep 40")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let stdin = c.stdin.take();
            let shared = SharedChild::new(c);
            let stop_arc = Arc::new(Mutex::new(StopState {
                cancel_write: None,
                cancel_stream: None,
                spawned: Some(SpawnedServe {
                    child: shared.clone(),
                    stdin,
                    stderr_buf: Arc::new(Mutex::new(String::new())),
                    stderr_done: None,
                    stderr_thread: None,
                    initialized: true,
                    skip_drop_stop: false,
                }),
                in_flight: None,
                reader_done: Arc::new(AtomicBool::new(true)),
                hooks: Some(Arc::new(TestStopHooks {
                    delay_l7: Some(Duration::from_secs(12)), // stalls past DISCONNECT_STOP_BOUND
                    ..Default::default()
                })),
            }));
            let t0 = Instant::now();
            stop_child(&stop_arc, t0 + DISCONNECT_STOP_BOUND);
            let elapsed = t0.elapsed();
            assert!(
                elapsed >= Duration::from_millis(6500) && elapsed <= Duration::from_millis(8500),
                "T-L7 stall past DISCONNECT_STOP_BOUND must expire at ~7 s, got {elapsed:?}"
            );
            assert!(shared.is_reaped(), "T-L7 expiry must kill and reap child");
            assert_eq!(shared.kill_count(), 1, "T-L7 expiry must kill strictly once");
        });

        let h_no_exit_allow = thread::spawn(|| {
            let tmp = std::env::temp_dir().join(format!(
                "madc-m3-allow-only-{}.sock",
                std::process::id()
            ));
            let _ = std::fs::remove_file(&tmp);
            let l = UnixListener::bind(&tmp).unwrap();
            let (tx, rx) = mpsc::sync_channel::<()>(1);
            let p = thread::spawn(move || {
                let (s, _) = l.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let _ = rx.recv_timeout(Duration::from_secs(12));
            });
            let mut c = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat >/dev/null; exec sleep 40")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let stdin = c.stdin.take();
            let shared = SharedChild::new(c);
            let sink = Arc::new(TestSink::default());
            let cli = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                Some(SpawnedServe {
                    child: shared.clone(),
                    stdin,
                    stderr_buf: Arc::new(Mutex::new(String::new())),
                    stderr_done: None,
                    stderr_thread: None,
                    initialized: true,
                    skip_drop_stop: false,
                }),
                None,
            )
            .unwrap();
            let ctrl = DesktopController::new();
            ctrl.set_client_for_test(cli);

            let t0 = Instant::now();
            // Allow-only: NO handle_run_event_exit call!
            assert_eq!(ctrl.handle_close_or_exit_at(&*sink, t0), CloseDecision::AllowExit);
            let wait_by = t0 + EXIT_BOUND;
            while Instant::now() < wait_by && !shared.is_reaped() {
                thread::sleep(Duration::from_millis(25));
            }
            assert!(
                shared.is_reaped(),
                "M-3: allow-only (no later Exit) must stop/kill child within EXIT_BOUND"
            );
            assert_eq!(shared.kill_count(), 1);
            let _ = tx.send(());
            p.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        });

        let h_no_exit_confirm = thread::spawn(|| {
            let tmp = std::env::temp_dir().join(format!(
                "madc-m3-confirm-only-{}.sock",
                std::process::id()
            ));
            let _ = std::fs::remove_file(&tmp);
            let l = UnixListener::bind(&tmp).unwrap();
            let (tx, rx) = mpsc::sync_channel::<()>(1);
            let p = thread::spawn(move || {
                let (s, _) = l.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let _ = rx.recv_timeout(Duration::from_secs(12));
            });
            let mut c = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat >/dev/null; exec sleep 40")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let stdin = c.stdin.take();
            let shared = SharedChild::new(c);
            let sink = Arc::new(TestSink::default());
            let cli = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                Some(SpawnedServe {
                    child: shared.clone(),
                    stdin,
                    stderr_buf: Arc::new(Mutex::new(String::new())),
                    stderr_done: None,
                    stderr_thread: None,
                    initialized: true,
                    skip_drop_stop: false,
                }),
                None,
            )
            .unwrap();
            cli.inner
                .owner
                .lock()
                .unwrap()
                .in_flight_turn_ids
                .insert("turn_c_only".into(), "thr_c".into());
            let ctrl = DesktopController::new();
            ctrl.set_client_for_test(cli);

            let t0 = Instant::now();
            let CloseDecision::PreventQuitRequested { epoch, request_id } =
                ctrl.handle_close_or_exit_at(&*sink, t0)
            else {
                panic!();
            };
            // confirm_quit-only (Erratum 2 §3.2): hands off and returns promptly, NO handle_run_event_exit!
            assert!(ctrl.confirm_quit_at(epoch, request_id, &*sink, t0).accepted);
            let handoff_elapsed = t0.elapsed();
            assert!(
                handoff_elapsed < Duration::from_millis(500),
                "Erratum 2 §3.2: confirm_quit must hand off and return promptly, got {handoff_elapsed:?}"
            );
            let wait_by = t0 + EXIT_BOUND;
            while Instant::now() < wait_by && !shared.is_reaped() {
                thread::sleep(Duration::from_millis(25));
            }
            assert!(
                shared.is_reaped(),
                "M-3 / Erratum 2 §3.3: confirm_quit-only (no later Exit) must stop/kill child within EXIT_BOUND"
            );
            assert_eq!(shared.kill_count(), 1);
            let _ = tx.send(());
            p.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        });

        h_tl7.join().unwrap();
        h_no_exit_allow.join().unwrap();
        h_no_exit_confirm.join().unwrap();

        // Static guard (M-3): production launcher.rs must NEVER issue raw-pid SIGKILL; all kills
        // must go strictly through SharedChild::kill_once() -> Child::kill().
        let src = include_str!("launcher.rs");
        let tests_start = src.find("#[cfg(test)]\nmod tests").unwrap();
        assert!(
            !src[..tests_start].contains("libc::SIGKILL"),
            "M-3 violation: production launcher.rs must never use raw-pid libc::SIGKILL"
        );
    }

    #[cfg(unix)]
    #[test]
    fn id_length_bounds_and_l6_error_and_reader_relock_phase_l1_l2_l4() {
        // L-1: id length 128 accepted / 129 refused (direct + via validate_rpc_params).
        let id_128 = "a".repeat(128);
        let id_129 = "a".repeat(129);
        assert!(is_valid_id(&id_128), "L-1: 128-char id must be accepted");
        assert!(!is_valid_id(&id_129), "L-1: 129-char id must be refused");
        assert!(validate_rpc_params("thread/start", &json!({ "seatId": id_128 })).is_ok());
        assert!(validate_rpc_params("thread/start", &json!({ "seatId": id_129 })).is_err());

        // L-2: exact L6 string "engine socket closed before response" on leaving Open.
        let sink = TestSink::default();
        for close_kind in ["terminated", "closed"] {
            let mut o = ClientOwner::new(42);
            o.phase = LifecyclePhase::Open;
            let (tx, rx) = mpsc::sync_channel::<Result<Value, String>>(1);
            o.pending.insert(
                7,
                PendingRpc {
                    method: "room/inspect".to_string(),
                    params: json!({}),
                    thread_id: None,
                    reply_tx: tx,
                },
            );
            if close_kind == "terminated" {
                assert!(o.enter_terminated("eof"));
            } else {
                assert!(o.close_to_closed("disconnect", &sink));
            }
            let err = rx
                .recv_timeout(Duration::from_millis(200))
                .expect("waiter must be notified")
                .expect_err("waiter must fail on leaving Open");
            assert_eq!(
                err, "engine socket closed before response",
                "L-2 ({close_kind}): must use exact L6 string"
            );
        }

        // L-4: reader re-checks phase after relocking following validate_rpc_result.
        // Close the owner deterministically inside `on_before_response_relock` and assert the
        // waiter gets exact L6 string (NOT Ok) and guard_count stays 0.
        let tmp = std::env::temp_dir().join(format!("madc-l4-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let listener = UnixListener::bind(&tmp).unwrap();
        let (peer_done_tx, peer_done_rx) = mpsc::sync_channel::<()>(1);
        let peer = thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut w = s.try_clone().unwrap();
            let mut r = BufReader::new(s);
            let mut buf = Vec::new();
            let BoundedLine::Line(req1) = read_bounded_line(&mut r, &mut buf) else { panic!() };
            let v1: Value = serde_json::from_str(&req1).unwrap();
            writeln!(w, "{}", json!({"id":v1["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
            w.flush().unwrap();

            let BoundedLine::Line(req2) = read_bounded_line(&mut r, &mut buf) else { panic!() };
            let v2: Value = serde_json::from_str(&req2).unwrap();
            writeln!(
                w,
                "{}",
                json!({
                    "id": v2["id"],
                    "result": {
                        "turn": {
                            "id": "turn_l4",
                            "threadId": "thr_l4",
                            "status": "inProgress",
                            "items": [],
                            "error": null,
                            "startedAt": 100,
                            "completedAt": null
                        }
                    }
                })
            )
            .unwrap();
            w.flush().unwrap();
            let _ = peer_done_rx.recv_timeout(Duration::from_secs(5));
        });

        let sink_l4 = Arc::new(TestSink::default());
        let owner_holder: Arc<Mutex<Option<Arc<Mutex<ClientOwner>>>>> = Arc::new(Mutex::new(None));
        let owner_h = Arc::clone(&owner_holder);
        let sink_h = Arc::clone(&sink_l4);
        let hooks = Arc::new(TestStopHooks {
            on_before_response_relock: Some(Arc::new(move || {
                if let Some(o_arc) = owner_h.lock().unwrap().as_ref() {
                    let mut o = o_arc.lock().unwrap();
                    o.close_to_closed("disconnect", &*sink_h);
                }
            })),
            ..Default::default()
        });
        let client = SocketClient::connect_existing_with_sink_and_hooks(
            tmp.to_str().unwrap(),
            Arc::clone(&sink_l4) as Arc<dyn EventSink>,
            None,
            Some(hooks),
        )
        .unwrap();
        *owner_holder.lock().unwrap() = Some(Arc::clone(&client.inner.owner));

        let err = client
            .request(
                "turn/start",
                json!({"threadId":"thr_l4","input":[{"type":"text","text":"hi"}]}),
            )
            .expect_err("L-4: closing between validation and relock must fail waiter, not return Ok");
        assert_eq!(
            err, "engine socket closed before response",
            "L-4: waiter must receive exact L6 error string"
        );
        assert_eq!(
            client.inner.owner.lock().unwrap().guard_count(),
            0,
            "L-4: closed owner must NOT admit turn into guard"
        );

        let _ = peer_done_tx.send(());
        client.disconnect();
        peer.join().unwrap();
        let _ = std::fs::remove_file(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn disconnect_waits_for_stop_within_disconnect_stop_bound_g_n7() {
        // G-N7 (AM2 §6 item 4): disconnect_engine / R4 cleanup MUST wait for the stop within
        // DISCONNECT_STOP_BOUND (7 s) before returning (kills no-wait mutation at close_and_stop).
        let tmp = std::env::temp_dir().join(format!("madc-gn7-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let listener = UnixListener::bind(&tmp).unwrap();
        let (peer_done_tx, peer_done_rx) = mpsc::sync_channel::<()>(1);
        let peer = thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut w = s.try_clone().unwrap();
            let mut r = BufReader::new(s);
            let mut buf = Vec::new();
            let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else {
                panic!();
            };
            let v: Value = serde_json::from_str(&req).unwrap();
            writeln!(
                w,
                "{}",
                json!({
                    "id": v["id"],
                    "result": {
                        "protocolVersion": "madc-m1/1",
                        "serverInfo": { "name": "madc-engine", "version": "0.0.0" }
                    }
                })
            )
            .unwrap();
            w.flush().unwrap();
            let _ = peer_done_rx.recv_timeout(Duration::from_secs(10));
        });

        let mut child = Command::new("/bin/sh")
            .arg("-c")
            .arg("cat >/dev/null; exit 0")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let child_pid = child.id();
        let child_stdin = child.stdin.take();
        let shared = SharedChild::new(child);
        let spawned = SpawnedServe {
            child: shared.clone(),
            stdin: child_stdin,
            stderr_buf: Arc::new(Mutex::new(String::new())),
            stderr_done: None,
            stderr_thread: None,
            initialized: true,
            skip_drop_stop: false,
        };
        let hooks = Arc::new(TestStopHooks {
            delay_l7: Some(Duration::from_millis(550)),
            ..Default::default()
        });
        let sink = Arc::new(TestSink::default());
        let client = SocketClient::connect_existing_with_sink_and_hooks(
            tmp.to_str().unwrap(),
            Arc::clone(&sink) as Arc<dyn EventSink>,
            Some(spawned),
            Some(hooks),
        )
        .unwrap();
        let ctrl = DesktopController::new();
        ctrl.set_client_for_test(client.clone());

        let t0 = Instant::now();
        ctrl.disconnect_engine_blocking()
            .expect("disconnect_engine_blocking must succeed");
        let elapsed = t0.elapsed();

        assert!(
            shared.is_reaped(),
            "G-N7: close_and_stop / disconnect_engine must NOT return before child is stopped and reaped"
        );
        assert!(
            elapsed >= Duration::from_millis(500)
                && elapsed <= DISCONNECT_STOP_BOUND + Duration::from_millis(500),
            "G-N7: disconnect must wait for stop within DISCONNECT_STOP_BOUND, got {elapsed:?}"
        );
        unsafe {
            assert_ne!(
                libc::kill(child_pid as libc::pid_t, 0),
                0,
                "G-N7: child must be dead upon return from disconnect_engine"
            );
        }

        let _ = peer_done_tx.send(());
        peer.join().unwrap();
        let _ = std::fs::remove_file(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn queued_writer_computes_write_timeout_after_acquiring_write_half_n1() {
        // N-1 (Argus A17): a writer queued on `write_half` must compute its socket write timeout
        // AFTER acquiring `write_half`, so wait time + write time never exceeds the request deadline.
        let tmp = std::env::temp_dir().join(format!("madc-n1-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let listener = UnixListener::bind(&tmp).unwrap();
        let (peer_done_tx, peer_done_rx) = mpsc::sync_channel::<()>(1);
        let peer = thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut w = s.try_clone().unwrap();
            let mut r = BufReader::new(s);
            let mut buf = Vec::new();
            let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else {
                panic!();
            };
            let v: Value = serde_json::from_str(&req).unwrap();
            writeln!(
                w,
                "{}",
                json!({
                    "id": v["id"],
                    "result": {
                        "protocolVersion": "madc-m1/1",
                        "serverInfo": { "name": "madc-engine", "version": "0.0.0" }
                    }
                })
            )
            .unwrap();
            w.flush().unwrap();
            // Never read another byte so the Unix send buffer fills and subsequent writes block.
            let _ = peer_done_rx.recv_timeout(Duration::from_secs(10));
            drop((r, w));
        });

        let sink = Arc::new(TestSink::default());
        let client = SocketClient::connect_existing_with_sink(
            tmp.to_str().unwrap(),
            Arc::clone(&sink) as Arc<dyn EventSink>,
        )
        .unwrap();

        // Pre-fill the kernel socket send buffer so the queued writer's `write_all` blocks until SO_SNDTIMEO.
        let big = "y".repeat(60 * 1024);
        let _ = client.request_with_deadline(
            "turn/start",
            json!({ "threadId": "thr_n1_fill", "input": [{ "type": "text", "text": big }] }),
            Instant::now() + Duration::from_millis(80),
        );

        // Hold `write_half` for 600 ms (synchronized via channel) while a queued writer with a
        // 900 ms total deadline enters `request_with_deadline`.
        // Production computes write_rem AFTER lock (900 - 600 = 300 ms -> total ~900 ms).
        // Pre-lock computation sets SO_SNDTIMEO = 900 ms AFTER 600 ms wait -> total ~1500 ms!
        let (locked_tx, locked_rx) = mpsc::sync_channel::<()>(1);
        let c_hold = client.clone();
        let holder = thread::spawn(move || {
            let _wg = c_hold.inner.write_half.lock().unwrap();
            let _ = locked_tx.send(());
            thread::sleep(Duration::from_millis(600));
        });
        locked_rx.recv().unwrap();

        let t0 = Instant::now();
        let err = client
            .request_with_deadline(
                "turn/start",
                json!({ "threadId": "thr_n1_q", "input": [{ "type": "text", "text": big }] }),
                t0 + Duration::from_millis(900),
            )
            .expect_err("queued writer on full socket buffer must fail within deadline");
        let elapsed = t0.elapsed();
        holder.join().unwrap();

        assert!(
            err.contains("socket write failed") || err.contains("timed out"),
            "unexpected error: {err}"
        );
        assert!(
            elapsed >= Duration::from_millis(750) && elapsed < Duration::from_millis(1250),
            "N-1 (A17): queued writer exceeded its 900 ms deadline (write_rem must be computed AFTER acquiring write_half), got {elapsed:?}"
        );

        let _ = peer_done_tx.send(());
        client.disconnect();
        peer.join().unwrap();
        let _ = std::fs::remove_file(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn erratum1_cancel_pipe_entry_race_100x_t_l7e_1() {
        // Erratum 1 §4 (T-L7e-1): 100 iterations in one test, fresh socket pair each time,
        // silent peer held open, barrier release at `on_before_poll` (ZERO sleep sync).
        // Both cancel-pipe write and shutdown(Shutdown::Both) are real.
        let pid = std::process::id();
        for iter in 0..100u32 {
            let tmp = std::env::temp_dir().join(format!("madc-tl7e1-{pid}-{iter}.sock"));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let (peer_done_tx, peer_done_rx) = mpsc::sync_channel::<()>(1);
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else {
                    panic!();
                };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(
                    w,
                    "{}",
                    json!({
                        "id": v["id"],
                        "result": {
                            "protocolVersion": "madc-m1/1",
                            "serverInfo": { "name": "madc-engine", "version": "0.0.0" }
                        }
                    })
                )
                .unwrap();
                w.flush().unwrap();
                // Silent peer stays open until the iteration finishes.
                let _ = peer_done_rx.recv_timeout(Duration::from_secs(5));
                drop((r, w));
            });

            let barrier = Arc::new(std::sync::Barrier::new(2));
            let b_reader = Arc::clone(&barrier);
            let tripped = Arc::new(AtomicBool::new(false));
            let tripped_r = Arc::clone(&tripped);
            let hooks = Arc::new(TestStopHooks {
                on_before_poll: Some(Arc::new(move || {
                    if !tripped_r.swap(true, Ordering::AcqRel) {
                        b_reader.wait();
                    }
                })),
                ..Default::default()
            });

            let sink = Arc::new(TestSink::default());
            let client = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                None,
                Some(hooks),
            )
            .expect("connect");

            // Release the reader at the exact entry of poll() and immediately issue cancel.
            barrier.wait();
            client.close_and_stop("disconnect", Instant::now() + DISCONNECT_STOP_BOUND);

            let dl = Instant::now() + Duration::from_secs(2);
            while !client.reader_done() && Instant::now() < dl {
                thread::yield_now();
            }
            assert!(
                client.reader_done(),
                "T-L7e-1 iter {iter}: reader must wake within 2 s under entry race"
            );
            // Reader must emit nothing; only close_to_closed's single `disconnect` terminal exists.
            let evs = sink.engine_events.lock().unwrap();
            assert_eq!(
                evs.len(),
                1,
                "T-L7e-1 iter {iter}: expected exactly 1 disconnect terminal (0 reader emits), got {:?}",
                *evs
            );
            assert_eq!(evs[0].1["method"], "madc/transport-closed");
            assert_eq!(evs[0].1["params"]["reason"], "disconnect");
            drop(evs);

            let _ = peer_done_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }
    }

    #[cfg(unix)]
    #[test]
    fn erratum1_pipe_alone_shutdown_alone_and_epipe_t_l7e_2_3() {
        let pid = std::process::id();

        // 1. (T-L7e-2) Pipe alone wakes a parked reader (`shutdown` stubbed out, pipe write real).
        //    Kills mutations: (i) remove cancel-pipe write; (iii) replace poll with bare read().
        {
            let tmp = std::env::temp_dir().join(format!("madc-tl7e2-{pid}.sock"));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let (peer_done_tx, peer_done_rx) = mpsc::sync_channel::<()>(1);
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let _ = peer_done_rx.recv_timeout(Duration::from_secs(5));
                drop((r, w));
            });

            let (poll_tx, poll_rx) = mpsc::sync_channel::<()>(1);
            let sent = Arc::new(AtomicBool::new(false));
            let sent_c = Arc::clone(&sent);
            let pipe_ran = Arc::new(AtomicBool::new(false));
            let pipe_ran_c = Arc::clone(&pipe_ran);
            let hooks = Arc::new(TestStopHooks {
                stub_shutdown: true,
                on_before_poll: Some(Arc::new(move || {
                    if !sent_c.swap(true, Ordering::AcqRel) {
                        let _ = poll_tx.send(());
                    }
                })),
                on_cancel_pipe_write: Some(Arc::new(move |r| {
                    if r.is_ok() {
                        pipe_ran_c.store(true, Ordering::Release);
                    }
                })),
                ..Default::default()
            });

            let sink = Arc::new(TestSink::default());
            let client = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                None,
                Some(hooks),
            )
            .unwrap();
            poll_rx.recv_timeout(Duration::from_secs(2)).expect("reader reached poll");
            client.close_and_stop("disconnect", Instant::now() + DISCONNECT_STOP_BOUND);

            let dl = Instant::now() + Duration::from_secs(2);
            while !client.reader_done() && Instant::now() < dl {
                thread::yield_now();
            }
            assert!(pipe_ran.load(Ordering::Acquire), "T-L7e-2: cancel-pipe write must run");
            assert!(
                client.reader_done(),
                "T-L7e-2: cancel pipe alone must wake parked reader when shutdown is stubbed"
            );

            let _ = peer_done_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }

        // 2. (T-L7e-3) `shutdown` alone wakes a parked reader AND silent peer's read returns EOF.
        //    Kills mutation: (ii) remove shutdown(Shutdown::Both).
        {
            let tmp = std::env::temp_dir().join(format!("madc-tl7e3-{pid}.sock"));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let (peer_eof_tx, peer_eof_rx) = mpsc::sync_channel::<std::io::Result<usize>>(1);
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                // Silent peer blocks reading on its socket; must see EOF when client calls shutdown.
                let mut raw = r.into_inner();
                let mut probe = [0u8; 16];
                let res = raw.read(&mut probe);
                let _ = peer_eof_tx.send(res);
                drop((raw, w));
            });

            let (poll_tx, poll_rx) = mpsc::sync_channel::<()>(1);
            let sent = Arc::new(AtomicBool::new(false));
            let sent_c = Arc::clone(&sent);
            let shut_ran = Arc::new(AtomicBool::new(false));
            let shut_ran_c = Arc::clone(&shut_ran);
            let hooks = Arc::new(TestStopHooks {
                stub_cancel_pipe_write: true,
                on_before_poll: Some(Arc::new(move || {
                    if !sent_c.swap(true, Ordering::AcqRel) {
                        let _ = poll_tx.send(());
                    }
                })),
                on_shutdown: Some(Arc::new(move |r| {
                    if r.is_ok() {
                        shut_ran_c.store(true, Ordering::Release);
                    }
                })),
                ..Default::default()
            });

            let sink = Arc::new(TestSink::default());
            let client = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                None,
                Some(Arc::clone(&hooks)),
            )
            .unwrap();
            poll_rx.recv_timeout(Duration::from_secs(2)).expect("reader reached poll");
            client.close_and_stop("disconnect", Instant::now() + DISCONNECT_STOP_BOUND);

            let dl = Instant::now() + Duration::from_secs(2);
            while !client.reader_done() && Instant::now() < dl {
                thread::yield_now();
            }
            assert!(shut_ran.load(Ordering::Acquire), "T-L7e-3: shutdown(Both) must run");
            assert!(
                client.reader_done(),
                "T-L7e-3: shutdown alone must wake parked reader"
            );
            let peer_read = peer_eof_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("T-L7e-3: silent peer read must observe EOF within 2 s");
            assert_eq!(
                peer_read.expect("peer read ok"),
                0,
                "T-L7e-3: silent peer must observe EOF (0 bytes) so engine sees connection go"
            );

            drop(hooks);
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }

        // 3. EPIPE path (Erratum 1 §3.4 & §4 line 81): read end already closed -> raw write sees
        //    EPIPE, write_cancel_pipe ignores EPIPE and returns Ok(()) without SIGPIPE process death.
        {
            let (read_fd, write_fd) = create_cancel_pipe().expect("create cancel pipe");
            drop(read_fd);
            let byte: [u8; 1] = [1];
            let raw_rc = unsafe {
                libc::write(write_fd.as_raw_fd(), byte.as_ptr() as *const libc::c_void, 1)
            };
            assert_eq!(raw_rc, -1, "raw write to closed-read pipe must fail");
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::EPIPE),
                "expected EPIPE when read end is closed"
            );
            assert!(
                write_cancel_pipe(write_fd.as_raw_fd()).is_ok(),
                "write_cancel_pipe must ignore EPIPE and return Ok(()) without terminating process"
            );
        }

        // 4. Pre-Open cancel-pipe creation failure (Erratum 1 §3.2): fails with Err, emits nothing.
        {
            let tmp = std::env::temp_dir().join(format!("madc-tl7e-pipefail-{pid}.sock"));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
            });
            let sink = Arc::new(TestSink::default());
            let hooks = Arc::new(TestStopHooks {
                fail_cancel_pipe_create: true,
                ..Default::default()
            });
            let err = match SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                None,
                Some(hooks),
            ) {
                Ok(_) => panic!("pipe creation failure must fail connect pre-Open"),
                Err(e) => e,
            };
            assert!(err.contains("cancel pipe"), "unexpected error: {err}");
            assert!(sink.engine_events.lock().unwrap().is_empty());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }
    }

    #[cfg(unix)]
    #[test]
    fn erratum1_cancel_no_owner_poll_rules_and_hup_lifetime_t_l7e_4_5_6_7() {
        let pid = std::process::id();

        // 1. (T-L7e-4) Cancel NEVER takes the owner and NEVER emits.
        //    Hold `owner` lock across cancel -> reader MUST still exit within 2 s and emit 0 events.
        {
            let tmp = std::env::temp_dir().join(format!("madc-tl7e4-{pid}.sock"));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let (peer_done_tx, peer_done_rx) = mpsc::sync_channel::<()>(1);
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let _ = peer_done_rx.recv_timeout(Duration::from_secs(5));
                drop((r, w));
            });

            let (poll_tx, poll_rx) = mpsc::sync_channel::<()>(1);
            let sent = Arc::new(AtomicBool::new(false));
            let sent_c = Arc::clone(&sent);
            let hooks = Arc::new(TestStopHooks {
                on_before_poll: Some(Arc::new(move || {
                    if !sent_c.swap(true, Ordering::AcqRel) {
                        let _ = poll_tx.send(());
                    }
                })),
                ..Default::default()
            });

            let sink = Arc::new(TestSink::default());
            let client = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                None,
                Some(hooks),
            )
            .unwrap();
            poll_rx.recv_timeout(Duration::from_secs(2)).expect("reader reached poll");

            // Hold owner lock while stop_child writes cancel pipe + shutdown!
            let held_owner = client.inner.owner.lock().unwrap();
            stop_child(&client.inner.stop_state, Instant::now() + DISCONNECT_STOP_BOUND);
            let dl = Instant::now() + Duration::from_secs(2);
            while !client.reader_done() && Instant::now() < dl {
                thread::yield_now();
            }
            assert!(
                client.reader_done(),
                "T-L7e-4: cancelled reader must exit WITHOUT acquiring owner lock"
            );
            assert!(
                matches!(held_owner.phase, LifecyclePhase::Open),
                "T-L7e-4: cancel must not alter owner phase"
            );
            assert!(
                sink.engine_events.lock().unwrap().is_empty(),
                "T-L7e-4: cancelled reader must emit NOTHING"
            );
            drop(held_owner);

            // Now cleanly close client -> exactly 1 terminal from close_to_closed.
            client.close_and_stop("disconnect", Instant::now() + DISCONNECT_STOP_BOUND);
            let evs = sink.engine_events.lock().unwrap();
            assert_eq!(evs.len(), 1);
            assert_eq!(evs[0].1["params"]["reason"], "disconnect");
            drop(evs);

            let _ = peer_done_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }

        // 2. (T-L7e-5) Poll rules with injected poll_seam:
        //    - Every call asserts timeout == -1.
        //    - EINTR x2 retried cleanly (not error, not terminal), then normal frame + socket POLLHUP -> eof.
        //    - Cancel POLLIN together with ready socket POLLIN -> cancel wins (no owner, no emit).
        //    - Cancel POLLHUP / POLLERR / POLLNVAL while Open -> read-error via owner.
        //    - Cancel POLLHUP after Closed -> no-op (0 extra terminals).
        {
            // 2a. timeout == -1, EINTR x2, normal frame, socket POLLHUP -> eof.
            let tmp = std::env::temp_dir().join(format!("madc-tl7e5a-{pid}.sock"));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let BoundedLine::Line(req2) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v2: Value = serde_json::from_str(&req2).unwrap();
                writeln!(w, "{}", json!({"id":v2["id"],"result":{"room":{"home":"/tmp","threads":[],"counts":{"threads":0,"pass":0,"warn":0,"fail":0,"openDecisions":0}}}})).unwrap();
                w.flush().unwrap();
                // Close peer cleanly -> socket POLLHUP -> blocking read() returns 0 -> eof.
                drop((r, w));
            });

            let eintr_left = Arc::new(AtomicU64::new(2));
            let eintr_c = Arc::clone(&eintr_left);
            let bad_timeout = Arc::new(AtomicBool::new(false));
            let bad_to_c = Arc::clone(&bad_timeout);
            let poll_calls = Arc::new(AtomicU64::new(0));
            let poll_calls_c = Arc::clone(&poll_calls);
            let seam: PollFn = Arc::new(move |pfds, timeout| {
                poll_calls_c.fetch_add(1, Ordering::AcqRel);
                if timeout != -1 {
                    bad_to_c.store(true, Ordering::Release);
                }
                if eintr_c.load(Ordering::Acquire) > 0 {
                    eintr_c.fetch_sub(1, Ordering::AcqRel);
                    return Err(std::io::Error::from_raw_os_error(libc::EINTR));
                }
                let rc = unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, timeout) };
                if rc < 0 {
                    Err(std::io::Error::last_os_error())
                } else {
                    Ok(rc)
                }
            });

            let sink = Arc::new(TestSink::default());
            let client = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                None,
                Some(Arc::new(TestStopHooks {
                    poll_seam: Some(seam),
                    ..Default::default()
                })),
            )
            .unwrap();
            let res = client
                .request("room/inspect", json!({}))
                .expect("T-L7e-5: EINTR x2 must retry cleanly without breaking RPC");
            assert_eq!(res["room"]["counts"]["threads"], 0);
            let dl = Instant::now() + Duration::from_secs(2);
            while Instant::now() < dl
                && !sink
                    .engine_events
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|(_, v)| v["method"] == "madc/transport-closed")
            {
                thread::yield_now();
            }
            assert!(!bad_timeout.load(Ordering::Acquire), "T-L7e-5: poll timeout MUST be -1 on every call");
            assert!(poll_calls.load(Ordering::Acquire) >= 3);
            let terms: Vec<_> = sink
                .engine_events
                .lock()
                .unwrap()
                .iter()
                .filter(|(_, v)| v["method"] == "madc/transport-closed")
                .cloned()
                .collect();
            assert_eq!(terms.len(), 1);
            assert_eq!(terms[0].1["params"]["reason"], "eof");
            client.disconnect();
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);

            // 2b. Cancel POLLIN together with ready socket POLLIN -> cancel wins (no owner, no emit).
            let tmp2 = std::env::temp_dir().join(format!("madc-tl7e5b-{pid}.sock"));
            let _ = std::fs::remove_file(&tmp2);
            let listener2 = UnixListener::bind(&tmp2).unwrap();
            let (p2_tx, p2_rx) = mpsc::sync_channel::<()>(1);
            let peer2 = thread::spawn(move || {
                let (s, _) = listener2.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let _ = p2_rx.recv_timeout(Duration::from_secs(5));
            });

            let (go_tx, go_rx) = mpsc::sync_channel::<()>(1);
            let go_rx = Arc::new(Mutex::new(go_rx));
            let seam_both: PollFn = Arc::new(move |pfds, timeout| {
                assert_eq!(timeout, -1, "T-L7e-5: timeout must be -1");
                let _ = go_rx.lock().unwrap().recv_timeout(Duration::from_secs(2));
                pfds[0].revents = libc::POLLIN;
                pfds[1].revents = libc::POLLIN;
                Ok(2)
            });
            let sink2 = Arc::new(TestSink::default());
            let cli2 = SocketClient::connect_existing_with_sink_and_hooks(
                tmp2.to_str().unwrap(),
                Arc::clone(&sink2) as Arc<dyn EventSink>,
                None,
                Some(Arc::new(TestStopHooks {
                    poll_seam: Some(seam_both),
                    ..Default::default()
                })),
            )
            .unwrap();
            // Hold owner while releasing simultaneous socket POLLIN + cancel POLLIN.
            let held = cli2.inner.owner.lock().unwrap();
            let _ = go_tx.send(());
            let dl = Instant::now() + Duration::from_secs(2);
            while !cli2.reader_done() && Instant::now() < dl {
                thread::yield_now();
            }
            assert!(cli2.reader_done(), "T-L7e-5: cancel POLLIN wins over ready socket POLLIN without locking owner");
            assert!(sink2.engine_events.lock().unwrap().is_empty());
            drop(held);
            cli2.disconnect();
            let _ = p2_tx.send(());
            peer2.join().unwrap();
            let _ = std::fs::remove_file(&tmp2);

            // 2c. Cancel POLLHUP / POLLERR / POLLNVAL while Open -> read-error via owner.
            for (idx, flag) in [libc::POLLHUP, libc::POLLERR, libc::POLLNVAL].into_iter().enumerate() {
                let tmp3 = std::env::temp_dir().join(format!("madc-tl7e5c-{pid}-{idx}.sock"));
                let _ = std::fs::remove_file(&tmp3);
                let listener3 = UnixListener::bind(&tmp3).unwrap();
                let (p3_tx, p3_rx) = mpsc::sync_channel::<()>(1);
                let peer3 = thread::spawn(move || {
                    let (s, _) = listener3.accept().unwrap();
                    let mut w = s.try_clone().unwrap();
                    let mut r = BufReader::new(s);
                    let mut buf = Vec::new();
                    let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                    let v: Value = serde_json::from_str(&req).unwrap();
                    writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                    w.flush().unwrap();
                    let _ = p3_rx.recv_timeout(Duration::from_secs(5));
                });
                let seam_err: PollFn = Arc::new(move |pfds, timeout| {
                    assert_eq!(timeout, -1);
                    pfds[1].revents = flag;
                    Ok(1)
                });
                let sink3 = Arc::new(TestSink::default());
                let cli3 = SocketClient::connect_existing_with_sink_and_hooks(
                    tmp3.to_str().unwrap(),
                    Arc::clone(&sink3) as Arc<dyn EventSink>,
                    None,
                    Some(Arc::new(TestStopHooks {
                        poll_seam: Some(seam_err),
                        ..Default::default()
                    })),
                )
                .unwrap();
                let dl = Instant::now() + Duration::from_secs(2);
                while Instant::now() < dl
                    && !sink3
                        .engine_events
                        .lock()
                        .unwrap()
                        .iter()
                        .any(|(_, v)| v["method"] == "madc/transport-closed")
                {
                    thread::yield_now();
                }
                let terms: Vec<_> = sink3
                    .engine_events
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|(_, v)| v["method"] == "madc/transport-closed")
                    .cloned()
                    .collect();
                assert_eq!(terms.len(), 1, "T-L7e-5 flag={flag}: must emit exactly 1 read-error terminal");
                assert_eq!(terms[0].1["params"]["reason"], "read-error");
                cli3.disconnect();
                let _ = p3_tx.send(());
                peer3.join().unwrap();
                let _ = std::fs::remove_file(&tmp3);
            }

            // Static L8 check: PollCancelReader never sets SO_RCVTIMEO or O_NONBLOCK on socket.
            let src = include_str!("launcher.rs");
            let pcr_start = src.find("struct PollCancelReader").unwrap();
            let pcr_end = src[pcr_start..].find("struct StopInFlight").unwrap() + pcr_start;
            let pcr_src = &src[pcr_start..pcr_end];
            assert!(!pcr_src.contains("set_read_timeout"), "L8: PollCancelReader must never call set_read_timeout");
            assert!(!pcr_src.contains("set_nonblocking"), "Erratum 1 §3.3 item 5: reader socket must stay blocking");
        }

        // 3. (T-L7e-6) Write-end lifetime: closing cancel write end while Open produces a defined
        //    `read-error` terminal inside owner (a silent reader_done fails the test).
        {
            let tmp = std::env::temp_dir().join(format!("madc-tl7e6-{pid}.sock"));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let (p_tx, p_rx) = mpsc::sync_channel::<()>(1);
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let _ = p_rx.recv_timeout(Duration::from_secs(5));
            });

            let (poll_tx, poll_rx) = mpsc::sync_channel::<()>(1);
            let sent = Arc::new(AtomicBool::new(false));
            let sent_c = Arc::clone(&sent);
            let hooks = Arc::new(TestStopHooks {
                on_before_poll: Some(Arc::new(move || {
                    if !sent_c.swap(true, Ordering::AcqRel) {
                        let _ = poll_tx.send(());
                    }
                })),
                ..Default::default()
            });

            let sink = Arc::new(TestSink::default());
            let client = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                None,
                Some(hooks),
            )
            .unwrap();
            poll_rx.recv_timeout(Duration::from_secs(2)).expect("reader reached poll");

            // Close cancel write end prematurely while Open (no pipe write, no shutdown).
            client.close_cancel_write_for_test();

            let dl = Instant::now() + Duration::from_secs(2);
            while Instant::now() < dl
                && (!client.reader_done()
                    || !sink
                        .engine_events
                        .lock()
                        .unwrap()
                        .iter()
                        .any(|(_, v)| v["method"] == "madc/transport-closed"))
            {
                thread::yield_now();
            }
            assert!(client.reader_done(), "T-L7e-6: reader must exit on cancel-fd POLLHUP");
            let terms: Vec<_> = sink
                .engine_events
                .lock()
                .unwrap()
                .iter()
                .filter(|(_, v)| v["method"] == "madc/transport-closed")
                .cloned()
                .collect();
            assert_eq!(
                terms.len(),
                1,
                "T-L7e-6: closing write end while Open MUST produce a read-error terminal (not silent exit)"
            );
            assert_eq!(terms[0].1["params"]["reason"], "read-error");

            client.disconnect();
            let _ = p_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }

        // 4. (T-L7e-7) Cancel-fd POLLHUP racing entry to Closed:
        //    (a) Deterministic post-Closed HUP is a no-op (exactly 1 terminal, stays Closed).
        //    (b) 30-rep barrier race between closing write end and entering Closed -> ALWAYS 1 terminal.
        {
            // (a) Post-Closed HUP is a no-op.
            let tmp = std::env::temp_dir().join(format!("madc-tl7e7-post-{pid}.sock"));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let (p_tx, p_rx) = mpsc::sync_channel::<()>(1);
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let _ = p_rx.recv_timeout(Duration::from_secs(5));
            });

            let (poll_tx, poll_rx) = mpsc::sync_channel::<()>(1);
            let sent = Arc::new(AtomicBool::new(false));
            let sent_c = Arc::clone(&sent);
            let hooks = Arc::new(TestStopHooks {
                stub_cancel_pipe_write: true,
                stub_shutdown: true,
                on_before_poll: Some(Arc::new(move || {
                    if !sent_c.swap(true, Ordering::AcqRel) {
                        let _ = poll_tx.send(());
                    }
                })),
                ..Default::default()
            });
            let sink = Arc::new(TestSink::default());
            let client = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                None,
                Some(Arc::clone(&hooks)),
            )
            .unwrap();
            poll_rx.recv_timeout(Duration::from_secs(2)).expect("reader reached poll");

            // Transition to Closed WITHOUT waking the reader (both pipe write & shutdown stubbed).
            client.close_and_stop("disconnect", Instant::now() + DISCONNECT_STOP_BOUND);
            assert!(matches!(client.inner.owner.lock().unwrap().phase, LifecyclePhase::Closed));
            // Now close the cancel write end -> delivers pure POLLHUP after Closed!
            client.close_cancel_write_for_test();

            let dl = Instant::now() + Duration::from_secs(2);
            while !client.reader_done() && Instant::now() < dl {
                thread::yield_now();
            }
            assert!(client.reader_done(), "T-L7e-7: reader must exit on post-Closed POLLHUP");
            assert!(matches!(client.inner.owner.lock().unwrap().phase, LifecyclePhase::Closed));
            let terms: Vec<_> = sink
                .engine_events
                .lock()
                .unwrap()
                .iter()
                .filter(|(_, v)| v["method"] == "madc/transport-closed")
                .cloned()
                .collect();
            assert_eq!(terms.len(), 1, "T-L7e-7: post-Closed HUP must emit NO second terminal");
            assert_eq!(terms[0].1["params"]["reason"], "disconnect");

            let _ = p_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);

            // (b) 30-rep barrier race between cancel-fd POLLHUP and entry to Closed.
            for rep in 0..30u32 {
                let tmp_r = std::env::temp_dir().join(format!("madc-tl7e7-race-{pid}-{rep}.sock"));
                let _ = std::fs::remove_file(&tmp_r);
                let l_r = UnixListener::bind(&tmp_r).unwrap();
                let (ptx, prx) = mpsc::sync_channel::<()>(1);
                let peer_r = thread::spawn(move || {
                    let (s, _) = l_r.accept().unwrap();
                    let mut w = s.try_clone().unwrap();
                    let mut r = BufReader::new(s);
                    let mut buf = Vec::new();
                    let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                    let v: Value = serde_json::from_str(&req).unwrap();
                    writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                    w.flush().unwrap();
                    let _ = prx.recv_timeout(Duration::from_secs(5));
                });

                let (poll_tx, poll_rx) = mpsc::sync_channel::<()>(1);
                let sent = Arc::new(AtomicBool::new(false));
                let sent_c = Arc::clone(&sent);
                let hooks_r = Arc::new(TestStopHooks {
                    stub_cancel_pipe_write: true,
                    stub_shutdown: true,
                    on_before_poll: Some(Arc::new(move || {
                        if !sent_c.swap(true, Ordering::AcqRel) {
                            let _ = poll_tx.send(());
                        }
                    })),
                    ..Default::default()
                });
                let sink_r = Arc::new(TestSink::default());
                let cli_r = SocketClient::connect_existing_with_sink_and_hooks(
                    tmp_r.to_str().unwrap(),
                    Arc::clone(&sink_r) as Arc<dyn EventSink>,
                    None,
                    Some(Arc::clone(&hooks_r)),
                )
                .unwrap();
                poll_rx.recv_timeout(Duration::from_secs(2)).expect("reader reached poll");

                let bar = Arc::new(std::sync::Barrier::new(2));
                let bar_c = Arc::clone(&bar);
                let cli_c = cli_r.clone();
                let t_hup = thread::spawn(move || {
                    bar_c.wait();
                    cli_c.close_cancel_write_for_test();
                });
                bar.wait();
                cli_r.close_and_stop("disconnect", Instant::now() + DISCONNECT_STOP_BOUND);
                t_hup.join().unwrap();

                let dl = Instant::now() + Duration::from_secs(2);
                while (!cli_r.reader_done()
                    || !matches!(cli_r.inner.owner.lock().unwrap().phase, LifecyclePhase::Closed))
                    && Instant::now() < dl
                {
                    thread::yield_now();
                }
                assert!(cli_r.reader_done(), "T-L7e-7 rep {rep}: reader must exit");
                assert!(matches!(cli_r.inner.owner.lock().unwrap().phase, LifecyclePhase::Closed));
                let terms: Vec<_> = sink_r
                    .engine_events
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|(_, v)| v["method"] == "madc/transport-closed")
                    .cloned()
                    .collect();
                assert_eq!(
                    terms.len(),
                    1,
                    "T-L7e-7 rep {rep}: racing HUP vs Closed must produce EXACTLY 1 terminal, got {:?}",
                    terms
                );
                let r_str = terms[0].1["params"]["reason"].as_str().unwrap();
                assert!(r_str == "read-error" || r_str == "disconnect", "unexpected reason {r_str}");

                let _ = ptx.send(());
                peer_r.join().unwrap();
                let _ = std::fs::remove_file(&tmp_r);
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn erratum2_stop_thread_deadline_midpoll_stall_and_poison_t_l7_t_l13d() {
        let pid = std::process::id();

        // 1. (T-L7) Mid-poll stall AFTER SharedChild lock release (Erratum 2 §9 / r28 L6, zero sleep sync):
        //    disconnect_engine waits until DISCONNECT_STOP_BOUND (fake clock), issues kill() once
        //    through SharedChild (lock is free!), and returns promptly once kill() is issued.
        {
            let tmp = std::env::temp_dir().join(format!("madc-tl7-midpoll-{pid}.sock"));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let (p_tx, p_rx) = mpsc::sync_channel::<()>(1);
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let _ = p_rx.recv_timeout(Duration::from_secs(5));
            });

            let mut child = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat >/dev/null; exec sleep 40")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let stdin = child.stdin.take();
            let shared = SharedChild::new(child);

            let t0 = Instant::now();
            let fake_now = Arc::new(Mutex::new(t0));
            let now_fn: Arc<dyn Fn() -> Instant + Send + Sync> = {
                let c = Arc::clone(&fake_now);
                Arc::new(move || *c.lock().unwrap())
            };
            let (entered_tx, entered_rx) = mpsc::sync_channel::<()>(1);
            let (release_tx, release_rx) = mpsc::sync_channel::<()>(1);
            let release_rx = Arc::new(Mutex::new(release_rx));
            let stalled_once = Arc::new(AtomicBool::new(false));
            let hooks = Arc::new(TestStopHooks {
                now_fn: Some(Arc::clone(&now_fn)),
                on_poll_iter: Some(Arc::new(move || {
                    if !stalled_once.swap(true, Ordering::AcqRel) {
                        let _ = entered_tx.send(());
                        let _ = release_rx.lock().unwrap().recv_timeout(Duration::from_secs(5));
                    }
                })),
                ..Default::default()
            });

            let sink = Arc::new(TestSink::default());
            let cli = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                Some(SpawnedServe {
                    child: shared.clone(),
                    stdin,
                    stderr_buf: Arc::new(Mutex::new(String::new())),
                    stderr_done: None,
                    stderr_thread: None,
                    initialized: true,
                    skip_drop_stop: false,
                }),
                Some(hooks),
            )
            .unwrap();
            let ctrl = Arc::new(DesktopController::new());
            ctrl.set_clock_for_test(Arc::clone(&now_fn));
            ctrl.set_client_for_test(cli);

            let ctrl_bg = Arc::clone(&ctrl);
            let disc_jh = thread::spawn(move || ctrl_bg.disconnect_engine_blocking());

            // Wait until stop worker is parked inside poll loop AFTER releasing SharedChild lock.
            entered_rx.recv_timeout(Duration::from_secs(2)).expect("worker entered poll loop");
            assert!(
                shared.0.try_lock().is_ok(),
                "r28 L6: SharedChild lock MUST NOT be held while stalled in poll loop"
            );
            assert_eq!(shared.kill_count(), 0, "must not kill before DISCONNECT_STOP_BOUND");

            // Advance fake clock past DISCONNECT_STOP_BOUND -> disconnect returns with kill issued!
            *fake_now.lock().unwrap() = t0 + DISCONNECT_STOP_BOUND + Duration::from_millis(50);
            disc_jh.join().unwrap().expect("disconnect ok");
            assert_eq!(shared.kill_count(), 1, "T-L7: expiry must issue kill() strictly once");
            assert!(shared.is_reaped(), "T-L7: killed child must be reaped");

            // Release worker -> worker exits cleanly without issuing a second kill!
            let _ = release_tx.send(());
            assert_eq!(shared.kill_count(), 1, "T-L7: worker must not issue a second kill after reap");
            let _ = p_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }

        // 2. Poisoned SharedChild mutex recovery (Erratum 2 §3.3 & §3.4): both normal stop and
        //    Tier 3 inline last resort recover via `into_inner` and still issue kill() once.
        for tier3 in [false, true] {
            let mut c = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat >/dev/null; exec sleep 40")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let stdin = c.stdin.take();
            let sc = SharedChild::new(c);
            let sc_p = sc.clone();
            let _ = thread::spawn(move || {
                let _g = sc_p.0.lock().unwrap();
                panic!("intentional poison for Erratum 2 §3.3 test");
            })
            .join();
            assert!(sc.0.is_poisoned(), "SharedChild mutex must be poisoned before stop");

            let fail_spawner: StopWorkerSpawner = Arc::new(|_| {
                Err(std::io::Error::new(ErrorKind::WouldBlock, "poison test spawn fail"))
            });
            let stop_arc = Arc::new(Mutex::new(StopState {
                cancel_write: None,
                cancel_stream: None,
                spawned: Some(SpawnedServe {
                    child: sc.clone(),
                    stdin,
                    stderr_buf: Arc::new(Mutex::new(String::new())),
                    stderr_done: None,
                    stderr_thread: None,
                    initialized: true,
                    skip_drop_stop: false,
                }),
                in_flight: None,
                reader_done: Arc::new(AtomicBool::new(true)),
                hooks: if tier3 {
                    Some(Arc::new(TestStopHooks {
                        spawner: Some(fail_spawner),
                        ..Default::default()
                    }))
                } else {
                    None
                },
            }));
            stop_child(&stop_arc, Instant::now() + Duration::from_millis(80));
            assert_eq!(
                sc.kill_count(),
                1,
                "Erratum 2 §3.3 (tier3={tier3}): poisoned SharedChild lock must be recovered and kill() issued"
            );
            assert!(
                sc.reap_bounded(Duration::from_secs(2)).is_some(),
                "poisoned SharedChild child must terminate"
            );
        }

        // 3. (T-L13d) Stop thread owns the deadline for allow-only AND confirm_quit-only (NO later Exit,
        //    NO waiting caller): stalled mid-poll (after lock release), fake clock advances past EXIT_BOUND ->
        //    the stop thread ITSELF issues kill() and reaps the child.
        for starter in ["allow_only", "confirm_quit_only"] {
            let tmp = std::env::temp_dir().join(format!("madc-tl13d-{starter}-{pid}.sock"));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let (p_tx, p_rx) = mpsc::sync_channel::<()>(1);
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let _ = p_rx.recv_timeout(Duration::from_secs(5));
            });

            let mut child = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat >/dev/null; exec sleep 40")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let stdin = child.stdin.take();
            let shared = SharedChild::new(child);

            let t0 = Instant::now();
            let fake_now = Arc::new(Mutex::new(t0));
            let now_fn: Arc<dyn Fn() -> Instant + Send + Sync> = {
                let c = Arc::clone(&fake_now);
                Arc::new(move || *c.lock().unwrap())
            };
            let (entered_tx, entered_rx) = mpsc::sync_channel::<()>(1);
            let (release_tx, release_rx) = mpsc::sync_channel::<()>(1);
            let release_rx = Arc::new(Mutex::new(release_rx));
            let stalled_once = Arc::new(AtomicBool::new(false));
            let l7_tid: Arc<Mutex<Option<thread::ThreadId>>> = Arc::new(Mutex::new(None));
            let l7_tid_c = Arc::clone(&l7_tid);
            let hooks = Arc::new(TestStopHooks {
                now_fn: Some(Arc::clone(&now_fn)),
                on_l7_thread: Some(Arc::new(move |tid| {
                    *l7_tid_c.lock().unwrap() = Some(tid);
                })),
                on_poll_iter: Some(Arc::new(move || {
                    if !stalled_once.swap(true, Ordering::AcqRel) {
                        let _ = entered_tx.send(());
                        let _ = release_rx.lock().unwrap().recv_timeout(Duration::from_secs(5));
                    }
                })),
                ..Default::default()
            });

            let sink = Arc::new(TestSink::default());
            let cli = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                Some(SpawnedServe {
                    child: shared.clone(),
                    stdin,
                    stderr_buf: Arc::new(Mutex::new(String::new())),
                    stderr_done: None,
                    stderr_thread: None,
                    initialized: true,
                    skip_drop_stop: false,
                }),
                Some(hooks),
            )
            .unwrap();
            let ctrl = DesktopController::new();
            ctrl.set_clock_for_test(Arc::clone(&now_fn));
            ctrl.set_client_for_test(cli.clone());

            let caller_tid = thread::current().id();
            let wall0 = Instant::now();
            if starter == "allow_only" {
                assert_eq!(ctrl.handle_close_or_exit_at(&*sink, t0), CloseDecision::AllowExit);
            } else {
                cli.inner
                    .owner
                    .lock()
                    .unwrap()
                    .in_flight_turn_ids
                    .insert("t_13d".into(), "thr_13d".into());
                let CloseDecision::PreventQuitRequested { epoch, request_id } =
                    ctrl.handle_close_or_exit_at(&*sink, t0)
                else {
                    panic!("expected PreventQuitRequested");
                };
                assert!(ctrl.confirm_quit_at(epoch, request_id, &*sink, t0).accepted);
            }
            assert!(
                wall0.elapsed() < Duration::from_millis(350),
                "T-L13d ({starter}): non-waiting starter must return promptly"
            );

            // NO handle_run_event_exit call! Wait until stop thread enters poll loop (lock free).
            entered_rx.recv_timeout(Duration::from_secs(2)).expect("stop thread entered poll loop");
            assert_ne!(*l7_tid.lock().unwrap(), Some(caller_tid));
            assert!(shared.0.try_lock().is_ok(), "T-L13d: lock must be released during poll stall");
            assert_eq!(shared.kill_count(), 0);

            // Advance fake clock past EXIT_BOUND and release stall -> stop thread ITSELF kills & reaps!
            *fake_now.lock().unwrap() = t0 + EXIT_BOUND + Duration::from_secs(1);
            let _ = release_tx.send(());

            let dl = Instant::now() + Duration::from_secs(2);
            while !shared.is_reaped() && Instant::now() < dl {
                thread::yield_now();
            }
            assert!(
                shared.is_reaped(),
                "T-L13d ({starter}): stop thread must reap child at deadline with NO waiting caller"
            );
            assert_eq!(
                shared.kill_count(),
                1,
                "T-L13d ({starter}): stop thread itself must issue kill() at EXIT_BOUND"
            );

            let _ = p_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }
    }

    #[cfg(unix)]
    #[test]
    fn erratum2_two_clocks_dialog_wedge_late_exit_cap_t_l13s_t_l7f_t_l13f() {
        let pid = std::process::id();

        // 1. (T-L13s) Dialog-opening CloseRequested does NOT start EXIT_BOUND; advancing fake clock
        //    past 9 s before confirm_quit still gives full grace (NO immediate kill at confirm_quit).
        //    Guard-0 CloseRequested DOES start EXIT_BOUND at its own ask.
        {
            let tmp = std::env::temp_dir().join(format!("madc-tl13s-{pid}.sock"));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let (p_tx, p_rx) = mpsc::sync_channel::<()>(1);
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let _ = p_rx.recv_timeout(Duration::from_secs(5));
            });

            let mut child = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat >/dev/null; exec sleep 40")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let stdin = child.stdin.take();
            let shared = SharedChild::new(child);

            let t0 = Instant::now();
            let fake_now = Arc::new(Mutex::new(t0));
            let now_fn: Arc<dyn Fn() -> Instant + Send + Sync> = {
                let c = Arc::clone(&fake_now);
                Arc::new(move || *c.lock().unwrap())
            };
            let grace_polls = Arc::new(AtomicU64::new(0));
            let grace_polls_c = Arc::clone(&grace_polls);
            let (entered_tx, entered_rx) = mpsc::sync_channel::<()>(1);
            let (release_tx, release_rx) = mpsc::sync_channel::<()>(1);
            let release_rx = Arc::new(Mutex::new(release_rx));
            let paused_once = Arc::new(AtomicBool::new(false));
            let hooks = Arc::new(TestStopHooks {
                now_fn: Some(Arc::clone(&now_fn)),
                on_grace_poll_or_sleep: Some(Arc::new(move || {
                    grace_polls_c.fetch_add(1, Ordering::AcqRel);
                })),
                on_poll_iter: Some(Arc::new(move || {
                    if !paused_once.swap(true, Ordering::AcqRel) {
                        let _ = entered_tx.send(());
                        let _ = release_rx.lock().unwrap().recv_timeout(Duration::from_secs(5));
                    }
                })),
                ..Default::default()
            });

            let sink = Arc::new(TestSink::default());
            let cli = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                Some(SpawnedServe {
                    child: shared.clone(),
                    stdin,
                    stderr_buf: Arc::new(Mutex::new(String::new())),
                    stderr_done: None,
                    stderr_thread: None,
                    initialized: true,
                    skip_drop_stop: false,
                }),
                Some(hooks),
            )
            .unwrap();
            cli.inner
                .owner
                .lock()
                .unwrap()
                .in_flight_turn_ids
                .insert("t_13s".into(), "thr_13s".into());

            let ctrl = DesktopController::new();
            ctrl.set_clock_for_test(Arc::clone(&now_fn));
            ctrl.set_client_for_test(cli);
            struct UnblockOnDrop {
                clock: Arc<Mutex<Instant>>,
                end: Instant,
                rel: mpsc::SyncSender<()>,
            }
            impl Drop for UnblockOnDrop {
                fn drop(&mut self) {
                    *self.clock.lock().unwrap_or_else(|p| p.into_inner()) = self.end;
                    let _ = self.rel.send(());
                }
            }
            let _unwind_guard = UnblockOnDrop {
                clock: Arc::clone(&fake_now),
                end: t0 + Duration::from_secs(60),
                rel: release_tx.clone(),
            };

            // Dialog-opening CloseRequested at t0: MUST NOT set first_starter_at.
            let CloseDecision::PreventQuitRequested { epoch, request_id } =
                ctrl.handle_close_or_exit_at(&*sink, t0)
            else {
                panic!("expected PreventQuitRequested");
            };
            assert!(
                ctrl.peek_first_starter().is_none(),
                "T-L13s: dialog-opening CloseRequested must NOT start EXIT_BOUND"
            );
            assert!(ctrl.quit_dialog_shown_at(epoch, request_id, t0 + Duration::from_secs(1)).accepted);

            // Fake clock advances past 9 s (t0 + 12 s), then confirm_quit is accepted.
            let t_confirm = t0 + Duration::from_secs(12);
            *fake_now.lock().unwrap() = t_confirm;
            assert!(ctrl.confirm_quit_at(epoch, request_id, &*sink, t_confirm).accepted);
            assert_eq!(
                ctrl.peek_first_starter(),
                Some(t_confirm),
                "T-L13s: EXIT_BOUND must start at accepted confirm_quit, NOT dialog-opening CloseRequested"
            );

            // Stop thread MUST enter grace poll (NOT immediate kill at confirm_quit!).
            entered_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("T-L13s: stop must get full grace from confirm_quit, not immediate kill");
            assert!(grace_polls.load(Ordering::Acquire) >= 1);
            assert_eq!(shared.kill_count(), 0, "T-L13s: must not kill immediately at confirm_quit");

            // Now advance fake clock to t_confirm + EXIT_BOUND -> stop thread kills & reaps.
            *fake_now.lock().unwrap() = t_confirm + EXIT_BOUND;
            let _ = release_tx.send(());
            let dl = Instant::now() + Duration::from_secs(2);
            while !shared.is_reaped() && Instant::now() < dl {
                thread::yield_now();
            }
            assert!(shared.is_reaped());
            assert_eq!(shared.kill_count(), 1);

            let _ = p_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);

            // Guard-0 CloseRequested starts EXIT_BOUND at its own first ask.
            let ctrl0 = DesktopController::new();
            assert_eq!(ctrl0.handle_close_or_exit_at(&*sink, t0), CloseDecision::AllowExit);
            assert_eq!(
                ctrl0.peek_first_starter(),
                Some(t0),
                "T-L13s: guard-0 CloseRequested must start EXIT_BOUND at its own ask"
            );
        }

        // 2. (T-L13 CloseRequested wedge + T-L13f CloseRequested wedge double spawn failure)
        //    Hold owner lock > EXIT_LOCK_WAIT on CloseRequested -> wedge fallback returns promptly,
        //    hands off stop without owner (and with double spawn fail, runs non-blocking inline last
        //    resort with 0 grace polls + marks stop done so subsequent Exit is a no-op/join).
        for double_spawn_fail in [false, true] {
            let tmp = std::env::temp_dir().join(format!(
                "madc-tl13-closewedge-{}-{pid}.sock",
                if double_spawn_fail { "t3" } else { "t1" }
            ));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let (p_tx, p_rx) = mpsc::sync_channel::<()>(1);
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let _ = p_rx.recv_timeout(Duration::from_secs(5));
            });

            let mut child = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat >/dev/null; exec sleep 40")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let stdin = child.stdin.take();
            let shared = SharedChild::new(child);

            let t0 = Instant::now();
            let fake_now = Arc::new(Mutex::new(t0));
            let now_fn: Arc<dyn Fn() -> Instant + Send + Sync> = {
                let c = Arc::clone(&fake_now);
                Arc::new(move || *c.lock().unwrap())
            };
            let pipe_ran = Arc::new(AtomicBool::new(false));
            let shut_ran = Arc::new(AtomicBool::new(false));
            let lr_ran = Arc::new(AtomicBool::new(false));
            let grace_polls = Arc::new(AtomicU64::new(0));
            let pipe_c = Arc::clone(&pipe_ran);
            let shut_c = Arc::clone(&shut_ran);
            let lr_c = Arc::clone(&lr_ran);
            let grace_c = Arc::clone(&grace_polls);
            let fail_spawner: StopWorkerSpawner = Arc::new(|_| {
                Err(std::io::Error::new(ErrorKind::WouldBlock, "double fail"))
            });
            let hooks = Arc::new(TestStopHooks {
                now_fn: Some(Arc::clone(&now_fn)),
                spawner: if double_spawn_fail { Some(fail_spawner) } else { None },
                on_inline_last_resort: Some(Arc::new(move |_| {
                    lr_c.store(true, Ordering::Release);
                })),
                on_cancel_pipe_write: Some(Arc::new(move |r| {
                    if r.is_ok() {
                        pipe_c.store(true, Ordering::Release);
                    }
                })),
                on_shutdown: Some(Arc::new(move |r| {
                    if r.is_ok() {
                        shut_c.store(true, Ordering::Release);
                    }
                })),
                on_grace_poll_or_sleep: Some(Arc::new(move || {
                    grace_c.fetch_add(1, Ordering::AcqRel);
                })),
                ..Default::default()
            });

            let sink = Arc::new(TestSink::default());
            let cli = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                Some(SpawnedServe {
                    child: shared.clone(),
                    stdin,
                    stderr_buf: Arc::new(Mutex::new(String::new())),
                    stderr_done: None,
                    stderr_thread: None,
                    initialized: true,
                    skip_drop_stop: false,
                }),
                Some(hooks),
            )
            .unwrap();
            let ctrl = Arc::new(DesktopController::new());
            ctrl.set_clock_for_test(Arc::clone(&now_fn));
            ctrl.set_client_for_test(cli.clone());

            // Hold owner lock so CloseRequested hits EXIT_LOCK_WAIT wedge fallback.
            let held_owner = cli.inner.owner.lock().unwrap();
            let ctrl_c = Arc::clone(&ctrl);
            let sink_c = Arc::clone(&sink);
            let (started_tx, started_rx) = mpsc::sync_channel::<()>(1);
            let close_jh = thread::spawn(move || {
                let _ = started_tx.send(());
                ctrl_c.handle_close_or_exit_at(&*sink_c, t0)
            });
            started_rx.recv().unwrap();
            // Advance fake clock past EXIT_LOCK_WAIT (2 s) -> CloseRequested takes wedge fallback!
            *fake_now.lock().unwrap() = t0 + EXIT_LOCK_WAIT + Duration::from_millis(50);
            let dec = close_jh.join().unwrap();
            assert_eq!(dec, CloseDecision::AllowExit);
            assert!(ctrl.exit_started.load(Ordering::Acquire));

            if double_spawn_fail {
                assert!(lr_ran.load(Ordering::Acquire), "T-L13f: CloseRequested wedge must run inline last resort");
                assert_eq!(grace_polls.load(Ordering::Acquire), 0, "T-L13f: zero grace polls on inline last resort");
                assert!(pipe_ran.load(Ordering::Acquire));
                assert!(shut_ran.load(Ordering::Acquire));
                assert_eq!(shared.kill_count(), 1);
                assert!(
                    !shared.is_reaped(),
                    "L3 / T-L13f: inline last resort must NOT reap or run SpawnedServe::drop stop"
                );
                // Subsequent RunEvent::Exit joins the already-done stop immediately as a no-op!
                drop(held_owner);
                let w0 = Instant::now();
                ctrl.handle_run_event_exit(&*sink, t0 + EXIT_LOCK_WAIT + Duration::from_millis(100));
                assert!(w0.elapsed() < Duration::from_millis(250));
                assert!(shared.reap_bounded(Duration::from_secs(2)).is_some());
            } else {
                // Advance fake clock past EXIT_BOUND -> worker kills & reaps!
                *fake_now.lock().unwrap() = t0 + EXIT_BOUND + Duration::from_millis(50);
                let dl = Instant::now() + Duration::from_secs(2);
                while !shared.is_reaped() && Instant::now() < dl {
                    thread::yield_now();
                }
                drop(held_owner);
                assert!(shared.is_reaped(), "CloseRequested wedge worker must kill & reap within EXIT_BOUND");
                assert_eq!(shared.kill_count(), 1);
            }

            let _ = p_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }

        // 3. Late RunEvent::Exit after exit_started caps its per-handler EXIT_LOCK_WAIT at
        //    first_seen + EXIT_BOUND across ALL THREE locks (`client`, `owner`, `write_half`)
        //    (r27 L3, r28 L5, Argus r4 L1).
        for hold_which in ["client", "owner", "write_half"] {
            let tmp = std::env::temp_dir().join(format!("madc-late-exit-{hold_which}-{pid}.sock"));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let (p_tx, p_rx) = mpsc::sync_channel::<()>(1);
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let _ = p_rx.recv_timeout(Duration::from_secs(5));
            });

            let t0 = Instant::now();
            let fake_now = Arc::new(Mutex::new(t0));
            let now_fn: Arc<dyn Fn() -> Instant + Send + Sync> = {
                let c = Arc::clone(&fake_now);
                Arc::new(move || *c.lock().unwrap())
            };
            let sink = Arc::new(TestSink::default());
            let cli = SocketClient::connect_existing_with_sink(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
            )
            .unwrap();
            let ctrl = Arc::new(DesktopController::new());
            ctrl.set_clock_for_test(Arc::clone(&now_fn));
            ctrl.set_client_for_test(cli.clone());

            // Simulate first starter at t0, with Exit arriving late at t0 + 8.5 s (only 0.5 s left < 2 s!).
            ctrl.record_or_get_first_starter(t0);
            ctrl.shutting_down.store(true, Ordering::Release);
            let t_late = t0 + Duration::from_millis(8500);
            *fake_now.lock().unwrap() = t_late;

            let _client_hold = if hold_which == "client" {
                Some(ctrl.client.lock().unwrap())
            } else {
                None
            };
            let _owner_hold = if hold_which == "owner" {
                Some(cli.inner.owner.lock().unwrap())
            } else {
                None
            };
            let _write_half_hold = if hold_which == "write_half" {
                Some(cli.inner.write_half.lock().unwrap())
            } else {
                None
            };

            let (done_tx, done_rx) = mpsc::sync_channel::<()>(1);
            let ctrl_c = Arc::clone(&ctrl);
            let sink_c = Arc::clone(&sink);
            let exit_jh = thread::spawn(move || {
                ctrl_c.handle_run_event_exit(&*sink_c, t_late);
                let _ = done_tx.send(());
            });

            // Advance fake clock to EXACTLY t0 + EXIT_BOUND (9.0 s = only 0.5 s after t_late,
            // strictly less than 2.0 s EXIT_LOCK_WAIT!). Exit MUST expire immediately at 9.0 s!
            *fake_now.lock().unwrap() = t0 + EXIT_BOUND;
            done_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("r27 L3 / r28 L5 / L1: late Exit must cap lock wait at EXIT_BOUND (0.5 s), not full 2 s EXIT_LOCK_WAIT or uncapped wait");
            drop(_write_half_hold);
            drop(_owner_hold);
            drop(_client_hold);
            exit_jh.join().unwrap();

            let _ = p_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }

        // 4. (T-L7f + T-L13f R4 cleanup) Every fallback path (Tier 2 fallback thread & Tier 3 inline
        //    last resort) writes the cancel pipe AND runs shutdown AND stops/kills child; injecting a
        //    failure of (a) does not skip (b)+(c), and injecting a failure of (b) does not skip (a)+(c).
        for tier3 in [false, true] {
            for mode in ["both_ok", "fail_a", "fail_b"] {
                let tmp = std::env::temp_dir().join(format!(
                    "madc-tl7f-{}-{mode}-{pid}.sock",
                    if tier3 { "t3" } else { "t2" }
                ));
                let _ = std::fs::remove_file(&tmp);
                let listener = UnixListener::bind(&tmp).unwrap();
                let (p_tx, p_rx) = mpsc::sync_channel::<()>(1);
                let peer = thread::spawn(move || {
                    let (s, _) = listener.accept().unwrap();
                    let mut w = s.try_clone().unwrap();
                    let mut r = BufReader::new(s);
                    let mut buf = Vec::new();
                    let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                    let v: Value = serde_json::from_str(&req).unwrap();
                    writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                    w.flush().unwrap();
                    let _ = p_rx.recv_timeout(Duration::from_secs(5));
                });

                let mut child = Command::new("/bin/sh")
                    .arg("-c")
                    .arg("cat >/dev/null; exec sleep 40")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap();
                let stdin = child.stdin.take();
                let shared = SharedChild::new(child);

                let attempts = Arc::new(AtomicU64::new(0));
                let attempts_c = Arc::clone(&attempts);
                let spawner: StopWorkerSpawner = Arc::new(move |f| {
                    let n = attempts_c.fetch_add(1, Ordering::AcqRel);
                    if n == 0 || tier3 {
                        Err(std::io::Error::new(ErrorKind::WouldBlock, "inject spawn err"))
                    } else {
                        thread::Builder::new().name("madc-tl7f-fb".to_string()).spawn(f)
                    }
                });
                let pipe_called = Arc::new(AtomicBool::new(false));
                let shut_called = Arc::new(AtomicBool::new(false));
                let grace_polls = Arc::new(AtomicU64::new(0));
                let pipe_c = Arc::clone(&pipe_called);
                let shut_c = Arc::clone(&shut_called);
                let grace_c = Arc::clone(&grace_polls);
                let hooks = Arc::new(TestStopHooks {
                    spawner: Some(spawner),
                    inject_cancel_pipe_write_err: if mode == "fail_a" {
                        Some("injected pipe write err".to_string())
                    } else {
                        None
                    },
                    inject_shutdown_err: if mode == "fail_b" {
                        Some("injected shutdown err".to_string())
                    } else {
                        None
                    },
                    on_cancel_pipe_write: Some(Arc::new(move |_| {
                        pipe_c.store(true, Ordering::Release);
                    })),
                    on_shutdown: Some(Arc::new(move |_| {
                        shut_c.store(true, Ordering::Release);
                    })),
                    on_grace_poll_or_sleep: Some(Arc::new(move || {
                        grace_c.fetch_add(1, Ordering::AcqRel);
                    })),
                    ..Default::default()
                });

                let sink = Arc::new(TestSink::default());
                let cli = SocketClient::connect_existing_with_sink_and_hooks(
                    tmp.to_str().unwrap(),
                    Arc::clone(&sink) as Arc<dyn EventSink>,
                    Some(SpawnedServe {
                        child: shared.clone(),
                        stdin,
                        stderr_buf: Arc::new(Mutex::new(String::new())),
                        stderr_done: None,
                        stderr_thread: None,
                        initialized: true,
                        skip_drop_stop: false,
                    }),
                    Some(hooks),
                )
                .unwrap();

                // R4 cleanup / disconnect_engine path.
                cli.close_and_stop("disconnect", Instant::now() + Duration::from_millis(120));

                assert!(pipe_called.load(Ordering::Acquire), "T-L7f (tier3={tier3}, {mode}): step (a) must execute");
                assert!(shut_called.load(Ordering::Acquire), "T-L7f (tier3={tier3}, {mode}): step (b) must execute");
                assert_eq!(shared.kill_count(), 1, "T-L7f (tier3={tier3}, {mode}): step (c)/(c') must kill child");
                if tier3 {
                    assert_eq!(grace_polls.load(Ordering::Acquire), 0, "T-L13f R4 cleanup: zero grace polls on inline last resort");
                    assert!(
                        !shared.is_reaped(),
                        "L3 / T-L13f R4 cleanup: inline last resort must NOT reap or run SpawnedServe::drop stop"
                    );
                }
                assert!(
                    shared.reap_bounded(Duration::from_secs(2)).is_some(),
                    "T-L7f (tier3={tier3}, {mode}): child must exit after kill"
                );

                let _ = p_tx.send(());
                peer.join().unwrap();
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn erratum2_exit_lock_wait_constant_per_handler_and_shared_bound_m1() {
        let pid = std::process::id();

        // M1(a): Pin EXIT_LOCK_WAIT constant == 2 s (Erratum 2 §3.1) and verify behavioral expiry at 2 s.
        assert_eq!(
            EXIT_LOCK_WAIT,
            Duration::from_secs(2),
            "M1(a): EXIT_LOCK_WAIT must be pinned at 2 s per Erratum 2 §3.1"
        );

        let spawn_dummy_peer = |sock_path: &PathBuf| -> (mpsc::SyncSender<()>, thread::JoinHandle<()>) {
            let _ = std::fs::remove_file(sock_path);
            let listener = UnixListener::bind(sock_path).unwrap();
            let (p_tx, p_rx) = mpsc::sync_channel::<()>(1);
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let _ = p_rx.recv_timeout(Duration::from_secs(5));
            });
            (p_tx, peer)
        };

        // M1(a) behavioral check: with owner held, Exit expires at 2.1 s (NOT 4 s).
        {
            let tmp = std::env::temp_dir().join(format!("madc-m1a-{pid}.sock"));
            let (p_tx, peer) = spawn_dummy_peer(&tmp);
            let t0 = Instant::now();
            let fake_now = Arc::new(Mutex::new(t0));
            let clock_reads = Arc::new(AtomicU64::new(0));
            let now_fn: Arc<dyn Fn() -> Instant + Send + Sync> = {
                let c = Arc::clone(&fake_now);
                let r = Arc::clone(&clock_reads);
                Arc::new(move || {
                    r.fetch_add(1, Ordering::AcqRel);
                    *c.lock().unwrap()
                })
            };
            let sink = Arc::new(TestSink::default());
            let cli = SocketClient::connect_existing_with_sink(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
            )
            .unwrap();
            let ctrl = Arc::new(DesktopController::new());
            ctrl.set_clock_for_test(Arc::clone(&now_fn));
            ctrl.set_client_for_test(cli.clone());

            let held_owner = cli.inner.owner.lock().unwrap();
            let (done_tx, done_rx) = mpsc::sync_channel::<()>(1);
            let ctrl_c = Arc::clone(&ctrl);
            let sink_c = Arc::clone(&sink);
            let jh = thread::spawn(move || {
                ctrl_c.handle_run_event_exit(&*sink_c, t0);
                let _ = done_tx.send(());
            });
            let dl = Instant::now() + Duration::from_secs(2);
            while clock_reads.load(Ordering::Acquire) == 0 && Instant::now() < dl {
                thread::yield_now();
            }
            // At t0 + 1.9 s: must still be waiting (strictly < 2 s).
            *fake_now.lock().unwrap() = t0 + Duration::from_millis(1900);
            let r_before = clock_reads.load(Ordering::Acquire);
            let dl2 = Instant::now() + Duration::from_secs(2);
            while clock_reads.load(Ordering::Acquire) <= r_before + 1 && Instant::now() < dl2 {
                thread::yield_now();
            }
            assert!(done_rx.try_recv().is_err(), "M1(a): Exit must not expire before 2 s");
            // At t0 + 2.1 s: MUST expire (kills EXIT_LOCK_WAIT = 4 s).
            *fake_now.lock().unwrap() = t0 + Duration::from_millis(2100);
            done_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("M1(a): Exit must expire at 2 s EXIT_LOCK_WAIT, not 4 s");
            drop(held_owner);
            jh.join().unwrap();
            let _ = p_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }

        // M1(b): Late Exit at t0 + 3 s (after first_seen = t0, still well inside EXIT_BOUND = t0 + 9 s)
        // MUST get its own full 2 s EXIT_LOCK_WAIT (until t0 + 5 s), NOT count from first_seen (t0 + 2 s).
        // Test BOTH: (i) held `owner` (exit_started=false, first_seen=t0) AND (ii) real `allow` at t0
        // followed by late Exit at t0 + 3 s on held `client` and held `write_half`.
        {
            // (i) Held `owner` with first_seen = t0, late Exit at t0 + 3 s.
            let tmp = std::env::temp_dir().join(format!("madc-m1b-owner-{pid}.sock"));
            let (p_tx, peer) = spawn_dummy_peer(&tmp);
            let t0 = Instant::now();
            let t_late = t0 + Duration::from_secs(3);
            let fake_now = Arc::new(Mutex::new(t_late));
            let clock_reads = Arc::new(AtomicU64::new(0));
            let now_fn: Arc<dyn Fn() -> Instant + Send + Sync> = {
                let c = Arc::clone(&fake_now);
                let r = Arc::clone(&clock_reads);
                Arc::new(move || {
                    r.fetch_add(1, Ordering::AcqRel);
                    *c.lock().unwrap()
                })
            };
            let sink = Arc::new(TestSink::default());
            let cli = SocketClient::connect_existing_with_sink(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
            )
            .unwrap();
            let ctrl = Arc::new(DesktopController::new());
            ctrl.set_clock_for_test(Arc::clone(&now_fn));
            ctrl.set_client_for_test(cli.clone());
            ctrl.record_or_get_first_starter(t0);

            let held_owner = cli.inner.owner.lock().unwrap();
            let (done_tx, done_rx) = mpsc::sync_channel::<()>(1);
            let ctrl_c = Arc::clone(&ctrl);
            let sink_c = Arc::clone(&sink);
            let jh = thread::spawn(move || {
                ctrl_c.handle_run_event_exit(&*sink_c, t_late);
                let _ = done_tx.send(());
            });
            // Wait for Exit to poll clock at t0 + 3 s and then advance to t0 + 4.5 s (1.5 s into its
            // own 2 s wait, well past first_seen + 2 s = t0 + 2 s!).
            let dl = Instant::now() + Duration::from_secs(2);
            while clock_reads.load(Ordering::Acquire) == 0 && Instant::now() < dl {
                thread::yield_now();
            }
            *fake_now.lock().unwrap() = t0 + Duration::from_millis(4500);
            let r_mid = clock_reads.load(Ordering::Acquire);
            let dl2 = Instant::now() + Duration::from_secs(2);
            while clock_reads.load(Ordering::Acquire) <= r_mid + 2
                && done_rx.try_recv().is_err()
                && Instant::now() < dl2
            {
                thread::yield_now();
            }
            assert!(
                done_rx.try_recv().is_err(),
                "M1(b): late Exit at t0+3s must still be waiting on held owner at t0+4.5s (own 2s, not first_seen+2s)"
            );
            // Release owner at t0 + 4.5 s -> Exit must acquire owner and emit Closed("exit")!
            drop(held_owner);
            done_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("M1(b): Exit must complete once owner is released inside its own 2 s window");
            jh.join().unwrap();
            let exit_terms = sink
                .engine_events
                .lock()
                .unwrap()
                .iter()
                .filter(|(_, v)| v["method"] == "madc/transport-closed" && v["params"]["reason"] == "exit")
                .count();
            assert_eq!(
                exit_terms, 1,
                "M1(b): late Exit must have acquired owner within its own 2 s and closed cleanly"
            );
            let _ = p_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }

        for hold_which in ["client", "write_half"] {
            // (ii) Real `allow` at t0, then late Exit at t0 + 3 s with `client` or `write_half` held.
            let tmp = std::env::temp_dir().join(format!("madc-m1b-allow-{hold_which}-{pid}.sock"));
            let (p_tx, peer) = spawn_dummy_peer(&tmp);
            let t0 = Instant::now();
            let fake_now = Arc::new(Mutex::new(t0));
            let clock_reads = Arc::new(AtomicU64::new(0));
            let now_fn: Arc<dyn Fn() -> Instant + Send + Sync> = {
                let c = Arc::clone(&fake_now);
                let r = Arc::clone(&clock_reads);
                Arc::new(move || {
                    r.fetch_add(1, Ordering::AcqRel);
                    *c.lock().unwrap()
                })
            };
            let sink = Arc::new(TestSink::default());
            let cli = SocketClient::connect_existing_with_sink(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
            )
            .unwrap();
            let ctrl = Arc::new(DesktopController::new());
            ctrl.set_clock_for_test(Arc::clone(&now_fn));
            ctrl.set_client_for_test(cli.clone());

            // First starter: real AllowExit at t0 (records first_starter_at = t0).
            assert_eq!(ctrl.handle_close_or_exit_at(&*sink, t0), CloseDecision::AllowExit);
            let t_late = t0 + Duration::from_secs(3);
            *fake_now.lock().unwrap() = t_late;
            clock_reads.store(0, Ordering::Release);

            let held_client = if hold_which == "client" {
                Some(ctrl.client.lock().unwrap())
            } else {
                None
            };
            let held_wh = if hold_which == "write_half" {
                Some(cli.inner.write_half.lock().unwrap())
            } else {
                None
            };

            let (done_tx, done_rx) = mpsc::sync_channel::<()>(1);
            let ctrl_c = Arc::clone(&ctrl);
            let sink_c = Arc::clone(&sink);
            let jh = thread::spawn(move || {
                ctrl_c.handle_run_event_exit(&*sink_c, t_late);
                let _ = done_tx.send(());
            });
            let dl = Instant::now() + Duration::from_secs(2);
            while clock_reads.load(Ordering::Acquire) == 0 && Instant::now() < dl {
                thread::yield_now();
            }
            *fake_now.lock().unwrap() = t0 + Duration::from_millis(4500);
            let r_mid = clock_reads.load(Ordering::Acquire);
            let dl2 = Instant::now() + Duration::from_secs(2);
            while clock_reads.load(Ordering::Acquire) <= r_mid + 2
                && done_rx.try_recv().is_err()
                && Instant::now() < dl2
            {
                thread::yield_now();
            }
            assert!(
                done_rx.try_recv().is_err(),
                "M1(b) allow->Exit ({hold_which}): late Exit at t0+3s must still wait at t0+4.5s (own 2s)"
            );
            drop(held_wh);
            drop(held_client);
            done_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("M1(b) allow->Exit: Exit must complete after lock release");
            jh.join().unwrap();
            assert!(
                ctrl.client.lock().unwrap().is_none(),
                "M1(b) allow->Exit ({hold_which}): Exit must have acquired and taken client"
            );
            let _ = p_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }

        // M1(c): Shared single 2 s EXIT_LOCK_WAIT across `client` AND `owner` (never stacked to 4 s!).
        // Hold BOTH `ctrl.client` and `cli.inner.owner`: spend 1.5 s on `client`, release `client`,
        // then advance to 2.1 s total while `owner` is still held -> wedge MUST fire at 2 s total!
        {
            let tmp = std::env::temp_dir().join(format!("madc-m1c-{pid}.sock"));
            let (p_tx, peer) = spawn_dummy_peer(&tmp);
            let t0 = Instant::now();
            let fake_now = Arc::new(Mutex::new(t0));
            let clock_reads = Arc::new(AtomicU64::new(0));
            let now_fn: Arc<dyn Fn() -> Instant + Send + Sync> = {
                let c = Arc::clone(&fake_now);
                let r = Arc::clone(&clock_reads);
                Arc::new(move || {
                    r.fetch_add(1, Ordering::AcqRel);
                    *c.lock().unwrap()
                })
            };
            let sink = Arc::new(TestSink::default());
            let cli = SocketClient::connect_existing_with_sink(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
            )
            .unwrap();
            let ctrl = Arc::new(DesktopController::new());
            ctrl.set_clock_for_test(Arc::clone(&now_fn));
            ctrl.set_client_for_test(cli.clone());

            let held_client = ctrl.client.lock().unwrap();
            let held_owner = cli.inner.owner.lock().unwrap();
            let (done_tx, done_rx) = mpsc::sync_channel::<()>(1);
            let ctrl_c = Arc::clone(&ctrl);
            let sink_c = Arc::clone(&sink);
            let jh = thread::spawn(move || {
                ctrl_c.handle_run_event_exit(&*sink_c, t0);
                let _ = done_tx.send(());
            });

            // 1. Spend 1.5 s blocked on `ctrl.client`.
            let dl1 = Instant::now() + Duration::from_secs(2);
            while clock_reads.load(Ordering::Acquire) == 0 && Instant::now() < dl1 {
                thread::yield_now();
            }
            *fake_now.lock().unwrap() = t0 + Duration::from_millis(1500);
            let r1 = clock_reads.load(Ordering::Acquire);
            let dl2 = Instant::now() + Duration::from_secs(2);
            while clock_reads.load(Ordering::Acquire) <= r1 + 1 && Instant::now() < dl2 {
                thread::yield_now();
            }
            assert!(done_rx.try_recv().is_err(), "M1(c): must still wait on client at 1.5 s");

            // 2. Release `ctrl.client` while keeping `owner` held -> Exit takes client and blocks on `owner`.
            drop(held_client);
            let dl3 = Instant::now() + Duration::from_secs(2);
            while !ctrl.client.try_lock().is_ok_and(|g| g.is_none()) && Instant::now() < dl3 {
                thread::yield_now();
            }
            assert!(
                ctrl.client.lock().unwrap().is_none(),
                "M1(c): Exit must have acquired client after 1.5 s wait"
            );
            let r2 = clock_reads.load(Ordering::Acquire);
            let dl4 = Instant::now() + Duration::from_secs(2);
            while clock_reads.load(Ordering::Acquire) <= r2 + 1 && Instant::now() < dl4 {
                thread::yield_now();
            }
            assert!(done_rx.try_recv().is_err(), "M1(c): must still wait on owner at 1.5 s total");

            // 3. Advance fake clock to 2.1 s total (1.5 s + 0.6 s < 3.5 s if owner got a fresh 2 s!).
            //    Wedge MUST fire now at 2 s total!
            *fake_now.lock().unwrap() = t0 + Duration::from_millis(2100);
            let expired = done_rx.recv_timeout(Duration::from_secs(2)).is_ok();
            drop(held_owner);
            jh.join().unwrap();
            assert!(
                expired,
                "M1(c): Exit client+owner waits must share ONE 2 s EXIT_LOCK_WAIT (wedge at 2.1 s, not stacked 3.5 s/4 s)"
            );
            assert!(ctrl.exit_started.load(Ordering::Acquire));

            let _ = p_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }
    }

    #[cfg(unix)]
    #[test]
    fn erratum2_shared_child_lock_released_during_grace_sleep_l2() {
        // L2 (Erratum 2 §3.3): `SharedChild` mutex MUST be held only around `try_wait()` and
        // released across the 20 ms grace sleep — never held during `thread::sleep`.
        let mut child = Command::new("/bin/sh")
            .arg("-c")
            .arg("cat >/dev/null; exec sleep 40")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let shared = SharedChild::new(child);

        let poll_count = Arc::new(AtomicU64::new(0));
        let poll_count_c = Arc::clone(&poll_count);
        let (first_poll_tx, first_poll_rx) = mpsc::sync_channel::<()>(1);
        let first_tx_m = Arc::new(Mutex::new(Some(first_poll_tx)));
        let hooks = Arc::new(TestStopHooks {
            on_poll_iter: Some(Arc::new(move || {
                let n = poll_count_c.fetch_add(1, Ordering::AcqRel);
                if n == 0 {
                    if let Some(tx) = first_tx_m.lock().unwrap().take() {
                        let _ = tx.send(());
                    }
                }
            })),
            ..Default::default()
        });

        let stop_arc = Arc::new(Mutex::new(StopState {
            cancel_write: None,
            cancel_stream: None,
            spawned: Some(SpawnedServe {
                child: shared.clone(),
                stdin,
                stderr_buf: Arc::new(Mutex::new(String::new())),
                stderr_done: None,
                stderr_thread: None,
                initialized: true,
                skip_drop_stop: false,
            }),
            in_flight: None,
            hooks: Some(hooks),
            reader_done: Arc::new(AtomicBool::new(false)),
        }));

        let deadline = Instant::now() + Duration::from_millis(250);
        stop_child_async(&stop_arc, deadline);
        first_poll_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("L2: stop worker must enter grace poll loop");

        // Probe `shared.0.try_lock()` continuously across >= 4 real 20 ms grace sleeps (poll_count >= 5).
        // Track the longest continuous span where `try_lock()` returns `Err(WouldBlock)`.
        let mut max_locked_span = Duration::ZERO;
        let mut locked_since: Option<Instant> = None;
        let mut ok_probes: u64 = 0;
        let probe_deadline = Instant::now() + Duration::from_secs(2);
        while poll_count.load(Ordering::Acquire) < 5 && Instant::now() < probe_deadline {
            match shared.0.try_lock() {
                Ok(g) => {
                    drop(g);
                    ok_probes += 1;
                    if let Some(since) = locked_since.take() {
                        max_locked_span = max_locked_span.max(since.elapsed());
                    }
                }
                Err(_) => {
                    let since = *locked_since.get_or_insert_with(Instant::now);
                    max_locked_span = max_locked_span.max(since.elapsed());
                }
            }
            thread::yield_now();
        }
        if let Some(since) = locked_since.take() {
            max_locked_span = max_locked_span.max(since.elapsed());
        }

        // Wait for stop worker to finish killing & reaping the child cleanly.
        stop_child(&stop_arc, Instant::now() + Duration::from_secs(3));
        assert!(shared.is_reaped(), "L2: child must be reaped after stop deadline");
        assert!(
            poll_count.load(Ordering::Acquire) >= 5,
            "L2: expected >= 5 grace polls across 250 ms deadline, got {}",
            poll_count.load(Ordering::Acquire)
        );
        assert!(ok_probes > 0, "L2: SharedChild lock must be acquirable during grace sleeps");
        assert!(
            max_locked_span < Duration::from_millis(8),
            "L2: SharedChild lock was held continuously for {max_locked_span:?} (must NOT be held across 20 ms grace sleep)"
        );
    }

    #[cfg(unix)]
    #[test]
    fn erratum2_inline_last_resort_no_reap_no_drop_stop_l3() {
        // L3 (T-L13f / Erratum 2 §3.4 item 3): Tier 3 inline last resort must perform ZERO grace
        // sleep, ZERO `reap_bounded`, and set `skip_drop_stop = true` so `SpawnedServe::drop`
        // never runs `try_wait` or `stop()`.
        let mut child = Command::new("/bin/sh")
            .arg("-c")
            .arg("cat >/dev/null; exec sleep 40")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let shared = SharedChild::new(child);

        let grace_polls = Arc::new(AtomicU64::new(0));
        let grace_c = Arc::clone(&grace_polls);
        let lr_ran = Arc::new(AtomicBool::new(false));
        let lr_c = Arc::clone(&lr_ran);
        let spawner: StopWorkerSpawner = Arc::new(move |_| {
            Err(std::io::Error::new(
                ErrorKind::WouldBlock,
                "inject double spawn failure",
            ))
        });
        let hooks = Arc::new(TestStopHooks {
            spawner: Some(spawner),
            on_grace_poll_or_sleep: Some(Arc::new(move || {
                grace_c.fetch_add(1, Ordering::AcqRel);
            })),
            on_inline_last_resort: Some(Arc::new(move |_| {
                lr_c.store(true, Ordering::Release);
            })),
            ..Default::default()
        });

        let stop_arc = Arc::new(Mutex::new(StopState {
            cancel_write: None,
            cancel_stream: None,
            spawned: Some(SpawnedServe {
                child: shared.clone(),
                stdin,
                stderr_buf: Arc::new(Mutex::new(String::new())),
                stderr_done: None,
                stderr_thread: None,
                initialized: true,
                skip_drop_stop: false,
            }),
            in_flight: None,
            hooks: Some(hooks),
            reader_done: Arc::new(AtomicBool::new(false)),
        }));

        let t0 = Instant::now();
        stop_child(&stop_arc, Instant::now() + Duration::from_secs(5));
        let elapsed = t0.elapsed();

        assert!(lr_ran.load(Ordering::Acquire), "L3: inline last resort must run on double spawn failure");
        assert_eq!(grace_polls.load(Ordering::Acquire), 0, "L3: zero grace sleeps/polls on inline last resort");
        assert_eq!(shared.kill_count(), 1, "L3: exactly one kill() on inline last resort");
        assert!(
            !shared.is_reaped(),
            "L3: inline last resort must NOT call reap_bounded and must set skip_drop_stop=true so SpawnedServe::drop does not reap/stop"
        );
        assert!(
            elapsed < Duration::from_millis(250),
            "L3: inline last resort must return immediately without waiting/reaping, got {elapsed:?}"
        );
        // Clean up the killed child only AFTER asserting `!shared.is_reaped()`.
        assert!(
            shared.reap_bounded(Duration::from_secs(2)).is_some(),
            "L3: killed child must be reapable by test cleanup"
        );
    }

    #[cfg(unix)]
    #[test]
    fn erratum2_socket_client_drop_after_exit_with_stalled_l7_l4() {
        // L4 (Erratum 2 §3.2): `SocketClientInner::drop` must NOT wait again for `DISCONNECT_STOP_BOUND`
        // when a stop is already in flight (e.g., dropping client after AllowExit or after RunEvent::Exit
        // with L7 stalled). Uses real wall clock so Drop's `Instant::now() + DISCONNECT_STOP_BOUND`
        // would genuinely block 7 s if the `already_stopping` guard were removed!
        let pid = std::process::id();
        for mode in ["after_allow_exit", "after_run_event_exit"] {
            let tmp = std::env::temp_dir().join(format!("madc-l4-{mode}-{pid}.sock"));
            let _ = std::fs::remove_file(&tmp);
            let listener = UnixListener::bind(&tmp).unwrap();
            let (p_tx, p_rx) = mpsc::sync_channel::<()>(1);
            let peer = thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut buf = Vec::new();
                let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else { panic!() };
                let v: Value = serde_json::from_str(&req).unwrap();
                writeln!(w, "{}", json!({"id":v["id"],"result":{"protocolVersion":"madc-m1/1","serverInfo":{"name":"madc-engine","version":"0.0.0"}}})).unwrap();
                w.flush().unwrap();
                let _ = p_rx.recv_timeout(Duration::from_secs(5));
            });

            let mut child = Command::new("/bin/sh")
                .arg("-c")
                .arg("cat >/dev/null; exec sleep 40")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let stdin = child.stdin.take();
            let shared = SharedChild::new(child);

            let (entered_tx, entered_rx) = mpsc::sync_channel::<()>(1);
            let (release_tx, release_rx) = mpsc::sync_channel::<()>(1);
            let entered_m = Arc::new(Mutex::new(Some(entered_tx)));
            let release_m = Arc::new(Mutex::new(Some(release_rx)));
            let fake_now = Arc::new(Mutex::new(Instant::now()));
            let now_fn: Option<Arc<dyn Fn() -> Instant + Send + Sync>> =
                if mode == "after_run_event_exit" {
                    let c = Arc::clone(&fake_now);
                    Some(Arc::new(move || *c.lock().unwrap()))
                } else {
                    None
                };
            let hooks = Arc::new(TestStopHooks {
                now_fn: now_fn.clone(),
                on_poll_iter: Some(Arc::new(move || {
                    if let Some(tx) = entered_m.lock().unwrap().take() {
                        let _ = tx.send(());
                    }
                    if let Some(rx) = release_m.lock().unwrap().take() {
                        let _ = rx.recv_timeout(Duration::from_secs(10));
                    }
                })),
                ..Default::default()
            });

            let sink = Arc::new(TestSink::default());
            let cli = SocketClient::connect_existing_with_sink_and_hooks(
                tmp.to_str().unwrap(),
                Arc::clone(&sink) as Arc<dyn EventSink>,
                Some(SpawnedServe {
                    child: shared.clone(),
                    stdin,
                    stderr_buf: Arc::new(Mutex::new(String::new())),
                    stderr_done: None,
                    stderr_thread: None,
                    initialized: true,
                    skip_drop_stop: false,
                }),
                Some(hooks),
            )
            .unwrap();
            let stop_arc = Arc::clone(&cli.inner.stop_state);
            let ctrl = Arc::new(DesktopController::new());
            if let Some(nf) = now_fn.clone() {
                ctrl.set_clock_for_test(nf);
            }
            ctrl.set_client_for_test(cli.clone());

            if mode == "after_allow_exit" {
                assert_eq!(
                    ctrl.handle_close_or_exit_at(&*sink, Instant::now()),
                    CloseDecision::AllowExit
                );
                entered_rx
                    .recv_timeout(Duration::from_secs(2))
                    .expect("L4: L7 worker must enter stalled poll");
                // Drop controller's Arc so `cli` is the SOLE remaining reference to SocketClientInner.
                let _ = ctrl.client.lock().unwrap().take();
            } else {
                // Start RunEvent::Exit at current t0, wait until L7 worker enters stalled poll,
                // advance forward fake clock past EXIT_BOUND so Exit returns promptly while L7 stays
                // stalled, then reset fake clock to current `Instant::now()` before `drop(cli)` so
                // Drop's `Instant::now() + DISCONNECT_STOP_BOUND` would block 7 s if not guarded.
                let t0 = Instant::now();
                *fake_now.lock().unwrap() = t0;
                let ctrl_c = Arc::clone(&ctrl);
                let sink_c = Arc::clone(&sink);
                let exit_jh = thread::spawn(move || {
                    ctrl_c.handle_run_event_exit(&*sink_c, t0);
                });
                entered_rx
                    .recv_timeout(Duration::from_secs(2))
                    .expect("L4: L7 worker must enter stalled poll during RunEvent::Exit");
                *fake_now.lock().unwrap() = t0 + EXIT_BOUND + Duration::from_millis(50);
                exit_jh.join().unwrap();
                assert!(ctrl.client.lock().unwrap().is_none());
                // Reset clock to real current time so SocketClientInner::drop's 7 s bound is live.
                *fake_now.lock().unwrap() = Instant::now();
            }

            // `cli` is now the LAST Arc<SocketClientInner>; dropping it MUST NOT wait for the stalled L7!
            assert_eq!(Arc::strong_count(&cli.inner), 1);
            let (dropped_tx, dropped_rx) = mpsc::sync_channel::<()>(1);
            let drop_jh = thread::spawn(move || {
                drop(cli);
                let _ = dropped_tx.send(());
            });
            let drop_finished_promptly = dropped_rx.recv_timeout(Duration::from_millis(500)).is_ok();
            // Always release stalled L7 worker (and expire fake clock if used) before joining/asserting.
            *fake_now.lock().unwrap() = Instant::now() + EXIT_BOUND;
            let _ = release_tx.send(());
            drop_jh.join().unwrap();
            assert!(
                drop_finished_promptly,
                "L4 ({mode}): SocketClientInner::drop must NOT wait again (7 s) while a stop is already in flight"
            );

            stop_child(&stop_arc, Instant::now() + Duration::from_secs(3));
            assert!(shared.reap_bounded(Duration::from_secs(2)).is_some());
            let _ = p_tx.send(());
            peer.join().unwrap();
            let _ = std::fs::remove_file(&tmp);
        }
    }

    #[cfg(unix)]
    #[test]
    fn erratum1_cancel_pipe_fcntl_flags_l9() {
        // L9 (Erratum 1 §3.2): cancel pipe MUST set FD_CLOEXEC on both ends and O_NONBLOCK on write end.
        let (read_fd, write_fd) = create_cancel_pipe().expect("create_cancel_pipe must succeed");

        let r_fd_flags = unsafe { libc::fcntl(read_fd.as_raw_fd(), libc::F_GETFD) };
        assert!(r_fd_flags >= 0, "F_GETFD on cancel pipe read end failed");
        assert_ne!(
            r_fd_flags & libc::FD_CLOEXEC,
            0,
            "L9: cancel pipe read end must have FD_CLOEXEC set"
        );

        let w_fd_flags = unsafe { libc::fcntl(write_fd.as_raw_fd(), libc::F_GETFD) };
        assert!(w_fd_flags >= 0, "F_GETFD on cancel pipe write end failed");
        assert_ne!(
            w_fd_flags & libc::FD_CLOEXEC,
            0,
            "L9: cancel pipe write end must have FD_CLOEXEC set"
        );

        let w_fl_flags = unsafe { libc::fcntl(write_fd.as_raw_fd(), libc::F_GETFL) };
        assert!(w_fl_flags >= 0, "F_GETFL on cancel pipe write end failed");
        assert_ne!(
            w_fl_flags & libc::O_NONBLOCK,
            0,
            "L9: cancel pipe write end must have O_NONBLOCK set"
        );

        let r_fl_flags = unsafe { libc::fcntl(read_fd.as_raw_fd(), libc::F_GETFL) };
        assert!(r_fl_flags >= 0, "F_GETFL on cancel pipe read end failed");
        assert_eq!(
            r_fl_flags & libc::O_NONBLOCK,
            0,
            "L9: cancel pipe read end should remain blocking (polled via libc::poll)"
        );
    }

    #[cfg(unix)]
    #[test]
    fn reader_wakes_drain_on_single_forwardable_notification_without_followup() {
        // Regression test for reader_thread_loop Notification wake: a single Forwardable
        // notification with NO later RPC response, blank line, overflow, or disconnect must wake
        // drain_thread_loop and reach the sink within a bounded wait.
        let pid = std::process::id();
        let tmp = std::env::temp_dir().join(format!("madc-notif-wake-{pid}.sock"));
        let _ = std::fs::remove_file(&tmp);
        let listener = UnixListener::bind(&tmp).unwrap();
        let (send_notif_tx, send_notif_rx) = mpsc::sync_channel::<()>(1);
        let (peer_done_tx, peer_done_rx) = mpsc::sync_channel::<()>(1);

        let peer = thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut w = s.try_clone().unwrap();
            let mut r = BufReader::new(s);
            let mut buf = Vec::new();
            let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else {
                panic!("expected initialize");
            };
            let v: Value = serde_json::from_str(&req).unwrap();
            writeln!(
                w,
                "{}",
                json!({
                    "id": v["id"],
                    "result": {
                        "protocolVersion": "madc-m1/1",
                        "serverInfo": { "name": "madc-engine", "version": "0.0.0" }
                    }
                })
            )
            .unwrap();
            w.flush().unwrap();

            // Wait until client has parked drain_thread_loop cleanly in Open, then send ONE
            // Forwardable notification and NOTHING else (no response, no blank line, no EOF).
            let _ = send_notif_rx.recv_timeout(Duration::from_secs(5));
            writeln!(
                w,
                "{}",
                json!({
                    "method": "room/updated",
                    "params": { "reason": "thread", "threadId": "thr_solo_wake" }
                })
            )
            .unwrap();
            w.flush().unwrap();

            // Keep socket open until client verifies receipt at sink.
            let _ = peer_done_rx.recv_timeout(Duration::from_secs(10));
        });

        let sink = Arc::new(TestSink::default());
        let client = SocketClient::connect_existing_with_sink(
            tmp.to_str().unwrap(),
            Arc::clone(&sink) as Arc<dyn EventSink>,
        )
        .unwrap();

        // Deterministically park `drain_thread_loop` inside `cv.wait(guard)` before sending the
        // solo notification (zero sleep): enqueue one warmup event, notify, wait for emit, then
        // acquire+drop `owner`. Because `drain_step` emits while holding `owner` and returns
        // `Some(false)` when `fifo` becomes empty, `owner` is not released until `cv.wait(guard)`.
        {
            let mut o = client.inner.owner.lock().unwrap();
            let _ = o.enqueue_forwardable(
                "room/updated".to_string(),
                json!({ "reason": "thread", "threadId": "thr_warmup_park" }),
            );
            client.inner.drain_cv.notify_all();
        }
        let park_dl = Instant::now() + Duration::from_secs(2);
        while Instant::now() < park_dl
            && !sink.engine_events.lock().unwrap().iter().any(|(_, v)| {
                v["method"] == "room/updated" && v["params"]["threadId"] == "thr_warmup_park"
            })
        {
            thread::yield_now();
        }
        assert!(
            sink.engine_events.lock().unwrap().iter().any(|(_, v)| {
                v["method"] == "room/updated" && v["params"]["threadId"] == "thr_warmup_park"
            }),
            "warmup event must drain so drain_thread_loop parks on cv.wait"
        );
        // Acquiring `owner` now proves `drain_thread_loop` has released it inside `cv.wait(guard)`.
        drop(client.inner.owner.lock().unwrap());

        // Trigger the single Forwardable notification and wait bounded for it to reach `sink`.
        let _ = send_notif_tx.send(());
        let wait_dl = Instant::now() + Duration::from_secs(2);
        while Instant::now() < wait_dl
            && !sink.engine_events.lock().unwrap().iter().any(|(_, v)| {
                v["method"] == "room/updated" && v["params"]["threadId"] == "thr_solo_wake"
            })
        {
            thread::yield_now();
        }
        let received = sink.engine_events.lock().unwrap().iter().any(|(_, v)| {
            v["method"] == "room/updated" && v["params"]["threadId"] == "thr_solo_wake"
        });
        assert!(
            received,
            "single Forwardable notification must wake drain_thread_loop and reach sink without any later response, blank line, or disconnect"
        );
        assert!(
            client.inner.owner.lock().unwrap().fifo.is_empty(),
            "fifo must be drained after wake"
        );

        let _ = peer_done_tx.send(());
        client.disconnect();
        peer.join().unwrap();
        let _ = std::fs::remove_file(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn reader_wakes_drain_on_single_dropped_notification_without_followup() {
        // L-N1: a single Unknown notification enqueues a `madc/events-dropped` notice via
        // `record_drop_and_maybe_enqueue` (first drop due at once). The wake at
        // `reader_thread_loop` (`term.is_none() && !o.fifo.is_empty()`) must deliver it to
        // `sink.engine_events` within 2 s with NO later response, blank line, or disconnect.
        let pid = std::process::id();
        let tmp = std::env::temp_dir().join(format!("madc-drop-wake-{pid}.sock"));
        let _ = std::fs::remove_file(&tmp);
        let listener = UnixListener::bind(&tmp).unwrap();
        let (send_notif_tx, send_notif_rx) = mpsc::sync_channel::<()>(1);
        let (peer_done_tx, peer_done_rx) = mpsc::sync_channel::<()>(1);

        let peer = thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut w = s.try_clone().unwrap();
            let mut r = BufReader::new(s);
            let mut buf = Vec::new();
            let BoundedLine::Line(req) = read_bounded_line(&mut r, &mut buf) else {
                panic!("expected initialize");
            };
            let v: Value = serde_json::from_str(&req).unwrap();
            writeln!(
                w,
                "{}",
                json!({
                    "id": v["id"],
                    "result": {
                        "protocolVersion": "madc-m1/1",
                        "serverInfo": { "name": "madc-engine", "version": "0.0.0" }
                    }
                })
            )
            .unwrap();
            w.flush().unwrap();

            // Wait until drain_thread_loop is parked, then send ONE unknown notification and NOTHING else.
            let _ = send_notif_rx.recv_timeout(Duration::from_secs(5));
            writeln!(
                w,
                "{}",
                json!({
                    "method": "unknown/solo_drop",
                    "params": {}
                })
            )
            .unwrap();
            w.flush().unwrap();

            let _ = peer_done_rx.recv_timeout(Duration::from_secs(10));
        });

        let sink = Arc::new(TestSink::default());
        let client = SocketClient::connect_existing_with_sink(
            tmp.to_str().unwrap(),
            Arc::clone(&sink) as Arc<dyn EventSink>,
        )
        .unwrap();

        // Deterministically park `drain_thread_loop` inside `cv.wait(guard)` (zero sleep).
        {
            let mut o = client.inner.owner.lock().unwrap();
            let _ = o.enqueue_forwardable(
                "room/updated".to_string(),
                json!({ "reason": "thread", "threadId": "thr_warmup_drop_park" }),
            );
            client.inner.drain_cv.notify_all();
        }
        let park_dl = Instant::now() + Duration::from_secs(2);
        while Instant::now() < park_dl
            && !sink.engine_events.lock().unwrap().iter().any(|(_, v)| {
                v["method"] == "room/updated" && v["params"]["threadId"] == "thr_warmup_drop_park"
            })
        {
            thread::yield_now();
        }
        assert!(
            sink.engine_events.lock().unwrap().iter().any(|(_, v)| {
                v["method"] == "room/updated" && v["params"]["threadId"] == "thr_warmup_drop_park"
            }),
            "warmup event must drain so drain_thread_loop parks on cv.wait"
        );
        drop(client.inner.owner.lock().unwrap());

        // Send exactly one unknown notification and verify `madc/events-dropped` reaches sink within 2 s.
        let _ = send_notif_tx.send(());
        let wait_dl = Instant::now() + Duration::from_secs(2);
        while Instant::now() < wait_dl
            && !sink.engine_events.lock().unwrap().iter().any(|(_, v)| {
                v["method"] == "madc/events-dropped"
                    && v["params"]["count"] == 1
                    && v["params"]["reason"] == "unknown-notification"
            })
        {
            thread::yield_now();
        }
        let received = sink.engine_events.lock().unwrap().iter().any(|(_, v)| {
            v["method"] == "madc/events-dropped"
                && v["params"]["count"] == 1
                && v["params"]["reason"] == "unknown-notification"
        });
        assert!(
            received,
            "L-N1: single Unknown notification must wake drain_thread_loop and deliver madc/events-dropped {{count:1, reason:\"unknown-notification\"}} within 2 s"
        );
        assert!(
            client.inner.owner.lock().unwrap().fifo.is_empty(),
            "L-N1: fifo must be drained after drop-notice wake"
        );

        let _ = peer_done_tx.send(());
        client.disconnect();
        peer.join().unwrap();
        let _ = std::fs::remove_file(&tmp);
    }
}
