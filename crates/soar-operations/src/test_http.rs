use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    thread,
};

/// A synthetic ELF header, downloaded and linked but never executed.
pub(crate) const PROGRAM: &str = "\x7fELF\0\0\0\0\0\0\0\0";

/// Serves `body` over HTTP at every path.
pub(crate) fn serve(body: Vec<u8>) -> u16 {
    serve_with_head(body, true)
}

pub(crate) fn serve_with_head(body: Vec<u8>, allow_head: bool) -> u16 {
    serve_response(allow_head, |_| body)
}

pub(crate) fn serve_response(allow_head: bool, response: impl FnOnce(u16) -> Vec<u8>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let body = response(port);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let body = body.clone();
            thread::spawn(move || {
                let mut stream = stream;
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                reader.read_line(&mut request).ok();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                        break;
                    }
                }
                if !allow_head && request.starts_with("HEAD") {
                    stream.write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").ok();
                    return;
                }
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).ok();
                if !request.starts_with("HEAD") {
                    stream.write_all(&body).ok();
                }
            });
        }
    });
    port
}
