//! Single instance + CLI trigger: later launches send one line to the running app.
//! Protocol: one ASCII line, `capture` or `run <action> [<target>]`; anything else
//! is dropped (see `parse_command`, the one place that decides what is accepted).
//! An optional second line `activate <token>` carries the desktop's activation token
//! (`XDG_ACTIVATION_TOKEN` / `DESKTOP_STARTUP_ID` the launcher gave the CLI): the
//! overlay opens activated with it. A copy that reads one line ignores it.
//!
//! The endpoint is per user, so another account can neither squat it (making our
//! instance think one is already running) nor send it commands:
//! - Unix: a socket file in `$XDG_RUNTIME_DIR` (0700 by spec), else in a 0700
//!   `opencircle-<uid>` dir we own under the temp dir; peers must have our uid.
//! - Windows: a pipe named after the user's SID (unique per account, whatever the
//!   name's letters) whose DACL admits only its owner. A copy older than that
//!   listens on the pipe named after `%USERNAME%`: only `quit_older` ever opens it (an
//!   update asks it to quit), and only after its server proved to run as us.
use std::io::{self, BufRead, BufReader, Read, Write};
use std::time::{Duration, Instant};

use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{ListenerOptions, Name};

use crate::Triggers;
use crate::shared::config::Target;

/// Longest accepted command line; anything longer is dropped (but `studio`'s,
/// which carries a file's path: `MAX_STUDIO_LINE`).
const MAX_LINE: u64 = 64;
/// The longest path `studio <file>` carries (bytes), and its line (hex: 2 per byte).
const MAX_PATH: usize = 4096;
const MAX_STUDIO_LINE: u64 = ("studio ".len() + 2 * MAX_PATH + 1) as u64;
const MAX_ACTION: usize = 32;
/// Longest accepted token line (`activate ` + token + newline); longer is dropped.
const MAX_TOKEN_LINE: u64 = 256;

/// A command from a later launch. Built only by `parse_command` / `from_args`, so an
/// action here is always well-formed and known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Capture,
    /// A bare second launch (the empty line, internal: not a CLI command): open Settings.
    OpenSettings,
    /// Ask the running instance to exit (removes its tray icon cleanly).
    Quit,
    /// Internal, not a CLI command: asks which version runs. The answer is the line
    /// `version X.Y.Z`; v0.1.x does not know it and closes without one.
    Version,
    /// `target: None` = the target the user configured for that action.
    Run {
        action: String,
        target: Option<Target>,
    },
    /// `opencircle studio [file]`: OpenCircle Studio, on that picture (an absolute path).
    Studio(Option<std::path::PathBuf>),
}

impl Command {
    /// The wire form, without the newline.
    pub fn line(&self) -> String {
        match self {
            Command::Capture => "capture".into(),
            Command::OpenSettings => String::new(),
            Command::Quit => "quit".into(),
            Command::Version => "version".into(),
            Command::Run {
                action,
                target: None,
            } => format!("run {action}"),
            Command::Run {
                action,
                target: Some(t),
            } => format!("run {action} {}", super::target_name(*t)),
            Command::Studio(None) => "studio".into(),
            // the path in hex: any bytes, one plain ASCII line
            Command::Studio(Some(path)) => match path_bytes(path) {
                Some(b) => format!(
                    "studio {}",
                    b.iter().map(|b| format!("{b:02x}")).collect::<String>()
                ),
                None => "studio".into(),
            },
        }
    }

    /// Parses the command line after the program name:
    /// `capture` (extra words ignored, as before) or `run <action> [--target <t>]`.
    pub fn from_args(args: &[String]) -> Result<Command, String> {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        match args.as_slice() {
            ["capture", ..] => Ok(Command::Capture),
            ["run", action] => run(action, None),
            ["run", action, "--target", t] => run(action, Some(t)),
            ["run", action, t] if t.starts_with("--target=") => {
                run(action, Some(&t["--target=".len()..]))
            }
            ["run"] => Err("run needs an action, like `opencircle run translate`".into()),
            ["studio"] => Ok(Command::Studio(None)),
            ["studio", file] => {
                let path = std::fs::canonicalize(file)
                    .map_err(|e| format!("cannot open \"{}\": {e}", printable(file)))?;
                match path_bytes(&path).is_some_and(|b| b.len() <= MAX_PATH) {
                    true => Ok(Command::Studio(Some(path))),
                    false => Err("the file's path is too long".into()),
                }
            }
            _ => Err("unrecognised arguments".into()),
        }
    }
}

