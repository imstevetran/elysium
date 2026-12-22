//! `mqtt`: messages through an MQTT broker (Mosquitto, HiveMQ, a home
//! hub), the usual way boards send readings and take commands.
//!
//! - `mqtt.publish(broker, topic, message, retain?) -> Bool`
//! - `mqtt.receive(broker, topic, waitMs?) -> String?`: the topic's retained
//!   message, or the next one to arrive within `waitMs` (5000), or nil. It
//!   subscribes for the call and unsubscribes after, so each call starts
//!   afresh; `+` and `#` in the topic match as MQTT says.
//!
//! `broker` is `host`, `host:port` or `mqtt://user:password@host:port`
//! (1883 by default). MQTT 3.1.1, QoS 0, over plain TCP; the connection to
//! each broker is kept between calls (and made again if it drops). The
//! other targets speak the same protocol (Node connects for each call).

use crate::value::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

thread_local! {
    static CONNECTIONS: RefCell<HashMap<String, TcpStream>> = RefCell::new(HashMap::new());
    static NEXT_ID: RefCell<u16> = const { RefCell::new(1) };
}

/// The broker's address and its user and password, from `broker`.
pub fn parse_broker(broker: &str) -> (String, Option<(String, String)>) {
    let rest = broker.strip_prefix("mqtt://").unwrap_or(broker).trim_end_matches('/');
    let (login, host) = match rest.rsplit_once('@') {
        Some((l, h)) => (Some(l), h),
        None => (None, rest),
    };
    let host = if host.contains(':') { host.to_string() } else { format!("{}:1883", host) };
    let login = login.map(|l| match l.split_once(':') {
        Some((u, p)) => (u.to_string(), p.to_string()),
        None => (l.to_string(), String::new()),
    });
    (host, login)
}

fn put_str(out: &mut Vec<u8>, s: &[u8]) {
    out.extend_from_slice(&(s.len() as u16).to_be_bytes());
    out.extend_from_slice(s);
}

/// A packet: its first byte, the remaining length, then the body.
pub fn packet(first: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![first];
    let mut n = body.len();
    loop {
        let mut b = (n % 128) as u8;
        n /= 128;
        if n > 0 {
            b |= 0x80;
        }
        out.push(b);
        if n == 0 {
            break;
        }
    }
    out.extend_from_slice(body);
    out
}

pub fn connect_packet(client: &str, login: &Option<(String, String)>) -> Vec<u8> {
    let mut body = Vec::new();
    put_str(&mut body, b"MQTT");
    body.push(4);
    // Clean session; a user and a password when given. No keep-alive: the
    // program talks when it needs to.
    let flags = 0x02 | if login.is_some() { 0xC0 } else { 0 };
    body.push(flags);
    body.extend_from_slice(&0u16.to_be_bytes());
    put_str(&mut body, client.as_bytes());
    if let Some((u, p)) = login {
        put_str(&mut body, u.as_bytes());
        put_str(&mut body, p.as_bytes());
    }
    packet(0x10, &body)
}

/// Whether `topic` is matched by the filter `filter` (`+` one level, `#` the rest).
pub fn matches(filter: &str, topic: &str) -> bool {
    let (mut f, mut t) = (filter.split('/'), topic.split('/'));
    loop {
        match (f.next(), t.next()) {
            (Some("#"), _) => return true,
            (Some("+"), Some(_)) => {}
            (Some(a), Some(b)) if a == b => {}
            (None, None) => return true,
            _ => return false,
        }
    }
}

/// Read one packet (its first byte and body), or None when the time's up.
fn read_packet(s: &mut TcpStream, until: Instant) -> Result<Option<(u8, Vec<u8>)>, String> {
    let left = until.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Ok(None);
    }
    s.set_read_timeout(Some(left)).map_err(|e| e.to_string())?;
    let mut first = [0u8];
    match s.read(&mut first) {
        Ok(0) => return Err("the broker closed the connection".into()),
        Ok(_) => {}
        Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => return Ok(None),
        Err(e) => return Err(e.to_string()),
    }
    // The rest of a packet comes promptly.
    s.set_read_timeout(Some(Duration::from_secs(10))).map_err(|e| e.to_string())?;
    let (mut len, mut shift) = (0usize, 0);
    loop {
        let mut b = [0u8];
        s.read_exact(&mut b).map_err(|e| e.to_string())?;
        len |= ((b[0] & 0x7f) as usize) << shift;
        shift += 7;
        if b[0] & 0x80 == 0 || shift > 21 {
            break;
        }
    }
    let mut body = vec![0u8; len];
    s.read_exact(&mut body).map_err(|e| e.to_string())?;
    Ok(Some((first[0], body)))
}

fn open(host: &str, login: &Option<(String, String)>) -> Result<TcpStream, String> {
    use std::net::ToSocketAddrs;
    let addr = host.to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("no address")?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| e.to_string())?;
    let _ = s.set_nodelay(true);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    let client = format!("elysium-{}-{}", std::process::id(), nanos % 1_000_000);
    s.write_all(&connect_packet(&client, login)).map_err(|e| e.to_string())?;
    match read_packet(&mut s, Instant::now() + Duration::from_secs(10))? {
        Some((0x20, body)) if body.len() >= 2 => match body[1] {
            0 => Ok(s),
            4 | 5 => Err("the broker refused the user and password".into()),
            n => Err(format!("the broker refused the connection (code {})", n)),
        },
        _ => Err("the broker didn't answer".into()),
    }
}

