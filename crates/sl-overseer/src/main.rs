//! `overseer`: starts `sl-server`, shows its console with colors, forwards typed commands,
//! writes a log and restarts the server when it crashes or asks for a restart.
//!
//! It plays the role of the original LocalAdmin and speaks the same TCP console protocol, so
//! the server runs exactly as it would under the stock launcher.
mod protocol;

use protocol::{Code, Entry};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long the server has to connect to the console after it starts.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(60);
/// The server sends a heartbeat every 5 seconds; this many seconds without one means it hung.
const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(30);
/// Pause before starting the server again.
const RESTART_DELAY: Duration = Duration::from_secs(3);

const USAGE: &str = "\
Usage: overseer [PORT] [OPTIONS] [-- SERVER_ARGS...]

Starts sl-server on PORT (asks if omitted) and attaches to its console.
Run it from the SCP: Secret Laboratory Dedicated Server folder.

Options:
  --server <PATH>   sl-server executable (default: next to overseer)
  --logs <DIR>      log folder (default: OverseerLogs)
  --no-restart      don't restart the server when it crashes
  -h, --help        show this help

Arguments after -- are passed to sl-server unchanged.
Type server commands at the prompt. `quit` stops the server and exits.";

struct Options {
    port: u16,
    server: PathBuf,
    logs: PathBuf,
    restart: bool,
    extra: Vec<String>,
}

fn main() -> ExitCode {
    terminal::enable_colors();
    let options = match parse_args(std::env::args().skip(1).collect()) {
        Ok(Some(options)) => options,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("{e}\n\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    if !options.server.exists() {
        eprintln!("Can't find the server executable at {}. Use --server <PATH>.", options.server.display());
        return ExitCode::FAILURE;
    }
    let log = match Log::create(&options.logs, options.port) {
        Ok(log) => Arc::new(log),
        Err(e) => {
            eprintln!("Can't create the log in {}: {e}", options.logs.display());
            return ExitCode::FAILURE;
        }
    };
    log.status(&format!("Overseer for rust-sl. Log: {}", log.path.display()));
    let input = spawn_input();
    loop {
        match run_session(&options, &log, &input) {
            Ok(Next::Stop) => break,
            Ok(Next::Restart) if options.restart => {
                log.status(&format!("Restarting the server in {} seconds...", RESTART_DELAY.as_secs()));
                std::thread::sleep(RESTART_DELAY);
            }
            Ok(Next::Restart) => {
                log.status("Restart is disabled (--no-restart). Exiting.");
                break;
            }
            Err(e) => {
                log.error(&format!("Can't start the server: {e}"));
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}

fn parse_args(args: Vec<String>) -> Result<Option<Options>, String> {
    let mut port = None;
    let mut server = None;
    let mut logs = PathBuf::from("OverseerLogs");
    let mut restart = true;
    let mut extra = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--no-restart" => restart = false,
            "--server" => server = Some(PathBuf::from(args.next().ok_or("--server needs a path")?)),
            "--logs" => logs = PathBuf::from(args.next().ok_or("--logs needs a folder")?),
            "--" => extra.extend(args.by_ref()),
            _ if port.is_none() && !arg.starts_with('-') => {
                port = Some(arg.parse::<u16>().map_err(|_| format!("Invalid port: {arg}"))?);
            }
            _ => return Err(format!("Unknown argument: {arg}")),
        }
    }
    let port = match port {
        Some(port) => port,
        None => ask_port()?,
    };
    let server = server.unwrap_or_else(default_server);
    Ok(Some(Options { port, server, logs, restart, extra }))
}

fn ask_port() -> Result<u16, String> {
    print!("Port to run the server on [7777]: ");
    io::stdout().flush().ok();
    let mut line = String::new();
    io::stdin().read_line(&mut line).map_err(|e| e.to_string())?;
    let line = line.trim();
    if line.is_empty() {
        return Ok(7777);
    }
    line.parse().map_err(|_| format!("Invalid port: {line}"))
}

/// `sl-server` next to this executable.
fn default_server() -> PathBuf {
    let name = if cfg!(windows) { "sl-server.exe" } else { "sl-server" };
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join(name))).unwrap_or_else(|| PathBuf::from(name))
}

enum Next {
    Stop,
    Restart,
}

/// What the server said about its exit, from `OutputCodes`.
mod exit_action {
    pub const NONE: u8 = 0;
    pub const SHUTDOWN: u8 = 1;
    pub const RESTART: u8 = 2;
}

