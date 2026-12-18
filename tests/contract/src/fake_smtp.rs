//! A small SMTP server for tests: it accepts (or refuses) any recipient and keeps every line it was
//! sent, so a test can read what reached the mail server (`TEST-MAIL-*`, `TEST-MAILQ-*`).

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;

/// A one-connection-at-a-time SMTP server that accepts any message and keeps what it was sent, so
/// a test can check what reached it. Returns the port and the received lines.
pub fn fake_smtp(accept: bool) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let mut out = stream.try_clone().unwrap();
            let mut input = BufReader::new(stream);
            let _ = out.write_all(b"220 fake ESMTP\r\n");
            let mut in_data = false;
            let mut line = String::new();
            loop {
                line.clear();
                if input.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                let text = line.trim_end().to_owned();
                log.lock().unwrap().push(text.clone());
                if in_data {
                    if text == "." {
                        in_data = false;
                        let _ = out.write_all(b"250 queued\r\n");
                    }
                    continue;
                }
                let upper = text.to_ascii_uppercase();
                let reply: &[u8] = if upper.starts_with("EHLO") || upper.starts_with("HELO") {
                    b"250 fake\r\n"
                } else if upper.starts_with("MAIL FROM") {
                    b"250 ok\r\n"
                } else if upper.starts_with("RCPT TO") {
                    if accept {
                        b"250 ok\r\n"
                    } else {
                        b"550 no such user\r\n"
                    }
                } else if upper == "DATA" {
                    in_data = true;
                    b"354 go ahead\r\n"
                } else if upper == "QUIT" {
                    let _ = out.write_all(b"221 bye\r\n");
                    break;
                } else {
                    b"250 ok\r\n"
                };
                let _ = out.write_all(reply);
            }
        }
    });
    (port, seen)
}

/// The text of every message the server accepted, decoded from its transfer encoding, oldest
/// first. Headers are dropped.
pub fn received_messages(seen: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    let lines = seen.lock().unwrap().clone();
    let mut messages = Vec::new();
    let mut current: Option<Vec<String>> = None;
    for line in lines {
        match current.as_mut() {
            None => {
                if line.eq_ignore_ascii_case("DATA") {
                    current = Some(Vec::new());
                }
            }
            Some(buf) => {
                if line == "." {
                    messages.push(decode(buf));
                    current = None;
                } else {
                    buf.push(line);
                }
            }
        }
    }
    messages
}

fn decode(lines: &[String]) -> String {
    let split = lines.iter().position(|l| l.is_empty()).unwrap_or(0);
    let headers = lines[..split].join("\n").to_ascii_lowercase();
    let body: Vec<&str> = lines[(split + 1).min(lines.len())..]
        .iter()
        .map(String::as_str)
        .collect();
    if headers.contains("content-transfer-encoding: base64") {
        let bytes = B64.decode(body.concat()).unwrap_or_default();
        return String::from_utf8_lossy(&bytes).into_owned();
    }
    if headers.contains("content-transfer-encoding: quoted-printable") {
        let mut out = Vec::new();
        for line in &body {
            let bytes = line.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b'=' && i + 3 <= bytes.len() {
                    if let Some(v) = line
                        .get(i + 1..i + 3)
                        .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                    {
                        out.push(v);
                        i += 3;
                        continue;
                    }
                }
                if bytes[i] == b'=' && i + 1 == bytes.len() {
                    // A soft line break joins this line to the next.
                    i += 1;
                    continue;
                }
                out.push(bytes[i]);
                i += 1;
            }
            if !line.ends_with('=') {
                out.push(b'\n');
            }
        }
        return String::from_utf8_lossy(&out).into_owned();
    }
    body.join("\n")
}

/// The first run of six digits in `text`, which is where the code sits in a verification mail.
pub fn six_digit_code(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 6 <= bytes.len() {
        let window = &bytes[i..i + 6];
        let before_ok = i == 0 || !bytes[i - 1].is_ascii_digit();
        let after_ok = i + 6 == bytes.len() || !bytes[i + 6].is_ascii_digit();
        if before_ok && after_ok && window.iter().all(u8::is_ascii_digit) {
            return Some(String::from_utf8_lossy(window).into_owned());
        }
        i += 1;
    }
    None
}
