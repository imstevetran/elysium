//! `server`: answer HTTP requests (decision 34). A handler is a plain
//! function from a request record to a reply, so it's tested with specs
//! like any other; `server.listen` runs it for each request that comes.
//!
//! The rules are the same on every target (Node's `http` and Dart's
//! `HttpServer` follow them):
//!
//! - The request is `{method, path, query, headers, body}`: `query` and
//!   `headers` are records of text, header names in lower case.
//! - The handler gives text (200, `text/plain`), a reply made with
//!   `server.text`, `server.html`, `server.json`, `server.response` or
//!   `server.file`, `nil` (404), or any other value, sent as JSON.
//! - An error the handler throws is a 500 with its message, and the
//!   server goes on.
//!
//! Natively it's HTTP/1.1 on `std::net`, a request at a time, each
//! connection closed after its reply.

use crate::modules::{json_parse, json_stringify};
use crate::value::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::rc::Rc;

fn field(v: &V, k: &str) -> V {
    match v {
        V::Rec(r) => r.borrow().iter().find(|(n, _)| n.as_ref() == k).map(|(_, x)| x.clone()).unwrap_or(V::Nil),
        _ => V::Nil,
    }
}

fn dyn_rec(fields: Vec<(String, V)>) -> V {
    V::Rec(Rc::new(std::cell::RefCell::new(fields.into_iter().map(|(k, v)| (Rc::from(k.as_str()), v)).collect())))
}

fn text_of(v: &V) -> String {
    match v {
        V::Str(t) => t.to_string(),
        other => show(other),
    }
}

/// A reply: `{status, headers, body}` (what the helpers make).
pub fn reply(status: i64, body: String, content_type: &str) -> V {
    rec(vec![("status", V::Int(status)), ("headers", dyn_rec(vec![("content-type".into(), s(content_type))])), ("body", string(body))])
}

fn status_arg(a: &[V], i: usize, default: i64) -> i64 {
    match a.get(i) {
        Some(V::Int(n)) => *n,
        Some(V::Float(f)) => *f as i64,
        _ => default,
    }
}

/// What a file is, by its extension.
pub fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "txt" | "md" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "wasm" => "application/wasm",
        "mp4" => "video/mp4",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// `server.route("/users/:id", "/users/42")` → `{id: "42"}`; nil if it doesn't match.
/// A last `*` takes the rest: `/files/*` gives `{"*": "a/b.txt"}`.
pub fn route(pattern: &str, path: &str) -> Option<Vec<(String, String)>> {
    let path = path.split('?').next().unwrap_or(path);
    let ps: Vec<&str> = pattern.trim_matches('/').split('/').collect();
    let xs: Vec<&str> = path.trim_matches('/').split('/').collect();
    let mut out = Vec::new();
    for (i, p) in ps.iter().enumerate() {
        if *p == "*" && i == ps.len() - 1 {
            out.push(("*".to_string(), xs.get(i..).map(|r| r.join("/")).unwrap_or_default()));
            return Some(out);
        }
        let x = xs.get(i)?;
        if let Some(name) = p.strip_prefix(':') {
            if x.is_empty() {
                return None;
            }
            out.push((name.to_string(), decode(x)));
        } else if p != x {
            return None;
        }
    }
    (ps.len() == xs.len()).then_some(out)
}

/// `%20` and `+` in a URL part.
pub fn decode(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(n) => {
                        out.push(n);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The reply a handler's result stands for: (status, headers, body).
pub fn to_reply(v: &V) -> (i64, Vec<(String, String)>, Vec<u8>) {
    match v {
        V::Nil => (404, vec![("content-type".into(), "text/plain; charset=utf-8".into())], b"Not found".to_vec()),
        V::Str(t) => (200, vec![("content-type".into(), "text/plain; charset=utf-8".into())], t.as_bytes().to_vec()),
        V::Rec(_) if !matches!(field(v, "status"), V::Nil) => {
            let status = match field(v, "status") {
                V::Int(n) => n,
                V::Float(f) => f as i64,
                _ => 200,
            };
            let mut headers = Vec::new();
            if let V::Rec(h) = field(v, "headers") {
                for (k, x) in h.borrow().iter() {
                    headers.push((k.to_ascii_lowercase(), text_of(x)));
                }
            }
            let body = match field(v, "body") {
                V::Nil => Vec::new(),
                V::Str(t) => t.as_bytes().to_vec(),
                // A file's bytes, as a list of numbers.
                V::List(xs) => xs.borrow().iter().map(|x| if let V::Int(n) = x { *n as u8 } else { 0 }).collect(),
                other => {
                    if !headers.iter().any(|(k, _)| k == "content-type") {
                        headers.push(("content-type".into(), "application/json".into()));
                    }
                    json_stringify(&other).into_bytes()
                }
            };
            (status, headers, body)
        }
        other => (200, vec![("content-type".into(), "application/json".into())], json_stringify(other).into_bytes()),
    }
}

fn reason(status: i64) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        422 => "Unprocessable Entity",
        500 => "Internal Server Error",
        _ => "",
    }
}

/// Read one request from the connection: the request record.
fn read_request(stream: &TcpStream) -> Option<V> {
    let mut r = BufReader::new(stream);
    let mut line = String::new();
    r.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut headers = Vec::new();
    let mut length = 0usize;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).ok()? == 0 {
            break;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            let k = k.trim().to_ascii_lowercase();
            if k == "content-length" {
                length = v.trim().parse().unwrap_or(0);
            }
            headers.push((k, s(v.trim())));
        }
    }
    let mut body = vec![0u8; length.min(64 << 20)];
    r.read_exact(&mut body).ok()?;
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let query: Vec<(String, V)> = query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (decode(k), s(&decode(v)))
        })
        .collect();
    Some(rec(vec![
        ("method", s(&method)),
        ("path", s(&decode(path))),
        ("query", dyn_rec(query)),
        ("headers", dyn_rec(headers)),
        ("body", string(String::from_utf8_lossy(&body).into_owned())),
    ]))
}