fn run(action: &str, target: Option<&str>) -> Result<Command, String> {
    let well_formed = (1..=MAX_ACTION).contains(&action.len())
        && action
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
    if !well_formed || !super::known_action(action) {
        return Err(format!("unknown action \"{}\"", printable(action)));
    }
    // A Labs feature that is off: the CLI says how to turn it on (`main`: exit status 2).
    crate::features::settings::labs::command_allowed(
        &crate::shared::config::current().labs,
        action,
    )?;
    let target = match target {
        None => None,
        Some(t) => Some(super::parse_target(t).ok_or_else(|| {
            format!(
                "unknown target \"{}\" (full_screen, circle, last_region or window)",
                printable(t)
            )
        })?),
    };
    Ok(Command::Run {
        action: action.into(),
        target,
    })
}

/// A path's bytes for the wire (Windows: its UTF-8; a path that has none: `None`).
fn path_bytes(path: &std::path::Path) -> Option<Vec<u8>> {
    #[cfg(unix)]
    return Some(std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec());
    #[cfg(not(unix))]
    path.to_str().map(|s| s.as_bytes().to_vec())
}

/// `path_bytes` back to a path: absolute only (a relative one would resolve
/// against the running app's folder, not the caller's).
fn bytes_path(bytes: Vec<u8>) -> Option<std::path::PathBuf> {
    #[cfg(unix)]
    let path = std::path::PathBuf::from(
        <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(bytes),
    );
    #[cfg(not(unix))]
    let path = std::path::PathBuf::from(String::from_utf8(bytes).ok()?);
    (path.is_absolute() && !path.as_os_str().is_empty()).then_some(path)
}

/// Lower-case hex (two digits a byte) to bytes; at most `MAX_PATH` of them.
fn unhex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) || hex.len() > 2 * MAX_PATH {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect()
}

/// Echo-safe copy of untrusted text for an error message.
fn printable(s: &str) -> String {
    s.chars()
        .take(MAX_ACTION)
        .map(|c| if c.is_ascii_graphic() { c } else { '?' })
        .collect()
}

/// Strict parse of one wire line (newline included: an unfinished line is rejected).
pub fn parse_command(line: &str) -> Result<Command, String> {
    let line = line.strip_suffix('\n').ok_or("incomplete line")?;
    if !line.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
        return Err("not plain ASCII text".into());
    }
    if line.len() > MAX_LINE as usize && !line.starts_with("studio ") {
        return Err("line too long".into());
    }
    let words: Vec<&str> = line.split(' ').collect();
    match words.as_slice() {
        ["studio"] => Ok(Command::Studio(None)),
        ["studio", hex] => unhex(hex)
            .and_then(bytes_path)
            .map(|p| Command::Studio(Some(p)))
            .ok_or_else(|| "bad path".into()),
        ["capture"] => Ok(Command::Capture),
        [""] => Ok(Command::OpenSettings),
        ["quit"] => Ok(Command::Quit),
        ["version"] => Ok(Command::Version),
        ["run", action] => run(action, None),
        ["run", action, target] => run(action, Some(target)),
        _ => Err("unknown command".into()),
    }
}

/// Reads one command from a peer: at most `MAX_LINE` bytes, valid UTF-8, complete;
/// then the optional activation token line (at most `MAX_TOKEN_LINE` bytes).
fn read_command(peer: impl Read) -> Result<(Command, Option<String>), String> {
    let mut peer = BufReader::new(peer.take(MAX_STUDIO_LINE + MAX_TOKEN_LINE));
    let mut line = String::new();
    (&mut peer)
        .take(MAX_STUDIO_LINE)
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    let command = parse_command(&line)?;
    // `version` is a question, not a launch: it has no token, and its asker keeps the
    // connection open for the answer, so a second read here would wait for nothing.
    if command == Command::Version {
        return Ok((command, None));
    }
    let mut next = String::new();
    let _ = peer.read_line(&mut next);
    Ok((command, parse_token_line(&next)))
}

/// The token of an `activate <token>\n` line; anything else is none.
fn parse_token_line(line: &str) -> Option<String> {
    let token = line.strip_prefix("activate ")?.strip_suffix('\n')?;
    valid_token(token).then(|| token.to_string())
}

/// A token we pass on: printable ASCII, no spaces, of a sane length.
fn valid_token(token: &str) -> bool {
    (1..=(MAX_TOKEN_LINE as usize - "activate \n".len())).contains(&token.len())
        && token.bytes().all(|b| b.is_ascii_graphic())
}

/// The activation token the desktop gave this launch: Wayland's
/// `XDG_ACTIVATION_TOKEN` in a Wayland session, else X11's `DESKTOP_STARTUP_ID`
/// (startup notification); the other one when only it is set.
#[cfg(any(target_os = "linux", test))]
fn launch_token(wayland: bool, xdg: Option<String>, startup_id: Option<String>) -> Option<String> {
    let (first, second) = match wayland {
        true => (xdg, startup_id),
        false => (startup_id, xdg),
    };
    first
        .filter(|t| valid_token(t))
        .or(second.filter(|t| valid_token(t)))
}

