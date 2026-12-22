// The loopback server the WPT runners load tests from (`wpt_reftest.rs`,
// `wpt_testharness.rs`).

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::{Component, Path, PathBuf},
    thread,
};

/// URL path → body.
pub type Overrides = &'static [(&'static str, &'static str)];

/// Serve `root` on 127.0.0.1 (a free port) from a background thread;
/// returns the base URL. GET only, one thread per connection, the WPT
/// server's MIME types for what tests load. No `.sub.` substitution or
/// `.headers` files — tests that need them fail here.
/// `overrides` answer their URL path in place of the file.
pub fn serve(root: PathBuf, overrides: Overrides) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let root = root.clone();
            thread::spawn(move || {
                let _ = respond(&root, overrides, stream);
            });
        }
    });
    base
}

fn respond(root: &Path, overrides: Overrides, mut stream: TcpStream) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" || line == "\n" {
            break;
        }
    }
    let target = request_line.split_whitespace().nth(1).unwrap_or("/");
    let path = percent_decode(without_suffix(target));
    if let Some((_, body)) = overrides.iter().find(|(at, _)| *at == path) {
        return send(
            &mut stream,
            "200 OK",
            mime(Path::new(&path)),
            body.as_bytes(),
        );
    }
    let file = safe_join(root, &path);
    let (status, content_type, body) = match file.and_then(|f| fs::read(&f).ok().map(|b| (f, b))) {
        Some((file, body)) => ("200 OK", mime(&file), body),
        None => ("404 Not Found", "text/plain", b"not found".to_vec()),
    };
    send(&mut stream, status, content_type, &body)
}

fn send(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)
}

/// `root` + a URL path, refusing anything that climbs out.
fn safe_join(root: &Path, url_path: &str) -> Option<PathBuf> {
    let rel = Path::new(url_path.trim_start_matches('/'));
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    let full = root.join(rel);
    full.is_file().then_some(full)
}

pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = s.get(i + 1..i + 3)
            && let Ok(b) = u8::from_str_radix(hex, 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn mime(file: &Path) -> &'static str {
    let ext = file
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "xht" | "xhtml" => "application/xhtml+xml",
        "css" => "text/css",
        "js" => "text/javascript",
        "png" => "image/png",
        "gif" => "image/gif",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

pub fn without_suffix(path: &str) -> &str {
    path.find(['?', '#']).map_or(path, |i| &path[..i])
}
