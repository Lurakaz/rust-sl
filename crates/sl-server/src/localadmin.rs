//! The connection to LocalAdmin: `ServerOutput.TcpConsole` and the control
//! codes of `ServerOutput.OutputCodes`.
use crate::logs::Message;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::{mpsc, OnceLock};
use std::time::Duration;

/// `TcpConsole.DefaultReceiveBufferSize` / `DefaultSendBufferSize`.
const DEFAULT_RX: i32 = 25_000;
const DEFAULT_TX: i32 = 200_000;

/// `OutputCodes` sent by this binary; the game's come with `RoundEvent::Output`.
pub mod code {
    pub const ROUND_RESTART: u8 = 16;
    pub const IDLE_ENTER: u8 = 17;
    pub const IDLE_EXIT: u8 = 18;
    pub const RESTART: u8 = 22;
    pub const HEARTBEAT: u8 = 23;
}

/// `ConsoleColor`.
pub mod color {
    pub const GRAY: u8 = 7;
    pub const RED: u8 = 12;
    pub const YELLOW: u8 = 14;
}

enum Entry {
    Text(String, u8),
    Code(u8),
    /// Answered once everything before it was written.
    Flush(mpsc::Sender<()>),
}
/// `ServerStatic.ServerOutput`.
static OUTPUT: OnceLock<mpsc::Sender<Entry>> = OnceLock::new();

/// `ServerConsole.AddOutputEntry`.
pub fn add_code(code: u8) {
    if let Some(tx) = OUTPUT.get() {
        let _ = tx.send(Entry::Code(code));
    }
}
/// Waits for the queue to reach LocalAdmin before the process exits.
pub fn flush() {
    let (tx, rx) = mpsc::channel();
    if OUTPUT.get().is_some_and(|out| out.send(Entry::Flush(tx)).is_ok()) {
        let _ = rx.recv_timeout(Duration::from_secs(1));
    }
}

/// The receive and send sizes in use, then the ones `TcpConsole` was given.
pub type Buffers = [i32; 4];

/// `TcpConsole.Start`. Lines from LocalAdmin go to `commands`.
pub fn connect(port: u16, rx_size: Option<i32>, tx_size: Option<i32>, commands: tokio::sync::mpsc::UnboundedSender<String>) -> std::io::Result<Buffers> {
    let rx_size = rx_size.filter(|&n| n > 100).unwrap_or(DEFAULT_RX);
    let tx_size = tx_size.filter(|&n| n > 350).unwrap_or(DEFAULT_TX);
    let stream = TcpStream::connect(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))?;
    stream.set_nodelay(true)?;
    let socket = socket2::SockRef::from(&stream);
    socket.set_recv_buffer_size(rx_size as usize)?;
    socket.set_send_buffer_size(tx_size as usize)?;
    let buffers = [socket.recv_buffer_size()? as i32, socket.send_buffer_size()? as i32, rx_size, tx_size];
    let reader = stream.try_clone()?;
    let (tx, rx) = mpsc::channel();
    let max_text = tx_size as usize - 5;
    std::thread::Builder::new().name("Dedicated server console output".into()).spawn(move || send(stream, &rx, max_text))?;
    std::thread::Builder::new().name("Dedicated server console input".into()).spawn(move || receive(reader, &commands))?;
    let _ = OUTPUT.set(tx);
    Ok(buffers)
}

