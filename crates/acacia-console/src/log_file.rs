//! Log file persistence. Writes console output to a file in the project's
//! `.acacia-cache/` directory. Flushes immediately on Error/Assert entries
//! to ensure crash-relevant data is captured.

use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use crate::entry::{LogEntry, LogLevel};

/// Writes log entries to a persistent file.
pub struct LogFileWriter {
    writer: BufWriter<File>,
    path: PathBuf,
}

impl LogFileWriter {
    /// Open (or create) a log file at `dir/console.log`. Creates parent
    /// directories if they don't exist.
    pub fn open(dir: &Path) -> Result<Self, std::io::Error> {
        fs::create_dir_all(dir)?;
        let path = dir.join("console.log");
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(Self {
            writer: BufWriter::new(file),
            path,
        })
    }

    /// Write a single log entry to the file. Flushes immediately for
    /// Error and Assert levels.
    pub fn write_entry(&mut self, entry: &LogEntry) -> Result<(), std::io::Error> {
        let level_tag = match entry.level {
            LogLevel::Verbose => "VERBOSE",
            LogLevel::Log => "LOG",
            LogLevel::Warning => "WARN",
            LogLevel::Error => "ERROR",
            LogLevel::Assert => "ASSERT",
        };

        writeln!(
            self.writer,
            "[{level_tag}] [F:{}] [{}ms] [{}] {}",
            entry.frame_number, entry.timestamp_ms as u64, entry.category, entry.message
        )?;

        if let Some(trace) = &entry.stack_trace {
            if !trace.is_empty() {
                for line in trace.lines() {
                    writeln!(self.writer, "  {line}")?;
                }
            }
        }

        // Flush immediately for error-level entries to survive crashes.
        if matches!(entry.level, LogLevel::Error | LogLevel::Assert) {
            self.writer.flush()?;
        }

        Ok(())
    }

    /// Write multiple entries at once.
    pub fn write_entries(&mut self, entries: &[LogEntry]) -> Result<(), std::io::Error> {
        let mut needs_flush = false;
        for entry in entries {
            self.write_entry(entry)?;
            if matches!(entry.level, LogLevel::Error | LogLevel::Assert) {
                needs_flush = true;
            }
        }
        if !needs_flush {
            self.writer.flush()?;
        }
        Ok(())
    }

    /// Flush any buffered data to disk.
    pub fn flush(&mut self) -> Result<(), std::io::Error> {
        self.writer.flush()
    }

    /// Get the path of the log file.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::LogSource;

    fn make_entry(level: LogLevel, msg: &str) -> LogEntry {
        LogEntry {
            id: 0,
            timestamp_ms: 1000.0,
            frame_number: 42,
            level,
            category: "Test".into(),
            message: msg.into(),
            source: LogSource::Engine,
            stack_trace: None,
            context_entity: None,
        }
    }

    #[test]
    fn write_and_read_back() {
        let dir = std::env::temp_dir().join("acacia_log_test");
        let _ = fs::remove_dir_all(&dir);

        let mut writer = LogFileWriter::open(&dir).unwrap();
        writer
            .write_entry(&make_entry(LogLevel::Log, "hello"))
            .unwrap();
        writer
            .write_entry(&make_entry(LogLevel::Error, "bad thing"))
            .unwrap();
        writer.flush().unwrap();

        let content = fs::read_to_string(writer.path()).unwrap();
        assert!(content.contains("[LOG]"));
        assert!(content.contains("hello"));
        assert!(content.contains("[ERROR]"));
        assert!(content.contains("bad thing"));
        assert!(content.contains("[F:42]"));

        let _ = fs::remove_dir_all(&dir);
    }
}
