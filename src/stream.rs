//! Shared streaming transport for the AI helper.
//!
//! The site builder and the chat window both ask a model for text. This
//! module owns the network part: it sends one chat request, reads the
//! server's reply line by line as it arrives, and reports each piece to the
//! window over a channel. That is what lets the person watch a slow local
//! model think and type instead of staring at a frozen spinner.
//!
//! Ollama streams one JSON object per line (`message.thinking` and
//! `message.content`); an OpenAI-compatible API streams server-sent events
//! (`data: {...}`). Both are handled, plus the whole-reply JSON some servers
//! send when they ignore `stream`.

use std::io::{BufRead, BufReader};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// One piece of a model's answer, in the order it arrived.
#[derive(Clone, Debug, PartialEq)]
pub enum StreamEvent {
    /// The server accepted the request; the model may still be loading.
    Connected,
    /// Reasoning text some models write before the answer.
    Think(String),
    /// The visible answer.
    Text(String),
    /// The reply finished normally.
    Done,
    /// The reply stopped, with a plain-English explanation.
    Error(String),
}

/// The parsed part of one streamed line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Piece {
    pub think: String,
    pub text: String,
    pub done: bool,
}

/// Everything one request needs. The caller keeps the UI state; this module
/// only speaks to the server.
pub struct StreamRequest {
    /// 1 = Ollama `/api/chat`, 2 = OpenAI-compatible `/chat/completions`.
    pub provider: u8,
    pub base: String,
    pub model: String,
    pub key: String,
    pub messages: Vec<serde_json::Value>,
    /// Ask Ollama to include its reasoning (models without thinking skip it).
    pub think: bool,
    /// How long the server may stay silent during the request. This is not
    /// a limit on the whole reply: a slow pre-fill or a long answer may take
    /// much longer as long as bytes keep arriving.
    pub timeout: Duration,
}

/// Start one request on a background thread and return the events.
pub fn start(req: StreamRequest) -> Receiver<StreamEvent> {
    let (tx, rx) = channel();
    std::thread::spawn(move || run(req, tx));
    rx
}

fn run(req: StreamRequest, tx: Sender<StreamEvent>) {
    let mut think = req.think && req.provider == 1;
    loop {
        match attempt(&req, think, &tx) {
            Attempt::ThinkUnsupported => {
                // An older or non-thinking model refused the `think` field;
                // ask again without it rather than failing the whole request.
                think = false;
                continue;
            }
            Attempt::Finished => return,
        }
    }
}

enum Attempt {
    Finished,
    ThinkUnsupported,
}