/// Sends `command` to the running instance, with this launch's activation token
/// (if the desktop gave one). `Err` = no instance is running.
pub fn forward(command: &str) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    let token = launch_token(
        crate::shared::platform::sys::session::wayland_session(),
        std::env::var("XDG_ACTIVATION_TOKEN").ok(),
        std::env::var("DESKTOP_STARTUP_ID").ok(),
    );
    #[cfg(not(target_os = "linux"))]
    let token: Option<String> = None;
    let mut stream = connect()?;
    stream.write_all(wire(command, token.as_deref()).as_bytes())
}

/// What `forward` sends: the command line, then the token line if there is one.
fn wire(command: &str, token: Option<&str>) -> String {
    match token {
        Some(t) => format!("{command}\nactivate {t}\n"),
        None => format!("{command}\n"),
    }
}

/// The version a running instance answers: `Ok(None)` = one runs but gives no
/// answer (v0.1.x, or hung), `Err` = none runs.
pub fn running_version() -> io::Result<Option<String>> {
    let mut stream = connect()?;
    stream.write_all(b"version\n")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(stream.take(MAX_LINE)).read_line(&mut line);
        let _ = tx.send(line);
    });
    let line = rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    Ok(line.strip_prefix("version ").map(|v| v.trim().to_string()))
}

/// Is the instance that answered `answer` (see `running_version`) older than `ours`?
/// No answer = older than the `version` command itself. An answer we can't read is left alone.
pub fn is_older(answer: Option<&str>, ours: &str) -> bool {
    match answer {
        None => true,
        Some(v) => matches!(
            (crate::shared::update::version(v), crate::shared::update::version(ours)),
            (Some(theirs), Some(ours)) if theirs < ours
        ),
    }
}

/// Is an instance running? Connects and sends nothing (the listener drops it).
pub fn running() -> bool {
    connect().is_ok()
}

/// A connection to the running instance.
fn connect() -> io::Result<LocalSocketStream> {
    LocalSocketStream::connect(endpoint()?)
}

/// An update over an older copy (Windows): the copy that still listens on the pipe named
/// after `%USERNAME%` is asked to quit and waited for, so two copies never run. `true` =
/// none is left (none was there, or it quit); `false` = it did not quit in time (an
/// unsaved-work question of its own, say): the caller must not start another. Never a
/// start/no-start decision, and the pipe is trusted only when its server runs as us
/// (another user or process could have created the old name first): opened with
/// identification-only impersonation, then the server's token user must be ours.
#[cfg(windows)]
pub fn quit_older() -> bool {
    let Some(mut pipe) = open_older() else {
        return true;
    };
    if pipe.write_all(b"quit\n").is_err() {
        return false;
    }
    drop(pipe);
    for _ in 0..50 {
        if open_older().is_none() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

#[cfg(unix)]
pub fn quit_older() -> bool {
    true
}

#[cfg(windows)]
fn open_older() -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    // SECURITY_IDENTIFICATION (with SQOS_PRESENT, which std adds): the server may learn who
    // we are, never act as us
    const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;
    let user = std::env::var("USERNAME").unwrap_or_default();
    let pipe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(format!(r"\\.\pipe\{}", legacy_pipe_name(&user)))
        .ok()?;
    crate::shared::platform::sys::serve_once::pipe_server_is_ours(&pipe).then_some(pipe)
}

/// How long `forward_or_start` waits for a freshly started instance.
const START_WAIT: Duration = Duration::from_secs(5);
const START_POLL: Duration = Duration::from_millis(50);

/// Sends `command` to the running instance; with none running, calls `start` (it
/// launches the app in the background) and retries until the socket accepts or
/// `START_WAIT` is over.
pub fn forward_or_start(command: &str, start: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    retry_forward(|| forward(command), start, START_WAIT, START_POLL)
}

fn retry_forward(
    mut send: impl FnMut() -> io::Result<()>,
    start: impl FnOnce() -> io::Result<()>,
    wait: Duration,
    poll: Duration,
) -> io::Result<()> {
    if send().is_ok() {
        return Ok(());
    }
    start()?;
    let deadline = Instant::now() + wait;
    loop {
        std::thread::sleep(poll);
        match send() {
            Ok(()) => return Ok(()),
            Err(e) if Instant::now() >= deadline => return Err(e),
            Err(_) => {}
        }
    }
}

/// Becomes the running instance: serves commands from later launches on a thread.
pub fn listen(tx: Triggers) -> io::Result<()> {
    #[cfg(unix)]
    hold_instance_lock()?;
    let listener = listener_options(endpoint()?)?.create_sync()?;
    std::thread::spawn(move || {
        for conn in listener.incoming().filter_map(Result::ok) {
            if !peer_is_us(&conn) {
                continue;
            }
            // One thread per connection: a client that sends nothing can't block the rest.
            // ponytail: no read timeout; only our own user can connect, so a stalled
            // client costs one parked thread, not the service.
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut conn = conn;
                // Dropped silently: the peer is a script, not a person to explain to.
                match read_command(&mut conn) {
                    Ok((Command::Version, _)) => {
                        let _ = writeln!(conn, "version {}", env!("CARGO_PKG_VERSION"));
                    }
                    Ok((command, token)) => {
                        if let Some(token) = token {
                            super::activation::offer(token);
                        }
                        let _ = tx.unbounded_send(super::trigger(&command, Instant::now()));
                    }
                    Err(_) => {}
                }
            });
        }
    });
    Ok(())
}