/// `TextOutputEntry.GetBytes`: the color, the length and the UTF-8 text.
fn text_bytes(text: &str, color: u8) -> Vec<u8> {
    let mut bytes = vec![color];
    bytes.extend((text.len() as i32).to_le_bytes());
    bytes.extend(text.as_bytes());
    bytes
}
/// `TcpConsole.Send`.
fn send(mut stream: TcpStream, entries: &mpsc::Receiver<Entry>, max_text: usize) {
    for entry in entries {
        let result = match entry {
            Entry::Code(code) => stream.write_all(&[code]),
            Entry::Text(text, color) => {
                let chars: Vec<char> = text.chars().collect();
                chars.chunks(max_text).try_for_each(|c| stream.write_all(&text_bytes(&c.iter().collect::<String>(), color)))
            }
            Entry::Flush(done) => {
                let _ = done.send(());
                Ok(())
            }
        };
        // LocalAdmin is gone. The original retries every entry forever.
        if result.is_err() {
            return;
        }
    }
}
/// `TcpConsole.Receive`: a length, then a UTF-8 command.
fn receive(mut stream: TcpStream, commands: &tokio::sync::mpsc::UnboundedSender<String>) {
    /// Longer than anything LocalAdmin can type.
    const LIMIT: usize = 1 << 24;
    loop {
        let mut length = [0; 4];
        if stream.read_exact(&mut length).is_err() {
            // The original logs this in a loop until the process ends.
            tracing::error!("[TcpConsole] Received header length is NOT 4! Received data amount: 0.");
            return;
        }
        let Some(length) = usize::try_from(i32::from_le_bytes(length)).ok().filter(|&n| n <= LIMIT) else {
            tracing::error!("[TcpConsole] Received an invalid data length.");
            return;
        };
        let mut data = vec![0; length];
        if stream.read_exact(&mut data).is_err() || commands.send(String::from_utf8_lossy(&data).into_owned()).is_err() {
            return;
        }
    }
}

/// `ServerConsole.PrintFormattedString`: every part outside and inside the
/// color tags is an entry of its own, and sized text is left out.
fn formatted(text: &str, default: u8) -> Vec<(String, u8)> {
    let text = remove_sized(text);
    let mut rest = text.trim();
    let mut parts = Vec::new();
    while let Some((start, end)) = tag(rest, "<color=", "</color>") {
        parts.push((rest[..start].to_owned(), default));
        let (name, inner) = rest[start + "<color=".len()..end - "</color>".len()].split_once('>').unwrap_or_default();
        let name = name.replace(['"', '\''], "");
        let inner = inner.split('<').next().unwrap_or_default();
        parts.push((inner.to_owned(), console_color(&name).unwrap_or(default)));
        rest = &rest[end..];
    }
    parts.push((rest.to_owned(), default));
    parts.retain(|(text, _)| !text.trim().is_empty());
    parts
}
fn remove_sized(text: &str) -> String {
    let mut rest = text;
    let mut out = String::new();
    while let Some((start, end)) = tag(rest, "<size=", "</size>") {
        out += &rest[..start];
        rest = &rest[end..];
    }
    out + rest
}
/// The first `<open(.*?)close>` of a line, ignoring the case.
fn tag(text: &str, open: &str, close: &str) -> Option<(usize, usize)> {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    loop {
        let start = from + lower[from..].find(open)?;
        let inner = start + open.len();
        let line = lower[inner..].find('\n').map_or(lower.len(), |i| inner + i);
        if let Some(end) = lower[inner..line].find(close) {
            return Some((start, inner + end + close.len()));
        }
        from = inner;
    }
}
/// The `ConsoleColor` of a color tag.
fn console_color(name: &str) -> Option<u8> {
    const NAMES: [&str; 16] = [
        "Black", "DarkBlue", "DarkGreen", "DarkCyan", "DarkRed", "DarkMagenta", "DarkYellow", "Gray", "DarkGray", "Blue",
        "Green", "Cyan", "Red", "Magenta", "Yellow", "White",
    ];
    if name.starts_with('#') {
        return sl_game::parse_color(name).map(closest_color);
    }
    let index = NAMES.iter().position(|n| n.eq_ignore_ascii_case(name.trim()));
    // Enum.TryParse takes numbers too.
    index.map(|i| i as u8).or_else(|| name.trim().parse::<i32>().ok().map(|n| n as u8))
}
/// `Misc.ClosestConsoleColor(color, excludeDark: false)`.
fn closest_color([r, g, b, _]: [f32; 4]) -> u8 {
    // ServerConsole.ConsoleColorToColor; most entries are not in 0 to 1.
    const COLORS: [[f32; 3]; 16] = [
        [0., 0., 0.], [0., 88., 248.], [0., 88., 0.], [0., 183., 235.], [168., 0., 32.], [255., 0., 144.],
        [172., 124., 0.], [216., 216., 216.], [0.5, 0.5, 0.5], [0., 0., 1.], [0., 1., 0.], [0., 1., 1.], [1., 0., 0.],
        [1., 0., 1.], [1., 0.92156863, 0.015686275], [252., 252., 252.],
    ];
    /// Color's equality operator.
    fn same(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum::<f32>() < 9.999_999e-11
    }
    let color = [r, g, b];
    let known = [
        ([0., 1., 0.], 10),
        ([1., 0., 0.], 12),
        ([0.5, 0.5, 0.5], 15),
        ([1., 1., 1.], 15),
        ([0., 0., 0.], 15),
        ([1., 0., 1.], 13),
        ([1., 0.92156863, 0.015686275], 14),
        ([1., 180. / 255., 0.], 6),
        ([80. / 255., 150. / 255., 80. / 255.], 2),
    ];
    if let Some(&(_, code)) = known.iter().find(|(c, _)| same(*c, color)) {
        return code;
    }
    let distance = |c: &[f32; 3]| c.iter().zip(color).map(|(a, b)| (f64::from(*a) - f64::from(b)).powi(2)).sum::<f64>();
    let closest = (0..16u8).min_by(|&a, &b| distance(&COLORS[usize::from(a)]).total_cmp(&distance(&COLORS[usize::from(b)])));
    closest.unwrap_or(15)
}

