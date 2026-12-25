//! The `data:` payloads of a `text/event-stream` answer, as its bytes come.

#[derive(Default)]
pub(super) struct SseEvents {
    pending: Vec<u8>,
    data: String,
}

impl SseEvents {
    /// Take `bytes` and return the events they complete.
    pub(super) fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.pending.extend_from_slice(bytes);
        let mut events = Vec::new();
        while let Some(end) = self.pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                if !self.data.is_empty() {
                    events.push(std::mem::take(&mut self.data));
                }
            } else if let Some(data) = line.strip_prefix("data:") {
                if !self.data.is_empty() {
                    self.data.push('\n');
                }
                self.data.push_str(data.strip_prefix(' ').unwrap_or(data));
            }
        }
        events
    }

    /// Bytes held for an event that is not complete yet.
    pub(super) fn held(&self) -> usize {
        self.pending.len() + self.data.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_read_across_chunks_and_line_endings() {
        let mut events = SseEvents::default();
        assert!(events.push(b": hello\nevent: message\nda").is_empty());
        assert_eq!(events.push(b"ta: {\"a\":1}\r\n\r\n"), ["{\"a\":1}"]);
        assert_eq!(
            events.push(b"data: x\ndata: y\n\ndata:z\n\n"),
            ["x\ny", "z"]
        );
        assert_eq!(events.held(), 0);
    }
}