#[cfg(unix)]
fn endpoint() -> io::Result<Name<'static>> {
    use interprocess::local_socket::GenericFilePath;
    private_dir()?
        .join("opencircle.sock")
        .to_fs_name::<GenericFilePath>()
}

/// The folder of the socket and the lock (see `socket_dir`), checked to be ours alone.
#[cfg(unix)]
fn private_dir() -> io::Result<std::path::PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

    let uid = current_uid();
    let dir = socket_dir(
        std::env::var_os("XDG_RUNTIME_DIR"),
        uid,
        &std::env::temp_dir(),
    );
    if std::env::var_os("XDG_RUNTIME_DIR").is_none_or(|d| d.is_empty()) {
        // Our fallback dir: create it 0700, or accept it only if it is ours and private.
        match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        let meta = std::fs::symlink_metadata(&dir)?;
        if !meta.is_dir() || meta.uid() != uid || meta.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("{} is not a private directory of this user", dir.display()),
            ));
        }
    }
    Ok(dir)
}

/// The single-instance lock: an exclusive `flock` on `opencircle.lock` beside the socket,
/// held until the process ends (the OS drops it with a crash too). Only its holder may
/// listen, so two launches at the same moment cannot both become "the" instance (the
/// second one would delete the first one's socket file). `AddrInUse` = another copy has it.
#[cfg(unix)]
fn hold_instance_lock() -> io::Result<()> {
    static HELD: std::sync::OnceLock<std::fs::File> = std::sync::OnceLock::new();
    if HELD.get().is_some() {
        return Ok(());
    }
    let file = lock_file(&private_dir()?.join("opencircle.lock"))?;
    let _ = HELD.set(file);
    Ok(())
}

#[cfg(unix)]
fn lock_file(path: &std::path::Path) -> io::Result<std::fs::File> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .open(path)?;
    // SAFETY: flock on a descriptor we own; it only takes or refuses the lock.
    match unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } {
        0 => Ok(file),
        _ => match io::Error::last_os_error() {
            e if e.kind() == io::ErrorKind::WouldBlock => Err(io::ErrorKind::AddrInUse.into()),
            e => Err(e),
        },
    }
}

/// Where the socket lives: the runtime dir, else a per-uid dir under `temp`.
#[cfg(unix)]
fn socket_dir(
    runtime: Option<std::ffi::OsString>,
    uid: u32,
    temp: &std::path::Path,
) -> std::path::PathBuf {
    match runtime {
        Some(dir) if !dir.is_empty() => dir.into(),
        _ => temp.join(format!("opencircle-{uid}")),
    }
}