/// Sends what `ServerConsole.AddLog` prints.
pub struct ConsoleLayer;
impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for ConsoleLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        let Some(tx) = OUTPUT.get() else { return };
        let color = match *event.metadata().level() {
            tracing::Level::ERROR => color::RED,
            tracing::Level::WARN => color::YELLOW,
            _ => color::GRAY,
        };
        let mut message = Message::default();
        event.record(&mut message);
        for (text, color) in formatted(&message.0, color) {
            let _ = tx.send(Entry::Text(text, color));
        }
    }
}

/// `ServerStatic.OnConsoleExited`: returns when the `-id` process exits.
#[cfg(windows)]
pub fn wait_for_exit(pid: u32) {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE},
    };
    // SAFETY: the handle is checked and closed once, after its last use.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !process.is_null() {
            WaitForSingleObject(process, INFINITE);
            CloseHandle(process);
        }
    }
}
#[cfg(not(windows))]
pub fn wait_for_exit(pid: u32) {
    while std::path::Path::new(&format!("/proc/{pid}")).exists() {
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::layer::SubscriberExt;

    #[test]
    fn color_tags_split_the_line_and_sizes_disappear() {
        let parts = |text: &str| formatted(text, color::GRAY);
        assert_eq!(parts("<size=50>GOODBYE!</size>"), []);
        assert_eq!(parts("a <color=RED>b</color> c"), [("a ".into(), 7), ("b".into(), 12), (" c".into(), 7)]);
        assert_eq!(parts("<Color=#00ff00>x<b>y</b></color>"), [("x".into(), 10)]);
        assert_eq!(parts("<color=red>open"), [("<color=red>open".into(), 7)]);
        assert_eq!(parts("<color=nope>x</color>"), [("x".into(), 7)]);
        assert_eq!(console_color("#FF96DE"), Some(13));
        assert_eq!(console_color("#00FFFF"), Some(11));
        assert_eq!(console_color("#FFFF00"), Some(14));
    }

    #[test]
    fn localadmin_gets_text_and_codes_and_sends_commands() {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let port = listener.local_addr().unwrap().port();
        let buffers = connect(port, Some(50), Some(1000), tx).unwrap();
        assert_eq!(buffers[2..], [DEFAULT_RX, 1000]);
        let (mut admin, _) = listener.accept().unwrap();
        admin.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        tracing::subscriber::with_default(tracing_subscriber::registry().with(ConsoleLayer), || {
            tracing::info!("olá");
            add_code(code::ROUND_RESTART);
            tracing::error!("{}", "x".repeat(1200));
        });
        flush();
        let mut expected = vec![7, 4, 0, 0, 0];
        expected.extend("olá".as_bytes());
        expected.push(16);
        expected.extend(text_bytes(&"x".repeat(995), 12));
        expected.extend(text_bytes(&"x".repeat(205), 12));
        let mut sent = vec![0; expected.len()];
        admin.read_exact(&mut sent).unwrap();
        assert_eq!(sent, expected);
        admin.write_all(&[4, 0, 0, 0]).unwrap();
        admin.write_all(b"help").unwrap();
        assert_eq!(rx.blocking_recv().unwrap(), "help");
    }

    #[test]
    fn a_missing_console_process_counts_as_exited() {
        wait_for_exit(u32::MAX - 3);
    }
}
