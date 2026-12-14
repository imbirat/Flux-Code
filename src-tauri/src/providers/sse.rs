use crate::error::AppResult;

#[derive(Debug, Clone, Default)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

/// Incremental SSE parser. Feed arbitrary byte chunks; complete events are returned.
#[derive(Default)]
pub struct SseDecoder {
    buffer: Vec<u8>,
}

impl SseDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        self.buffer.extend_from_slice(bytes);
        let mut events = Vec::new();
        loop {
            let (end, sep_len) = match find_separator(&self.buffer) {
                Some(found) => found,
                None => break,
            };
            let raw = self.buffer[..end].to_vec();
            self.buffer.drain(..end + sep_len);
            if let Ok(text) = String::from_utf8(raw) {
                if let Some(event) = parse_event(&text) {
                    events.push(event);
                }
            }
        }
        events
    }

    pub fn finish(&mut self) -> Vec<SseEvent> {
        if self.buffer.is_empty() {
            return Vec::new();
        }
        let raw = std::mem::take(&mut self.buffer);
        match String::from_utf8(raw) {
            Ok(text) => parse_event(&text).into_iter().collect(),
            Err(_) => Vec::new(),
        }
    }
}

fn find_separator(buffer: &[u8]) -> Option<(usize, usize)> {
    if let Some(pos) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
        return Some((pos, 4));
    }
    buffer.windows(2).position(|w| w == b"\n\n").map(|p| (p, 2))
}

fn parse_event(text: &str) -> Option<SseEvent> {
    if text.trim().is_empty() {
        return None;
    }
    let mut event = None;
    let mut data: Vec<&str> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.starts_with(':') {
            continue;
        }
        if let Some(value) = line.strip_prefix("event:") {
            event = Some(value.trim().to_string());
        } else if let Some(value) = line.strip_prefix("data:") {
            data.push(value.strip_prefix(' ').unwrap_or(value));
        }
    }
    if event.is_none() && data.is_empty() {
        return None;
    }
    Some(SseEvent {
        event,
        data: data.join("\n"),
    })
}

pub async fn read_sse(
    response: reqwest::Response,
    cancel: &tokio_util::sync::CancellationToken,
    mut on_event: impl FnMut(SseEvent) -> AppResult<()>,
) -> AppResult<()> {
    use futures_util::StreamExt;
    let mut decoder = SseDecoder::new();
    let mut stream = response.bytes_stream();
    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                return Err(crate::error::AppError::cancelled());
            }
            next = stream.next() => {
                match next {
                    Some(Ok(bytes)) => {
                        for event in decoder.feed(&bytes) {
                            on_event(event)?;
                        }
                    }
                    Some(Err(err)) => return Err(crate::error::AppError::net(err)),
                    None => break,
                }
            }
        }
    }
    for event in decoder.finish() {
        on_event(event)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multiline_events_across_chunks() {
        let mut decoder = SseDecoder::new();
        let mut events = decoder.feed(b"event: ping\r\ndata: {\"a\":");
        assert!(events.is_empty());
        events.extend(decoder.feed(b"1}\r\n\r\ndata: [DONE]\n\n"));
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event.as_deref(), Some("ping"));
        assert_eq!(events[0].data, "{\"a\":1}");
        assert_eq!(events[1].data, "[DONE]");
    }

    #[test]
    fn combines_multiple_data_lines() {
        let mut decoder = SseDecoder::new();
        let events = decoder.feed(b"data: line one\ndata: line two\n\n");
        assert_eq!(events[0].data, "line one\nline two");
    }
}