/// Do `f` with the connection to `broker`, opening it (again) as needed.
fn with<T>(broker: &str, f: &dyn Fn(&mut TcpStream) -> Result<T, String>) -> Result<T, String> {
    let (host, login) = parse_broker(broker);
    for attempt in 0..2 {
        let have = CONNECTIONS.with(|c| c.borrow_mut().remove(&host));
        let mut s = match have {
            Some(s) => s,
            None => open(&host, &login)?,
        };
        match f(&mut s) {
            Ok(v) => {
                CONNECTIONS.with(|c| c.borrow_mut().insert(host.clone(), s));
                return Ok(v);
            }
            // A kept connection may have dropped: once more on a new one.
            Err(e) if attempt == 0 => {
                let _ = e;
            }
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

pub fn publish_packet(topic: &str, message: &[u8], retain: bool) -> Vec<u8> {
    let mut body = Vec::new();
    put_str(&mut body, topic.as_bytes());
    body.extend_from_slice(message);
    packet(0x30 | retain as u8, &body)
}

fn next_id() -> u16 {
    NEXT_ID.with(|n| {
        let mut n = n.borrow_mut();
        let id = *n;
        *n = if id == u16::MAX { 1 } else { id + 1 };
        id
    })
}

fn receive(broker: &str, topic: &str, wait: Duration) -> Result<Option<String>, String> {
    with(broker, &|s| {
        let id = next_id();
        let mut body = id.to_be_bytes().to_vec();
        put_str(&mut body, topic.as_bytes());
        body.push(0);
        s.write_all(&packet(0x82, &body)).map_err(|e| e.to_string())?;
        let until = Instant::now() + wait;
        let mut got = None;
        while let Some((first, body)) = read_packet(s, until)? {
            if first & 0xF0 == 0x30 && body.len() >= 2 {
                let n = u16::from_be_bytes([body[0], body[1]]) as usize;
                let name = String::from_utf8_lossy(&body[2..(2 + n).min(body.len())]).to_string();
                // QoS 1 and 2 carry a packet number before the message.
                let skip = 2 + n + if first & 0x06 != 0 { 2 } else { 0 };
                if matches(topic, &name) && skip <= body.len() {
                    got = Some(String::from_utf8_lossy(&body[skip..]).to_string());
                    break;
                }
            }
        }
        let mut body = next_id().to_be_bytes().to_vec();
        put_str(&mut body, topic.as_bytes());
        s.write_all(&packet(0xA2, &body)).map_err(|e| e.to_string())?;
        // Read up to the UNSUBACK, so a message sent meanwhile isn't left
        // for the next call.
        let until = Instant::now() + Duration::from_secs(5);
        while let Some((first, _)) = read_packet(s, until)? {
            if first == 0xB0 {
                break;
            }
        }
        Ok(got)
    })
}

fn text(v: Option<&V>) -> String {
    v.map(show).unwrap_or_default()
}

pub fn call(name: &str, a: &[V]) -> Option<R> {
    Some(match name {
        "publish" => {
            let (broker, topic, message) = (text(a.first()), text(a.get(1)), text(a.get(2)));
            let retain = matches!(a.get(3), Some(V::Bool(true)));
            match with(&broker, &|s| s.write_all(&publish_packet(&topic, message.as_bytes(), retain)).map_err(|e| e.to_string())) {
                Ok(()) => Ok(V::Bool(true)),
                Err(e) => {
                    write_err(&format!("mqtt publish to {} failed: {}\n", broker, e));
                    Ok(V::Bool(false))
                }
            }
        }
        "receive" => {
            let (broker, topic) = (text(a.first()), text(a.get(1)));
            let wait = match a.get(2) {
                Some(V::Int(n)) => *n.max(&0) as u64,
                Some(V::Float(f)) => f.max(0.0) as u64,
                _ => 5000,
            };
            match receive(&broker, &topic, Duration::from_millis(wait)) {
                Ok(Some(m)) => Ok(V::Str(m.as_str().into())),
                Ok(None) => Ok(V::Nil),
                Err(e) => {
                    write_err(&format!("mqtt receive from {} failed: {}\n", broker, e));
                    Ok(V::Nil)
                }
            }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brokers_topics_and_packets() {
        assert_eq!(parse_broker("test.mosquitto.org"), ("test.mosquitto.org:1883".into(), None));
        assert_eq!(parse_broker("mqtt://ann:pw@hub.local:1884/"), ("hub.local:1884".into(), Some(("ann".into(), "pw".into()))));
        assert!(matches("home/+/temp", "home/kitchen/temp"));
        assert!(matches("home/#", "home/kitchen/temp"));
        assert!(!matches("home/+", "home/kitchen/temp"));
        assert!(!matches("home/kitchen", "home/hall"));
        // A long body takes two length bytes.
        let p = packet(0x30, &[0u8; 200]);
        assert_eq!(&p[..3], &[0x30, 200 % 128 | 0x80, 1]);
        assert_eq!(publish_packet("a", b"hi", true), vec![0x31, 5, 0, 1, b'a', b'h', b'i']);
    }
}