/// Starts the server once and runs until it exits.
fn run_session(options: &Options, log: &Arc<Log>, input: &Receiver<String>) -> io::Result<Next> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let console_port = listener.local_addr()?.port();
    log.status(&format!("Starting {} on port {}...", options.server.display(), options.port));
    let mut child = start_server(options, console_port)?;
    let startup = capture_startup_output(&mut child);

    let Some(stream) = accept(&listener, &mut child)? else {
        let status = child.wait()?;
        // Give the pipes a moment to drain, then show what the server printed.
        std::thread::sleep(Duration::from_millis(200));
        for line in startup.lines.lock().expect("startup lock").drain(..) {
            log.text(7, &line);
        }
        log.error(&format!("The server exited before connecting to the console ({status})."));
        return Ok(Next::Restart);
    };
    startup.connected.store(true, Relaxed);
    let mut writer = stream.try_clone()?;
    let action = Arc::new(AtomicU8::new(exit_action::NONE));
    let heartbeat = Arc::new(Mutex::new(None::<Instant>));
    let (closed_tx, closed) = mpsc::channel();
    {
        let (log, action, heartbeat) = (log.clone(), action.clone(), heartbeat.clone());
        std::thread::spawn(move || {
            read_console(stream, &log, &action, &heartbeat);
            let _ = closed_tx.send(());
        });
    }

    loop {
        match input.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => {
                if !line.trim().is_empty() && protocol::write_command(&mut writer, line.trim()).is_err() {
                    log.error("Can't send the command: the console connection is closed.");
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            // Standard input closed (for example, running as a service): keep supervising.
            Err(RecvTimeoutError::Disconnected) => std::thread::sleep(Duration::from_millis(200)),
        }
        if let Some(status) = child.try_wait()? {
            let _ = closed.recv_timeout(Duration::from_secs(2));
            return Ok(match action.load(Relaxed) {
                exit_action::SHUTDOWN => {
                    log.status("The server shut down.");
                    Next::Stop
                }
                exit_action::RESTART => {
                    log.status("The server asked for a restart.");
                    Next::Restart
                }
                _ if status.success() => {
                    log.status("The server exited.");
                    Next::Stop
                }
                _ => {
                    log.error(&format!("The server crashed ({status})."));
                    Next::Restart
                }
            });
        }
        let last = *heartbeat.lock().expect("heartbeat lock");
        if last.is_some_and(|t| t.elapsed() > HEARTBEAT_TIMEOUT) {
            log.error(&format!("No heartbeat for {} seconds: the server is not responding. Killing it.", HEARTBEAT_TIMEOUT.as_secs()));
            let _ = child.kill();
            let _ = child.wait();
            return Ok(Next::Restart);
        }
    }
}

fn start_server(options: &Options, console_port: u16) -> io::Result<Child> {
    let mut command = Command::new(&options.server);
    command
        .arg(format!("-port{}", options.port))
        .arg(format!("-console{console_port}"))
        .arg(format!("-id{}", std::process::id()))
        .arg("-heartbeat")
        .args(&options.extra)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Ctrl+C reaches only overseer; the server sees `-id` exit and stops on its own.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command.spawn()
}

/// The server's own output before it connects to the console. The same lines arrive over the
/// console once it connects, so they are only shown if it never does.
struct Startup {
    connected: Arc<AtomicBool>,
    lines: Arc<Mutex<Vec<String>>>,
}

fn capture_startup_output(child: &mut Child) -> Startup {
    let startup = Startup { connected: Arc::default(), lines: Arc::default() };
    let pipes: [Option<Box<dyn io::Read + Send>>; 2] =
        [child.stdout.take().map(|p| Box::new(p) as _), child.stderr.take().map(|p| Box::new(p) as _)];
    for pipe in pipes.into_iter().flatten() {
        let (connected, lines) = (startup.connected.clone(), startup.lines.clone());
        std::thread::spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                if !connected.load(Relaxed) {
                    lines.lock().expect("startup lock").push(terminal::strip_ansi(&line));
                }
            }
        });
    }
    startup
}