fn write_reply(mut stream: &TcpStream, method: &str, (status, headers, body): (i64, Vec<(String, String)>, Vec<u8>)) {
    let mut head = format!("HTTP/1.1 {} {}\r\n", status, reason(status));
    for (k, v) in &headers {
        head.push_str(&format!("{}: {}\r\n", k, v));
    }
    head.push_str(&format!("content-length: {}\r\nconnection: close\r\n\r\n", body.len()));
    let _ = stream.write_all(head.as_bytes());
    if method != "HEAD" {
        let _ = stream.write_all(&body);
    }
    let _ = stream.flush();
}

/// `server.listen(port, handler)`: answer requests until the program is stopped.
fn listen(a: &[V]) -> R {
    let port = status_arg(a, 0, 8080);
    let handler = a.get(1).cloned().unwrap_or(V::Nil);
    let listener = match TcpListener::bind(("0.0.0.0", port as u16)) {
        Ok(l) => l,
        Err(e) => return panic(format!("can't listen on port {}: {}", port, e)),
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(port as u16);
    print(vec![s(&format!("Listening on http://localhost:{}", port))])?;
    let _ = std::io::stdout().flush();
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let Some(req) = read_request(&stream) else { continue };
        let method = text_of(&field(&req, "method"));
        let out = match call(&handler, vec![req]) {
            Ok(v) => to_reply(&v),
            Err(Ctl::Panic(msg)) => {
                write_err(&format!("error in the handler: {}\n", msg));
                (500, vec![("content-type".into(), "text/plain; charset=utf-8".into())], format!("Server error: {}", msg).into_bytes())
            }
            Err(Ctl::Thrown(v)) => {
                let msg = show(&v);
                write_err(&format!("error in the handler: {}\n", msg));
                (500, vec![("content-type".into(), "text/plain; charset=utf-8".into())], format!("Server error: {}", msg).into_bytes())
            }
            Err(other) => return Err(other),
        };
        write_reply(&stream, &method, out);
    }
    Ok(V::Nil)
}

pub fn call_module(name: &str, a: &[V]) -> Option<R> {
    Some(match name {
        "listen" => listen(a),
        "text" => Ok(reply(status_arg(a, 1, 200), a.first().map(text_of).unwrap_or_default(), "text/plain; charset=utf-8")),
        "html" => Ok(reply(status_arg(a, 1, 200), a.first().map(text_of).unwrap_or_default(), "text/html; charset=utf-8")),
        "json" => Ok(reply(status_arg(a, 1, 200), json_stringify(a.first().unwrap_or(&V::Nil)), "application/json")),
        "response" => {
            let mut headers = vec![];
            if let Some(V::Rec(h)) = a.get(2) {
                for (k, v) in h.borrow().iter() {
                    headers.push((k.to_string(), s(&text_of(v))));
                }
            }
            Ok(rec(vec![("status", V::Int(status_arg(a, 0, 200))), ("headers", dyn_rec(headers)), ("body", a.get(1).cloned().unwrap_or(V::Nil))]))
        }
        "file" => {
            let path = a.first().map(text_of).unwrap_or_default();
            Ok(match std::fs::read(&path) {
                Ok(bytes) if !path.split('/').any(|p| p == "..") => rec(vec![
                    ("status", V::Int(200)),
                    ("headers", dyn_rec(vec![("content-type".into(), s(content_type(&path)))])),
                    ("body", list(bytes.into_iter().map(|b| V::Int(b as i64)).collect())),
                ]),
                _ => V::Nil,
            })
        }
        "route" => Ok(match route(&a.first().map(text_of).unwrap_or_default(), &a.get(1).map(text_of).unwrap_or_default()) {
            Some(params) => dyn_rec(params.into_iter().map(|(k, v)| (k, s(&v))).collect()),
            None => V::Nil,
        }),
        "parseJson" => Ok(json_parse(&a.first().map(text_of).unwrap_or_default())),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_match_and_take_parameters() {
        assert_eq!(route("/users/:id", "/users/42"), Some(vec![("id".into(), "42".into())]));
        assert_eq!(route("/users/:id", "/users/42/posts"), None);
        assert_eq!(route("/users/:id", "/users/"), None);
        assert_eq!(route("/", "/"), Some(vec![]));
        assert_eq!(route("/files/*", "/files/a/b.txt"), Some(vec![("*".into(), "a/b.txt".into())]));
        assert_eq!(route("/a/:x", "/a/hello%20there?x=1"), Some(vec![("x".into(), "hello there".into())]));
        assert_eq!(decode("a+b%2Fc%"), "a b/c%");
    }

    #[test]
    fn replies_from_what_handlers_give() {
        assert_eq!(to_reply(&V::Nil).0, 404);
        let (st, h, b) = to_reply(&s("hi"));
        assert_eq!((st, b), (200, b"hi".to_vec()));
        assert!(h[0].1.starts_with("text/plain"));
        let (st, h, b) = to_reply(&rec(vec![("a", V::Int(1))]));
        assert_eq!((st, h[0].1.as_str(), b), (200, "application/json", b"{\"a\":1}".to_vec()));
        let (st, _, b) = to_reply(&reply(201, "made".into(), "text/plain"));
        assert_eq!((st, b), (201, b"made".to_vec()));
    }
}
