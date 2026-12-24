//! ServerLogs.AppendLog and the ServerConsole outputs of the process.
use sl_game::LogOutput;
use std::fmt::{Debug, Write as _};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use tracing::field::{Field, Visit};

/// Writes `ServerLogs/<port>/Round *.txt` and `Metrics/<port>/Round *.json` off the game loop.
pub struct LogWriter {
    tx: Option<mpsc::Sender<LogOutput>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl LogWriter {
    /// `folder` is FileManager.GetAppFolder.
    pub fn new(folder: PathBuf, port: u16) -> Self {
        let dir = folder.join("ServerLogs").join(port.to_string());
        let metrics = folder.join("Metrics").join(port.to_string());
        let (tx, rx) = mpsc::channel();
        let run = move || {
            let mut file: Option<std::fs::File> = None;
            for output in rx {
                let result = match output {
                    LogOutput::Start(name) => std::fs::create_dir_all(&dir).and_then(|()| {
                        let file_options = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(name))?;
                        file = Some(file_options);
                        Ok(())
                    }),
                    LogOutput::Line(line) => file.as_mut().map_or(Ok(()), |f| writeln!(f, "{line}")),
                    LogOutput::Metrics { name, text } => {
                        std::fs::create_dir_all(&metrics).and_then(|()| std::fs::write(metrics.join(name), text))
                    }
                };
                if let Err(e) = result {
                    tracing::warn!("Failed to write the server logs: {e}");
                }
            }
        };
        let thread = std::thread::Builder::new().name("Saving server logs to file".into()).spawn(run);
        Self { tx: Some(tx), thread: thread.ok() }
    }

    pub fn write(&self, output: LogOutput) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(output);
        }
    }
}
impl Drop for LogWriter {
    fn drop(&mut self) {
        self.tx = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Copies console lines while somebody follows the console feed.
#[derive(Clone)]
pub struct ConsoleFeed {
    pub on: Arc<AtomicBool>,
    tx: mpsc::Sender<String>,
}
impl ConsoleFeed {
    pub fn new() -> (Self, mpsc::Receiver<String>) {
        let (tx, rx) = mpsc::channel();
        (Self { on: Default::default(), tx }, rx)
    }
}
#[derive(Default)]
pub struct Message(pub String);
impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        let _ = match field.name() {
            "message" => write!(self.0, "{value:?}"),
            name => write!(self.0, " {name}={value:?}"),
        };
    }
}
impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for ConsoleFeed {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        if self.on.load(Ordering::Relaxed) {
            let mut message = Message::default();
            event.record(&mut message);
            let _ = self.tx.send(message.0);
        }
    }
}

#[test]
fn the_writer_starts_files_per_round_and_the_feed_only_copies_when_followed() {
    use tracing_subscriber::layer::SubscriberExt;
    let dir = std::env::temp_dir().join(format!("sl-logs-{}-{}", std::process::id(), sl_netlib::time::utc_ticks()));
    let writer = LogWriter::new(dir.clone(), 7777);
    for output in ["1", "2"] {
        writer.write(LogOutput::Start(format!("Round {output}.txt")));
        writer.write(LogOutput::Line(format!("line {output}")));
    }
    writer.write(LogOutput::Metrics { name: "Round 1.json".into(), text: "{}".into() });
    drop(writer);
    for round in ["1", "2"] {
        let path = dir.join(format!("ServerLogs/7777/Round {round}.txt"));
        assert_eq!(std::fs::read_to_string(path).unwrap(), format!("line {round}\n"));
    }
    assert_eq!(std::fs::read_to_string(dir.join("Metrics/7777/Round 1.json")).unwrap(), "{}");
    std::fs::remove_dir_all(dir).unwrap();

    let (feed, rx) = ConsoleFeed::new();
    tracing::subscriber::with_default(tracing_subscriber::registry().with(feed.clone()), || {
        tracing::info!("dropped");
        feed.on.store(true, Ordering::Relaxed);
        tracing::info!("kept {}", 1);
    });
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), ["kept 1"]);
}