fn attempt(req: &StreamRequest, think: bool, tx: &Sender<StreamEvent>) -> Attempt {
    let base = req.base.trim_end_matches('/');
    let url = if req.provider == 2 {
        format!("{base}/chat/completions")
    } else {
        format!("{base}/api/chat")
    };

    // No overall timeout: a 32k pre-fill on a busy local box can take many
    // minutes, and a long answer can take longer still. The read timeout is
    // the silence allowed between pieces. `ureq` only offers the whole-request
    // timeout on the request itself, so the per-read limit lives on the agent.
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(req.timeout)
        .build();

    let body = if req.provider == 2 {
        serde_json::json!({
            "model": req.model,
            "temperature": 0.7,
            "stream": true,
            "messages": req.messages,
        })
    } else {
        serde_json::json!({
            "model": req.model,
            "stream": true,
            "think": think,
            "keep_alive": "30m",
            "messages": req.messages,
        })
    };

    let mut request = agent.post(&url).set("Content-Type", "application/json");
    if req.provider == 2 && !req.key.trim().is_empty() {
        request = request.set("Authorization", &format!("Bearer {}", req.key.trim()));
    }

    let resp = match request.send_json(body) {
        Ok(resp) => resp,
        Err(ureq::Error::Status(code, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            if req.provider == 1 && think && code == 400 && body.to_lowercase().contains("think") {
                return Attempt::ThinkUnsupported;
            }
            let _ = tx.send(StreamEvent::Error(server_error(code, &body, req)));
            return Attempt::Finished;
        }
        Err(err) => {
            let _ = tx.send(StreamEvent::Error(reach_error(&err, req)));
            return Attempt::Finished;
        }
    };

    let _ = tx.send(StreamEvent::Connected);

    let mut got_text = false;
    let reader = BufReader::new(resp.into_reader());
    for line in reader.lines() {
        let line = match line {
            Ok(line) => line,
            Err(err) => {
                let _ = tx.send(StreamEvent::Error(silence_error(&err, req, got_text)));
                return Attempt::Finished;
            }
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // Server-sent event comments and keep-alives.
        if req.provider == 2 && (line.starts_with(':') || line.starts_with("event:")) {
            continue;
        }

        let piece = if req.provider == 2 {
            let data = line.strip_prefix("data:").map(str::trim).unwrap_or(line);
            if data == "[DONE]" {
                break;
            }
            match parse_openai_line(data) {
                Ok(piece) => piece,
                Err(message) => {
                    let _ = tx.send(StreamEvent::Error(message));
                    return Attempt::Finished;
                }
            }
        } else {
            match parse_ollama_line(line) {
                Ok(piece) => piece,
                Err(message) => {
                    let _ = tx.send(StreamEvent::Error(message));
                    return Attempt::Finished;
                }
            }
        };

        if !piece.think.is_empty() {
            got_text = true;
            let _ = tx.send(StreamEvent::Think(piece.think));
        }
        if !piece.text.is_empty() {
            got_text = true;
            let _ = tx.send(StreamEvent::Text(piece.text));
        }
        if piece.done {
            break;
        }
    }

    if !got_text {
        let _ = tx.send(StreamEvent::Error(format!(
            "The server accepted the request but sent no text. If the model is still loading, try again; if this repeats, check that `{}` is pulled.",
            req.model
        )));
    } else {
        let _ = tx.send(StreamEvent::Done);
    }
    Attempt::Finished
}

/// Read one Ollama NDJSON line. `Err` carries a server-reported problem.
pub fn parse_ollama_line(line: &str) -> Result<Piece, String> {
    let value: serde_json::Value = serde_json::from_str(line)
        .map_err(|e| format!("The server sent a line that was not readable ({e})."))?;
    if let Some(error) = value.get("error").and_then(|e| e.as_str()) {
        return Err(error.to_string());
    }
    let mut piece = Piece::default();
    if let Some(message) = value.get("message") {
        piece.think = message
            .get("thinking")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string();
        piece.text = message
            .get("content")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string();
    }
    if piece.text.is_empty() {
        // `/api/generate` style replies carry a bare `response`.
        piece.text = value
            .get("response")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string();
    }
    piece.done = value.get("done").and_then(|d| d.as_bool()).unwrap_or(false);
    Ok(piece)
}

/// Read one OpenAI-compatible line (the part after `data:`), or a whole
/// non-streaming JSON reply.
pub fn parse_openai_line(line: &str) -> Result<Piece, String> {
    let line = line.trim();
    if line == "[DONE]" {
        let mut piece = Piece::default();
        piece.done = true;
        return Ok(piece);
    }
    let value: serde_json::Value = serde_json::from_str(line)
        .map_err(|e| format!("The server sent a line that was not readable ({e})."))?;
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("the server reported an error");
        return Err(message.to_string());
    }
    let mut piece = Piece::default();
    if let Some(choice) = value.get("choices").and_then(|c| c.get(0)) {
        if let Some(delta) = choice.get("delta") {
            piece.think = text_of(delta, &["reasoning_content", "reasoning", "thinking"]);
            piece.text = text_of(delta, &["content"]);
        } else if let Some(message) = choice.get("message") {
            piece.think = text_of(message, &["reasoning_content", "reasoning", "thinking"]);
            piece.text = text_of(message, &["content"]);
        }
        piece.done = choice
            .get("finish_reason")
            .map(|f| !f.is_null())
            .unwrap_or(false);
    }
    Ok(piece)
}

fn text_of(value: &serde_json::Value, keys: &[&str]) -> String {
    for key in keys {
        if let Some(text) = value.get(*key).and_then(|v| v.as_str()) {
            if !text.is_empty() {
                return text.to_string();
            }
        }
    }
    String::new()
}

/// Minutes or hours, for the wait read-outs. Kept in plain words.
pub fn wait_words(secs: u64) -> String {
    if secs >= 3600 && secs % 3600 == 0 {
        let hours = secs / 3600;
        format!("{hours} hour{}", if hours == 1 { "" } else { "s" })
    } else {
        let minutes = (secs + 59) / 60;
        format!("{minutes} minute{}", if minutes == 1 { "" } else { "s" })
    }
}

fn server_error(code: u16, body: &str, req: &StreamRequest) -> String {
    let trimmed = body.trim();
    let detail = if trimmed.chars().count() > 320 {
        let cut: String = trimmed.chars().take(320).collect();
        format!("{cut}…")
    } else {
        trimmed.to_string()
    };
    let text = detail.to_lowercase();
    if req.provider == 1 && (text.contains("not found") || text.contains("pull")) {
        return format!(
            "`{}` is not on the server. Pull it first with `ollama pull {}` (HTTP {code}).",
            req.model, req.model
        );
    }
    if detail.is_empty() {
        format!("The server refused the request (HTTP {code}).")
    } else {
        format!("The server refused the request (HTTP {code}): {detail}")
    }
}

fn reach_error(err: &ureq::Error, req: &StreamRequest) -> String {
    let base = req.base.trim_end_matches('/');
    match err {
        ureq::Error::Status(code, _) => {
            format!("The server at {base} answered with HTTP {code}.")
        }
        ureq::Error::Transport(transport) => {
            let detail = transport.to_string();
            let lower = detail.to_lowercase();
            let slow = lower.contains("timed out")
                || lower.contains("timeout")
                || lower.contains("10060")
                || lower.contains("10061");
            if slow {
                format!(
                    "Could not reach {base} ({detail}). The server may be off, asleep, or on a network this computer cannot see. Check the address, then try again."
                )
            } else {
                format!(
                    "Could not reach {base} ({detail}). Check that the server is running and the address is right."
                )
            }
        }
    }
}

fn silence_error(err: &std::io::Error, req: &StreamRequest, got_text: bool) -> String {
    let partial = if got_text {
        " The text already received is kept."
    } else {
        ""
    };
    format!(
        "The server stopped sending for {} ({}). It may still be working, or the connection dropped.{partial}",
        wait_words(req.timeout.as_secs()),
        err
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ollama_streams_thinking_then_content() {
        let first = parse_ollama_line(
            r#"{"model":"qwen3","message":{"role":"assistant","content":"","thinking":"Let me plan."},"done":false}"#,
        )
        .unwrap();
        assert_eq!(first.think, "Let me plan.");
        assert_eq!(first.text, "");
        assert!(!first.done);

        let second = parse_ollama_line(
            r#"{"model":"qwen3","message":{"role":"assistant","content":"<h1>Hi</h1>"},"done":false}"#,
        )
        .unwrap();
        assert_eq!(second.text, "<h1>Hi</h1>");

        let last = parse_ollama_line(r#"{"done":true,"done_reason":"stop"}"#).unwrap();
        assert!(last.done);
    }

    #[test]
    fn ollama_error_is_surfaced() {
        let err =
            parse_ollama_line(r#"{"error":"model \"nope\" not found, try pulling it first"}"#)
                .unwrap_err();
        assert!(err.contains("not found"));
    }

    #[test]
    fn openai_streams_content_and_reasoning() {
        let content = parse_openai_line(
            r#"{"choices":[{"delta":{"content":"Hello"},"finish_reason":null}]}"#,
        )
        .unwrap();
        assert_eq!(content.text, "Hello");
        assert!(!content.done);

        let reasoning = parse_openai_line(
            r#"{"choices":[{"delta":{"reasoning_content":"Think."},"finish_reason":null}]}"#,
        )
        .unwrap();
        assert_eq!(reasoning.think, "Think.");

        let done = parse_openai_line("[DONE]").unwrap();
        assert!(done.done);
    }

    #[test]
    fn openai_non_streaming_reply_still_parses() {
        let piece = parse_openai_line(
            r#"{"choices":[{"message":{"content":"Finished","reasoning":"Why"},"finish_reason":"stop"}]}"#,
        )
        .unwrap();
        assert_eq!(piece.text, "Finished");
        assert_eq!(piece.think, "Why");
        assert!(piece.done);
    }

    #[test]
    fn streams_from_a_local_ollama_style_server() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let addr = listener.local_addr().expect("address");
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("connection");
            let mut request = [0u8; 4096];
            let _ = socket.read(&mut request);
            let body = concat!(
                "{\"message\":{\"role\":\"assistant\",\"content\":\"\",\"thinking\":\"Plan. \"},\"done\":false}\n",
                "{\"message\":{\"role\":\"assistant\",\"content\":\"<h1>Hi</h1>\"},\"done\":false}\n",
                "{\"done\":true}\n"
            );
            // Chunked, the way Ollama streams a long answer.
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
                body.len()
            );
            socket.write_all(response.as_bytes()).expect("reply");
            // Closing a socket with unread request bytes makes Windows send a
            // reset, which can throw away the reply the client has not read
            // yet. Finish politely, then drain whatever is left.
            let _ = socket.shutdown(std::net::Shutdown::Write);
            let mut rest = [0u8; 512];
            while let Ok(read) = socket.read(&mut rest) {
                if read == 0 {
                    break;
                }
            }
        });

        let rx = start(StreamRequest {
            provider: 1,
            base: format!("http://{addr}"),
            model: "test".into(),
            key: String::new(),
            messages: vec![serde_json::json!({ "role": "user", "content": "hi" })],
            think: false,
            timeout: Duration::from_secs(5),
        });

        let mut events = Vec::new();
        while let Ok(event) = rx.recv_timeout(Duration::from_secs(5)) {
            let last = matches!(event, StreamEvent::Done | StreamEvent::Error(_));
            events.push(event);
            if last {
                break;
            }
        }
        server.join().expect("server thread");

        assert!(
            events.contains(&StreamEvent::Connected),
            "connected first; events were {events:?}"
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(event, StreamEvent::Think(text) if text == "Plan. ")),
            "thinking arrived"
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(event, StreamEvent::Text(text) if text == "<h1>Hi</h1>")),
            "answer arrived"
        );
        assert_eq!(events.last(), Some(&StreamEvent::Done));
    }

    #[test]
    fn waits_read_as_minutes_or_hours() {
        assert_eq!(wait_words(300), "5 minutes");
        assert_eq!(wait_words(1800), "30 minutes");
        assert_eq!(wait_words(3600), "1 hour");
        assert_eq!(wait_words(7200), "2 hours");
        assert_eq!(wait_words(14400), "4 hours");
    }
}
