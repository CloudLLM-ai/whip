//! A tiny HTTP/1.1 file server for download tests: no network, no Hub.
//!
//! Routes map a request path to a body. It honours `Range: bytes=N-`
//! (answering 206), can cut a body short to simulate a dropped connection,
//! can ignore ranges (answering 200 with the whole body), and records every
//! request so tests can assert that no credentials were sent.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

/// How one route answers.
#[derive(Clone)]
pub struct Route {
    pub status: u16,
    pub body: Vec<u8>,
    /// Send only this many bytes of the body, then close (the headers still
    /// announce the full length).
    pub cut_after: Option<usize>,
    /// Answer 200 with the whole body even when a range is asked for.
    pub ignore_range: bool,
}

impl Route {
    pub fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: 200,
            body: body.into(),
            cut_after: None,
            ignore_range: false,
        }
    }

    pub fn status(status: u16) -> Self {
        Self {
            status,
            body: Vec::new(),
            cut_after: None,
            ignore_range: false,
        }
    }
}

#[derive(Default)]
pub struct State {
    pub routes: HashMap<String, Route>,
    /// (path, headers lowercased) per request, in order.
    pub requests: Vec<(String, Vec<String>)>,
}

pub struct Server {
    pub url: String,
    pub state: Arc<Mutex<State>>,
}

impl Server {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("http://{}", listener.local_addr().expect("addr"));
        let state = Arc::new(Mutex::new(State::default()));
        let shared = state.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = shared.clone();
                thread::spawn(move || serve(stream, &shared));
            }
        });
        Self { url, state }
    }

    pub fn route(&self, path: &str, route: Route) {
        self.state
            .lock()
            .expect("lock")
            .routes
            .insert(path.to_owned(), route);
    }

    pub fn requests(&self) -> Vec<(String, Vec<String>)> {
        self.state.lock().expect("lock").requests.clone()
    }
}

fn serve(stream: TcpStream, state: &Mutex<State>) {
    let mut reader = BufReader::new(stream.try_clone().expect("clone"));
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let target = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let mut headers = Vec::new();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
            break;
        }
        headers.push(header.trim().to_ascii_lowercase());
    }
    let route = {
        let mut state = state.lock().expect("lock");
        state.requests.push((target.clone(), headers.clone()));
        state.routes.get(&target).cloned()
    };
    let mut out = stream;
    let Some(route) = route else {
        let _ = out
            .write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
        return;
    };
    let range_start = headers
        .iter()
        .find_map(|h| h.strip_prefix("range: bytes="))
        .and_then(|r| r.trim_end_matches('-').parse::<usize>().ok());
    let (status, body) = match range_start {
        Some(start) if !route.ignore_range && route.status == 200 && start <= route.body.len() => {
            (206, route.body[start..].to_vec())
        }
        _ => (route.status, route.body.clone()),
    };
    let reason = match status {
        200 => "OK",
        206 => "Partial Content",
        401 => "Unauthorized",
        _ => "Status",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    let _ = out.write_all(head.as_bytes());
    let send = route.cut_after.map_or(body.len(), |n| n.min(body.len()));
    let _ = out.write_all(&body[..send]);
    let _ = out.flush();
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
