//! Minimal HTTP/1.1 server for tests: serves one canned response per request, in order, so the
//! limit fetchers can be exercised without hitting real endpoints.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// Binds a loopback server that replies with `responses` in order, returning its base URL.
pub(crate) fn spawn(responses: Vec<(u16, String)>) -> String {
    spawn_with_capture(responses).0
}

/// Same as `spawn`, also returning the raw text of every request in order.
pub(crate) fn spawn_capturing(responses: Vec<(u16, String)>) -> (String, Arc<Mutex<Vec<String>>>) {
    spawn_with_capture(responses)
}

fn spawn_with_capture(responses: Vec<(u16, String)>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
    let address = listener
        .local_addr()
        .expect("test server address")
        .to_string();
    let captured = Arc::new(Mutex::new(Vec::new()));
    let requests = Arc::clone(&captured);

    thread::spawn(move || {
        for (status, body) in responses {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let request = read_request(&mut stream);
            if let Ok(mut guard) = requests.lock() {
                guard.push(request);
            }
            let _ = stream.write_all(&response(status, &body));
            let _ = stream.flush();
        }
    });

    (format!("http://{address}"), captured)
}

fn read_request(stream: &mut std::net::TcpStream) -> String {
    let mut data = Vec::new();
    let mut buffer = [0u8; 4096];
    let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));

    loop {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                data.extend_from_slice(&buffer[..read]);
                if request_complete(&data) {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    String::from_utf8_lossy(&data).into_owned()
}

fn request_complete(data: &[u8]) -> bool {
    let Some(header_end) = data.windows(4).position(|window| window == b"\r\n\r\n") else {
        return false;
    };
    let headers = String::from_utf8_lossy(&data[..header_end]);
    let body_start = header_end + 4;
    let content_length = headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);

    data.len() >= body_start + content_length
}

fn response(status: u16, body: &str) -> Vec<u8> {
    let reason = if status == 200 { "OK" } else { "Error" };
    format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}
