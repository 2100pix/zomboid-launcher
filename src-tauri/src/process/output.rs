use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use super::models::{GameLogPayload, LogStream};

pub type LogSink = Arc<dyn Fn(GameLogPayload) + Send + Sync + 'static>;

/// Writes one game session's captured output to `logs/game.log`.
///
/// A fresh file is created (truncating any previous session) for every
/// launch. Writes are serialized behind a mutex and flushed after every
/// line. Write failures are reported to stderr but never propagated, so a
/// disk problem cannot crash or block the game process.
pub struct GameLogWriter {
    file: Mutex<BufWriter<File>>,
}

impl GameLogWriter {
    pub fn create(path: &Path) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let file = File::create(path)?;
        Ok(Self {
            file: Mutex::new(BufWriter::new(file)),
        })
    }

    pub fn write_entry(&self, stream: LogStream, message: &str) {
        let mut lines = message.lines();
        // Preserve a (rare) empty message as one prefixed blank line.
        let first = lines.next().unwrap_or("");
        self.write_line(stream, first);
        for line in lines {
            self.write_line(stream, line);
        }
    }

    pub fn write_system(&self, message: &str) {
        self.write_entry(LogStream::System, message);
    }

    fn write_line(&self, stream: LogStream, line: &str) {
        let result = match self.file.lock() {
            Ok(mut file) => file
                .write_all(format!("[{}] {}\n", stream.as_str(), line).as_bytes())
                .and_then(|()| file.flush()),
            Err(poisoned) => {
                // Recover the writer rather than losing the session log.
                let mut file = poisoned.into_inner();
                file.write_all(format!("[{}] {}\n", stream.as_str(), line).as_bytes())
                    .and_then(|()| file.flush())
            }
        };
        if let Err(error) = result {
            eprintln!("Failed to write to game log file: {error}");
        }
    }
}

/// Read one piped stream on its own thread, forwarding each line to `sink`.
///
/// Bytes are decoded lossily, so invalid UTF-8 yields replacement characters
/// instead of crashing the reader. A trailing partial line at EOF (no final
/// newline) is still forwarded.
pub fn spawn_reader<R>(
    reader: R,
    stream: LogStream,
    session_id: u64,
    sink: LogSink,
) -> JoinHandle<()>
where
    R: Read + Send + 'static,
{
    std::thread::spawn(move || {
        let mut buffered = BufReader::new(reader);
        loop {
            let mut raw: Vec<u8> = Vec::new();
            match buffered.read_until(b'\n', &mut raw) {
                Ok(0) => break,
                Ok(_) => {
                    if raw.ends_with(&[b'\n']) {
                        raw.pop();
                        if raw.ends_with(&[b'\r']) {
                            raw.pop();
                        }
                    }
                    let message = String::from_utf8_lossy(&raw).into_owned();
                    sink(GameLogPayload {
                        stream,
                        message,
                        session_id,
                    });
                }
                Err(_) => break,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::mpsc;

    fn collect(reader: Vec<u8>, stream: LogStream) -> Vec<GameLogPayload> {
        let (tx, rx) = mpsc::channel();
        let sink: LogSink = Arc::new(move |payload| {
            let _ = tx.send(payload);
        });
        let handle = spawn_reader(Cursor::new(reader), stream, 42, sink);
        let _ = handle.join();
        let mut payloads = Vec::new();
        while let Ok(payload) = rx.try_recv() {
            payloads.push(payload);
        }
        payloads
    }

    #[test]
    fn multiline_and_partial_lines_are_forwarded() {
        let payloads = collect(b"line one\nline two\r\npartial-tail".to_vec(), LogStream::Stdout);
        let messages: Vec<&str> = payloads.iter().map(|p| p.message.as_str()).collect();
        assert_eq!(messages, vec!["line one", "line two", "partial-tail"]);
        assert!(payloads.iter().all(|p| p.stream == LogStream::Stdout));
        assert!(payloads.iter().all(|p| p.session_id == 42));
    }

    #[test]
    fn invalid_utf8_does_not_crash_reader() {
        let payloads = collect(vec![0xff, 0xfe, b'\n', b'a', 0x80], LogStream::Stderr);
        assert_eq!(payloads.len(), 2);
        assert!(payloads[0].message.contains('\u{fffd}'));
        assert!(payloads[1].message.contains('\u{fffd}'));
    }

    #[test]
    fn blank_lines_are_preserved() {
        let payloads = collect(b"a\n\nb\n".to_vec(), LogStream::Stdout);
        let messages: Vec<&str> = payloads.iter().map(|p| p.message.as_str()).collect();
        assert_eq!(messages, vec!["a", "", "b"]);
    }

    #[test]
    fn concurrent_stdout_and_stderr_readers_both_deliver() {
        let (tx, rx) = mpsc::channel::<GameLogPayload>();
        let make_sink = |tx: mpsc::Sender<GameLogPayload>| -> LogSink {
            Arc::new(move |payload| {
                let _ = tx.send(payload);
            })
        };
        let out_handle = spawn_reader(
            Cursor::new(b"out1\nout2\n".to_vec()),
            LogStream::Stdout,
            7,
            make_sink(tx.clone()),
        );
        let err_handle = spawn_reader(
            Cursor::new(b"err1\n".to_vec()),
            LogStream::Stderr,
            7,
            make_sink(tx),
        );
        let _ = out_handle.join();
        let _ = err_handle.join();
        let mut received = Vec::new();
        while let Ok(payload) = rx.try_recv() {
            received.push((payload.stream.as_str(), payload.message));
        }
        received.sort();
        assert_eq!(
            received,
            vec![
                ("STDERR", "err1".to_string()),
                ("STDOUT", "out1".to_string()),
                ("STDOUT", "out2".to_string()),
            ]
        );
    }

    #[test]
    fn log_writer_creates_prefixed_lines_and_truncates_each_session() {
        let dir = std::env::temp_dir().join(format!(
            "zomboid-launcher-log-test-{}",
            std::process::id()
        ));
        let path = dir.join("logs").join("game.log");
        let writer = GameLogWriter::create(&path).expect("create writer");
        writer.write_entry(LogStream::Stdout, "hello stdout");
        writer.write_entry(LogStream::Stderr, "hello stderr");
        writer.write_system("session started");
        let content = std::fs::read_to_string(&path).expect("read log");
        assert!(content.contains("[STDOUT] hello stdout\n"));
        assert!(content.contains("[STDERR] hello stderr\n"));
        assert!(content.contains("[SYSTEM] session started\n"));
        drop(writer);
        // A fresh writer truncates the previous session's file.
        let writer = GameLogWriter::create(&path).expect("recreate writer");
        writer.write_system("new session");
        drop(writer);
        let content = std::fs::read_to_string(&path).expect("read log again");
        assert!(!content.contains("hello stdout"));
        assert!(content.contains("[SYSTEM] new session\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