fn accept(listener: &TcpListener, child: &mut Child) -> io::Result<Option<TcpStream>> {
    listener.set_nonblocking(true)?;
    let started = Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false)?;
                stream.set_nodelay(true)?;
                return Ok(Some(stream));
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        if child.try_wait()?.is_some() {
            return Ok(None);
        }
        if started.elapsed() > CONNECT_TIMEOUT {
            let _ = child.kill();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn read_console(stream: TcpStream, log: &Log, action: &AtomicU8, heartbeat: &Mutex<Option<Instant>>) {
    let mut reader = BufReader::new(stream);
    loop {
        match protocol::read_entry(&mut reader) {
            Ok(Some(Entry::Text { color, text })) => log.text(color, &text),
            Ok(Some(Entry::Code(code))) => match code {
                Code::Heartbeat => *heartbeat.lock().expect("heartbeat lock") = Some(Instant::now()),
                Code::ExitActionShutdown | Code::ExitActionSilentShutdown => action.store(exit_action::SHUTDOWN, Relaxed),
                Code::ExitActionRestart => action.store(exit_action::RESTART, Relaxed),
                Code::ExitActionReset => action.store(exit_action::NONE, Relaxed),
                Code::RoundRestart => log.status("Round restarted."),
                Code::IdleEnter => log.status("The server entered idle mode."),
                Code::IdleExit => log.status("The server left idle mode."),
                Code::Unknown(_) => {}
            },
            Ok(None) | Err(_) => return,
        }
    }
}

/// Lines typed at the prompt, for the lifetime of the program.
fn spawn_input() -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                return;
            }
        }
    });
    rx
}

/// The console and the log file.
struct Log {
    path: PathBuf,
    file: Mutex<File>,
}

impl Log {
    fn create(dir: &Path, port: u16) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let stamp = chrono::Local::now().format("%Y-%m-%d %H.%M.%S");
        let path = dir.join(format!("Overseer {stamp} {port}.log"));
        let file = File::options().create(true).append(true).open(&path)?;
        Ok(Self { path, file: Mutex::new(file) })
    }

    /// A line from the server in a `ConsoleColor`.
    fn text(&self, color: u8, text: &str) {
        let time = terminal::clock();
        println!("{}[{time}] {text}{}", terminal::color(color), terminal::RESET);
        if let Ok(mut file) = self.file.lock() {
            let _ = writeln!(file, "[{time}] {text}");
        }
    }

    /// A message from overseer itself.
    fn status(&self, text: &str) {
        self.text(11, &format!("[Overseer] {text}"));
    }

    fn error(&self, text: &str) {
        self.text(12, &format!("[Overseer] {text}"));
    }
}

mod terminal {
    pub const RESET: &str = "\x1b[0m";

    /// The ANSI color of a `ConsoleColor`.
    pub fn color(console_color: u8) -> &'static str {
        const ANSI: [&str; 16] = [
            "\x1b[30m", "\x1b[34m", "\x1b[32m", "\x1b[36m", "\x1b[31m", "\x1b[35m", "\x1b[33m", "\x1b[37m", "\x1b[90m",
            "\x1b[94m", "\x1b[92m", "\x1b[96m", "\x1b[91m", "\x1b[95m", "\x1b[93m", "\x1b[97m",
        ];
        ANSI.get(usize::from(console_color)).copied().unwrap_or("\x1b[37m")
    }

    /// The local time, in the format the original LocalAdmin uses.
    pub fn clock() -> String {
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f %:z").to_string()
    }

    /// Removes the escape sequences of the server's own colored output.
    pub fn strip_ansi(line: &str) -> String {
        let mut out = String::with_capacity(line.len());
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            if c == '\x1b' {
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    /// Lets the Windows console interpret ANSI colors.
    #[cfg(windows)]
    pub fn enable_colors() {
        use windows_sys::Win32::System::Console::{
            GetConsoleMode, GetStdHandle, SetConsoleMode, ENABLE_VIRTUAL_TERMINAL_PROCESSING, STD_OUTPUT_HANDLE,
        };
        // SAFETY: the standard output handle is owned by the process and only queried and configured.
        unsafe {
            let handle = GetStdHandle(STD_OUTPUT_HANDLE);
            let mut mode = 0;
            if GetConsoleMode(handle, &mut mode) != 0 {
                SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
            }
        }
    }
    #[cfg(not(windows))]
    pub fn enable_colors() {}

    #[cfg(test)]
    mod tests {
        #[test]
        fn strips_escape_sequences() {
            assert_eq!(super::strip_ansi("\x1b[2m2026\x1b[0m \x1b[32m INFO\x1b[0m ok"), "2026  INFO ok");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_port_options_and_server_args() {
        let o = parse_args(args(&["7778", "--no-restart", "--server", "x/sl-server", "--", "-configpath", "cfg"])).unwrap().unwrap();
        assert_eq!(o.port, 7778);
        assert!(!o.restart);
        assert_eq!(o.server, PathBuf::from("x/sl-server"));
        assert_eq!(o.extra, ["-configpath", "cfg"]);
        assert!(parse_args(args(&["--help"])).unwrap().is_none());
        assert!(parse_args(args(&["port"])).is_err());
        assert!(parse_args(args(&["7777", "--bogus"])).is_err());
    }
}