#[cfg(unix)]
fn current_uid() -> u32 {
    // SAFETY: geteuid has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

#[cfg(unix)]
fn listener_options(name: Name<'static>) -> io::Result<ListenerOptions<'static>> {
    // A socket file left by a crashed instance is replaced (we only get here
    // after connecting to it failed).
    Ok(ListenerOptions::new().name(name).try_overwrite(true))
}

#[cfg(unix)]
fn peer_is_us(conn: &LocalSocketStream) -> bool {
    conn.peer_creds()
        .ok()
        .and_then(|creds| creds.euid())
        .is_some_and(|uid| uid == current_uid())
}

#[cfg(windows)]
fn endpoint() -> io::Result<Name<'static>> {
    use interprocess::local_socket::GenericNamespaced;
    let sid =
        crate::shared::platform::sys::serve_once::own_sid_string().map_err(io::Error::other)?;
    pipe_name(&sid).to_ns_name::<GenericNamespaced>()
}

/// The user's pipe: named after the SID text ("S-1-5-21-..."), which is unique per
/// account (a name's letters are not: "أحمد" and "محمد" read the same once cut to ASCII).
#[cfg_attr(not(windows), allow(dead_code))]
fn pipe_name(sid: &str) -> String {
    format!("opencircle-{sid}")
}

/// The pipe of the copies before the SID name: `%USERNAME%` cut to `[A-Za-z0-9_-]`.
#[cfg_attr(not(windows), allow(dead_code))]
fn legacy_pipe_name(user: &str) -> String {
    let user: String = user
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("opencircle-{user}")
}

#[cfg(windows)]
fn listener_options(name: Name<'static>) -> io::Result<ListenerOptions<'static>> {
    use interprocess::os::windows::local_socket::ListenerOptionsExt;
    use interprocess::os::windows::security_descriptor::SecurityDescriptor;
    // Protected DACL with one ACE: full access for the owner (the creating user).
    // ponytail: a pipe pre-created by another user under our name still makes us
    // exit as "already running" (DoS only); verify the server's owner if it matters.
    let sd = SecurityDescriptor::deserialize(widestring::u16cstr!("D:P(A;;GA;;;OW)"))?;
    Ok(ListenerOptions::new().name(name).security_descriptor(sd))
}

#[cfg(windows)]
fn peer_is_us(_conn: &LocalSocketStream) -> bool {
    true // the pipe's DACL already admits only our user
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    fn run_of(action: &str, target: Option<Target>) -> Command {
        Command::Run {
            action: action.into(),
            target,
        }
    }

    /// The CLI is frozen, but a feature that is off answers with why, and the
    /// usual refusal: `main` prints it with the usage and exits with status 2.
    #[test]
    fn the_cli_refuses_a_hidden_features_target_with_a_clear_message() {
        for (action, title) in [("song_search", "Song search"), ("live_pin", "Pins")] {
            let msg = Command::from_args(&args(&["run", action])).unwrap_err();
            assert_eq!(
                msg,
                format!("\"{action}\" is off: turn on {title} in Settings > Labs")
            );
            // Also with a target, and on the wire (the running app's own check).
            assert!(Command::from_args(&args(&["run", action, "--target", "window"])).is_err());
            assert!(parse_command(&format!("run {action}\n")).is_err());
        }
        // Everything else is as before; an unknown action keeps its own message.
        assert!(Command::from_args(&args(&["run", "translate"])).is_ok());
        // Snip is out of Labs (N-41)
        for action in ["snip", "edit", "colour_picker", "ruler"] {
            assert!(
                Command::from_args(&args(&["run", action])).is_ok(),
                "{action}"
            );
        }
        assert!(parse_command("run translate full_screen\n").is_ok());
        assert_eq!(
            Command::from_args(&args(&["run", "nope"])).unwrap_err(),
            "unknown action \"nope\""
        );
    }

    #[test]
    fn parses_the_wire_lines() {
        assert_eq!(parse_command("capture\n"), Ok(Command::Capture));
        assert_eq!(parse_command("quit\n"), Ok(Command::Quit));
        assert_eq!(Command::Quit.line(), "quit");
        assert_eq!(
            parse_command("run translate\n"),
            Ok(run_of("translate", None))
        );
        assert_eq!(
            parse_command("run ai_explain circle\n"),
            Ok(run_of("ai_explain", Some(Target::Circle)))
        );
        assert_eq!(
            parse_command("run copy_text last_region\n"),
            Ok(run_of("copy_text", Some(Target::LastRegion)))
        );
    }

    #[test]
    fn rejects_bad_wire_lines() {
        for bad in [
            "capture", // unfinished
            "",
            "Capture\n",
            "capture now\n",
            "capture \n",
            "run\n",
            "run \n",
            "run  translate\n", // empty word
            "run nope\n",       // unknown action
            "run Translate\n",
            "run translate sideways\n", // bad target
            "run translate circle x\n",
            "run translate\r\n",
            "run trans\tlate\n",
            "run tr\u{e4}nslate\n",
            "run ../../etc/passwd\n",
            "run translate\0\n",
            "\x1b[2Jrun translate\n",
            "capture\nrun translate\n",
            &format!("run {}\n", "a".repeat(33)),
        ] {
            assert!(parse_command(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn reads_from_a_peer_with_limits() {
        let read = |bytes: &[u8]| read_command(io::Cursor::new(bytes.to_vec())).map(|(c, _)| c);
        assert_eq!(read(b"capture\n"), Ok(Command::Capture));
        assert!(read(b"capture\n\xff").is_ok(), "only the first line counts");
        assert!(read(b"run tran\xffslate\n").is_err(), "invalid UTF-8");
        assert!(read(&[0xff; 10]).is_err());
        assert!(read(b"").is_err());
        // Longer than MAX_LINE: cut short before the newline, so incomplete.
        let long = format!("run translate {}\n", "x".repeat(200));
        assert!(read(long.as_bytes()).is_err());
        let just_over = format!("run {}\n", "a".repeat(MAX_LINE as usize));
        assert!(read(just_over.as_bytes()).is_err());
    }

    /// `opencircle studio [file]`: the file's absolute path rides in hex on one
    /// line (any bytes, any length up to `MAX_PATH`); a relative or broken one is dropped.
    #[test]
    fn studio_carries_its_file_on_one_line() {
        let read =
            |bytes: &str| read_command(io::Cursor::new(bytes.as_bytes().to_vec())).map(|(c, _)| c);
        assert_eq!(read("studio\n"), Ok(Command::Studio(None)));
        let path = std::env::temp_dir()
            .join("a folder of shots")
            .join("Ünïcode shot ✓.png");
        let line = Command::Studio(Some(path.clone())).line();
        assert!(line.is_ascii() && line.len() > MAX_LINE as usize);
        assert_eq!(read(&format!("{line}\n")), Ok(Command::Studio(Some(path))));
        // relative, odd-length or not hex: dropped
        let hex = |s: &str| s.bytes().map(|b| format!("{b:02x}")).collect::<String>();
        assert!(read(&format!("studio {}\n", hex("shot.png"))).is_err());
        assert!(read("studio abc\n").is_err());
        assert!(read("studio zz\n").is_err());
        // other commands keep their short limit
        assert!(read(&format!("run translate {}\n", "x".repeat(100))).is_err());
        // the CLI: a file that isn't there is an error, not a command
        let missing = vec!["studio".to_string(), "/no/such/picture.png".to_string()];
        assert!(Command::from_args(&missing).is_err());
        assert_eq!(
            Command::from_args(&["studio".to_string()]),
            Ok(Command::Studio(None))
        );
    }

    /// The token rides on a second line: a copy that reads one line (v0.1.x) still
    /// runs the command, and ours takes the token only from a well-formed line.
    #[test]
    fn the_activation_token_travels_on_a_second_line() {
        let read = |bytes: &str| read_command(io::Cursor::new(bytes.as_bytes().to_vec()));
        let token = "gnome-shell/OpenCircle/2345-0-host_TIME98765";
        let sent = wire("capture", Some(token));
        assert_eq!(sent, format!("capture\nactivate {token}\n"));
        assert_eq!(read(&sent), Ok((Command::Capture, Some(token.into()))));
        assert_eq!(read("capture\n"), Ok((Command::Capture, None)));
        assert_eq!(wire("capture", None), "capture\n");
        // the old reader: the first line alone is the command
        assert_eq!(
            parse_command(sent.split_inclusive('\n').next().unwrap()),
            Ok(Command::Capture)
        );
        assert_eq!(
            read(&wire("run snip circle", Some("abc"))),
            Ok((run_of("snip", Some(Target::Circle)), Some("abc".into())))
        );
        for bad in [
            "capture\nactivate \n",
            "capture\nactivate a b\n",
            "capture\nactivate abc",
            "capture\nactivate ab\x1bc\n",
            "capture\nactivate\tabc\n",
            "capture\nfocus abc\n",
            &format!("capture\nactivate {}\n", "a".repeat(300)),
        ] {
            assert_eq!(read(bad), Ok((Command::Capture, None)), "{bad:?}");
        }
        // a bad command is refused whatever follows
        assert!(read("nope\nactivate abc\n").is_err());
    }

    #[test]
    fn the_launch_token_follows_the_session() {
        let s = |v: &str| Some(v.to_string());
        assert_eq!(launch_token(true, s("wl"), s("x")), s("wl"));
        assert_eq!(launch_token(false, s("wl"), s("x")), s("x"));
        assert_eq!(launch_token(true, None, s("x")), s("x"));
        assert_eq!(launch_token(false, s("wl"), None), s("wl"));
        assert_eq!(launch_token(true, s(""), s("x")), s("x"), "empty = unset");
        assert_eq!(launch_token(true, s("a b"), None), None);
        assert_eq!(launch_token(true, None, None), None);
    }

    #[test]
    fn parses_cli_arguments() {
        assert_eq!(
            Command::from_args(&args(&["capture"])),
            Ok(Command::Capture)
        );
        assert_eq!(
            Command::from_args(&args(&["capture", "extra"])),
            Ok(Command::Capture)
        );
        assert_eq!(
            Command::from_args(&args(&["run", "translate"])),
            Ok(run_of("translate", None))
        );
        assert_eq!(
            Command::from_args(&args(&["run", "lens", "--target", "full_screen"])),
            Ok(run_of("lens", Some(Target::FullScreen)))
        );
        assert_eq!(
            Command::from_args(&args(&["run", "lens", "--target=circle"])),
            Ok(run_of("lens", Some(Target::Circle)))
        );
        for bad in [
            &["run"][..],
            &["run", "nope"],
            &["run", "lens", "--target"],
            &["run", "lens", "--target", "x"],
            &["run", "lens", "--target=x"],
            &["run", "lens", "circle"],
            &["run", "lens", "--target", "circle", "more"],
            &["run", "lens\n"],
            &["go"],
        ] {
            assert!(Command::from_args(&args(bad)).is_err(), "{bad:?}");
        }
    }

    /// A launch that finds an older copy running takes over from it; v0.1.x gives no
    /// answer to `version`, which counts as older.
    #[test]
    fn an_older_or_silent_instance_is_taken_over() {
        assert!(is_older(None, "0.2.0"));
        assert!(is_older(Some("0.1.1"), "0.1.2"));
        assert!(is_older(Some("0.1.9"), "0.2.0"));
        assert!(!is_older(Some("0.2.0"), "0.2.0"));
        assert!(
            !is_older(Some("0.3.0"), "0.2.0"),
            "never downgrade a newer copy"
        );
        assert!(!is_older(Some("garbage"), "0.2.0"));
        assert_eq!(parse_command("version\n"), Ok(Command::Version));
    }

    /// A peer that sends its bytes once, then never closes nor writes again: reading
    /// past them would hang a real connection.
    struct SendsOnceThenHangs(Option<Vec<u8>>);
    impl Read for SendsOnceThenHangs {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let bytes = self
                .0
                .take()
                .expect("read again: would wait for the peer forever");
            buf[..bytes.len()].copy_from_slice(&bytes);
            Ok(bytes.len())
        }
    }

    /// Regression (w20): the `version` question must be answered without waiting for a
    /// token line, or an equal-version copy looks silent and gets taken over.
    #[test]
    fn the_version_query_never_waits_for_a_second_line() {
        let started = Instant::now();
        let got = read_command(SendsOnceThenHangs(Some(b"version\n".to_vec())));
        assert_eq!(got, Ok((Command::Version, None)));
        assert!(started.elapsed() < Duration::from_millis(50));
        // a new asker -> an old (one-line) receiver: its first line is the whole message
        assert_eq!(parse_command("version\n"), Ok(Command::Version));
        // an old sender (one line, then closes) -> ours: no token, no wait
        let old = read_command(io::Cursor::new(b"capture\n".to_vec()));
        assert_eq!(old, Ok((Command::Capture, None)));
        // the same-version answer is not "older": no takeover
        assert!(!is_older(
            Some(env!("CARGO_PKG_VERSION")),
            env!("CARGO_PKG_VERSION")
        ));
    }

    /// M5: only one process holds the single-instance lock; it frees when it ends.
    #[cfg(unix)]
    #[test]
    fn the_instance_lock_has_one_holder_at_a_time() {
        let dir = std::env::temp_dir().join(format!("oc-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("opencircle.lock");
        let first = lock_file(&path).unwrap();
        let second = lock_file(&path);
        assert_eq!(second.unwrap_err().kind(), io::ErrorKind::AddrInUse);
        drop(first);
        assert!(
            lock_file(&path).is_ok(),
            "the lock frees when its holder ends"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_live_listener_answers_version_at_once_and_forwards_with_a_token() {
        use interprocess::local_socket::{ListenerOptions, Stream};
        let dir = std::env::temp_dir().join(format!("oc-w20-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.sock");
        let name = path
            .clone()
            .to_fs_name::<interprocess::local_socket::GenericFilePath>()
            .unwrap();
        let listener = ListenerOptions::new()
            .name(name.clone())
            .create_sync()
            .unwrap();
        let server = std::thread::spawn(move || {
            let mut seen = vec![];
            for conn in listener.incoming().take(2) {
                let mut conn = conn.unwrap();
                match read_command(&mut conn) {
                    Ok((Command::Version, _)) => {
                        writeln!(conn, "version {}", env!("CARGO_PKG_VERSION")).unwrap()
                    }
                    Ok(other) => seen.push(other),
                    Err(e) => panic!("{e}"),
                }
            }
            seen
        });
        // the asker keeps its connection open, as `running_version` does
        let t = Instant::now();
        let mut c = Stream::connect(name.clone()).unwrap();
        c.write_all(b"version\n").unwrap();
        let mut line = String::new();
        BufReader::new(&mut c).read_line(&mut line).unwrap();
        assert_eq!(line, format!("version {}\n", env!("CARGO_PKG_VERSION")));
        assert!(
            t.elapsed() < Duration::from_millis(100),
            "{:?}",
            t.elapsed()
        );
        let mut c = Stream::connect(name).unwrap();
        c.write_all(wire("capture", Some("tok1")).as_bytes())
            .unwrap();
        drop(c);
        assert_eq!(
            server.join().unwrap(),
            vec![(Command::Capture, Some("tok1".into()))]
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_empty_line_opens_settings() {
        assert_eq!(parse_command("\n"), Ok(Command::OpenSettings));
        assert_eq!(Command::OpenSettings.line(), "");
        assert!(matches!(
            super::super::trigger(&Command::OpenSettings, Instant::now()),
            crate::Trigger::OpenSettings
        ));
    }

    #[test]
    fn what_we_send_is_what_we_accept() {
        for command in [
            Command::Capture,
            Command::OpenSettings,
            Command::Version,
            run_of("translate", None),
            run_of("ai_explain", Some(Target::Circle)),
            run_of("copy_text", Some(Target::LastRegion)),
            run_of("lens", Some(Target::FullScreen)),
        ] {
            assert_eq!(parse_command(&format!("{}\n", command.line())), Ok(command));
        }
    }

    #[cfg(unix)]
    #[test]
    fn socket_dir_prefers_runtime_dir_and_falls_back_per_uid() {
        let tmp = std::path::Path::new("/tmp");
        assert_eq!(
            socket_dir(Some("/run/user/1000".into()), 1000, tmp),
            std::path::PathBuf::from("/run/user/1000")
        );
        assert_eq!(socket_dir(None, 1000, tmp), tmp.join("opencircle-1000"));
        assert_eq!(
            socket_dir(Some("".into()), 42, tmp),
            tmp.join("opencircle-42")
        );
    }

    #[test]
    fn forward_or_start_starts_once_and_waits_for_the_socket() {
        let err = || Err(io::Error::from(io::ErrorKind::NotFound));
        let (mut sends, mut starts) = (0, 0);
        // Socket comes up on the 4th try, after `start` ran once.
        let r = retry_forward(
            || {
                sends += 1;
                if sends >= 4 { Ok(()) } else { err() }
            },
            || {
                starts += 1;
                Ok(())
            },
            Duration::from_secs(5),
            Duration::from_millis(1),
        );
        assert!(r.is_ok());
        assert_eq!((sends, starts), (4, 1));
        // A running instance: no start at all.
        let mut started = false;
        let r = retry_forward(
            || Ok(()),
            || {
                started = true;
                Ok(())
            },
            Duration::ZERO,
            Duration::ZERO,
        );
        assert!(r.is_ok() && !started);
        // Never comes up: bounded, and the error comes back.
        let t = Instant::now();
        let r = retry_forward(
            err,
            || Ok(()),
            Duration::from_millis(30),
            Duration::from_millis(5),
        );
        assert!(r.is_err() && t.elapsed() < Duration::from_secs(2));
        // Cannot start: error at once, no waiting.
        let r = retry_forward(
            err,
            || Err(io::Error::other("no exe")),
            Duration::from_secs(60),
            Duration::from_secs(60),
        );
        assert_eq!(r.unwrap_err().to_string(), "no exe");
    }

    /// M3: the pipe is named after the account's SID, so two accounts never share one;
    /// the old name (cut to ASCII) is only what an older copy listens on.
    #[test]
    fn pipe_name_is_per_account_not_per_letters() {
        let (ahmad, mohammad) = ("أحمد", "محمد");
        assert_eq!(
            legacy_pipe_name(ahmad),
            legacy_pipe_name(mohammad),
            "the old name could not tell them apart"
        );
        assert_ne!(
            pipe_name("S-1-5-21-1-2-3-1001"),
            pipe_name("S-1-5-21-1-2-3-1002")
        );
        assert_eq!(
            pipe_name("S-1-5-21-1-2-3-1001"),
            "opencircle-S-1-5-21-1-2-3-1001"
        );
        assert_eq!(legacy_pipe_name("amer"), "opencircle-amer");
        assert_eq!(
            legacy_pipe_name(r"DOMAIN\Amer Z"),
            "opencircle-DOMAIN_Amer_Z"
        );
    }
}

/// fuzz064: whatever another local process writes to the control socket.
#[cfg(test)]
mod fuzz064 {
    use super::*;
    use crate::shared::fuzz_kit::fuzz;

    #[test]
    fn fuzz_control_socket_lines_never_panic() {
        fuzz(
            "socket",
            &[
                b"run translate\n",
                b"studio 2f746d702f612e706e67\n",
                b"activate abc\n",
                b"version\n",
            ],
            &[
                b"run ",
                b"studio ",
                b"\n",
                b"capture",
                b"quit",
                b"activate ",
            ],
            |b| {
                let s = String::from_utf8_lossy(b);
                let _ = parse_command(&s);
                let _ = parse_token_line(&s);
                let _ = read_command(b);
                let _ = is_older(Some(&s), "0.6.4");
            },
        );
    }
}
