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
//! (1883 by default), or `mqtts://...` for TLS (8883 by default), checked
//! against Mozilla's root certificates and the one in ELYSIUM_CA_FILE (a
//! home broker's own). MQTT 3.1.1, QoS 0 (1 and 2 for publish); the connection to each broker is
//! kept between calls (and made again if it drops). The other targets
//! speak the same protocol (Node connects for each call).

use crate::value::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// A connection to a broker: plain, or TLS over it.
enum Conn {
    Plain(TcpStream),
    #[cfg(feature = "tls")]
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Conn {
    fn socket(&self) -> &TcpStream {
        match self {
            Conn::Plain(s) => s,
            #[cfg(feature = "tls")]
            Conn::Tls(t) => &t.sock,
        }
    }
    fn set_read_timeout(&self, d: Option<Duration>) -> std::io::Result<()> {
        self.socket().set_read_timeout(d)
    }
}

impl Read for Conn {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Conn::Plain(s) => s.read(buf),
            #[cfg(feature = "tls")]
            Conn::Tls(t) => t.read(buf),
        }
    }
}

impl Write for Conn {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Conn::Plain(s) => s.write(buf),
            #[cfg(feature = "tls")]
            Conn::Tls(t) => t.write(buf),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Conn::Plain(s) => s.flush(),
            #[cfg(feature = "tls")]
            Conn::Tls(t) => t.flush(),
        }
    }
}

thread_local! {
    static CONNECTIONS: RefCell<HashMap<String, Conn>> = RefCell::new(HashMap::new());
    static NEXT_ID: RefCell<u16> = const { RefCell::new(1) };
}

/// The broker's address, its user and password, and whether it's TLS, from `broker`.
pub fn parse_broker(broker: &str) -> (String, Option<(String, String)>, bool) {
    let secure = broker.starts_with("mqtts://");
    let rest = broker.strip_prefix("mqtts://").or_else(|| broker.strip_prefix("mqtt://")).unwrap_or(broker).trim_end_matches('/');
    let (login, host) = match rest.rsplit_once('@') {
        Some((l, h)) => (Some(l), h),
        None => (None, rest),
    };
    let host = if host.contains(':') { host.to_string() } else { format!("{}:{}", host, if secure { 8883 } else { 1883 }) };
    let login = login.map(|l| match l.split_once(':') {
        Some((u, p)) => (u.to_string(), p.to_string()),
        None => (l.to_string(), String::new()),
    });
    (host, login, secure)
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
fn read_packet(s: &mut Conn, until: Instant) -> Result<Option<(u8, Vec<u8>)>, String> {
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

#[cfg(feature = "tls")]
fn tls(host: &str, sock: TcpStream) -> Result<Conn, String> {
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, ServerName};
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if let Ok(path) = std::env::var("ELYSIUM_CA_FILE") {
        let certs: Vec<_> = CertificateDer::pem_file_iter(&path)
            .and_then(|i| i.collect::<Result<_, _>>())
            .map_err(|e| format!("can't read the certificate in ELYSIUM_CA_FILE ({}): {}", path, e))?;
        for c in certs {
            roots.add(c).map_err(|e| format!("the certificate in ELYSIUM_CA_FILE ({}) isn't usable: {}", path, e))?;
        }
    }
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = host.rsplit_once(':').map_or(host, |(h, _)| h).trim_start_matches('[').trim_end_matches(']');
    let name = ServerName::try_from(name.to_string()).map_err(|e| e.to_string())?;
    let conn = rustls::ClientConnection::new(std::sync::Arc::new(config), name).map_err(|e| e.to_string())?;
    let mut t = rustls::StreamOwned::new(conn, sock);
    t.sock.set_read_timeout(Some(Duration::from_secs(10))).map_err(|e| e.to_string())?;
    // The handshake now, so a certificate it doesn't trust is named as that.
    while t.conn.is_handshaking() {
        t.conn.complete_io(&mut t.sock).map_err(|e| {
            let said = e.to_string();
            if said.contains("UnknownIssuer") {
                "the broker's certificate isn't signed by an authority this computer trusts (ELYSIUM_CA_FILE names a home broker's own CA)".to_string()
            } else if said.contains("CaUsedAsEndEntity") {
                "the broker's certificate is a CA's: give the broker a certificate that CA signed, and name the CA in ELYSIUM_CA_FILE".to_string()
            } else if said.contains("NotValidForName") {
                format!("the broker's certificate isn't for {}", host)
            } else {
                format!("the TLS handshake failed: {}", said)
            }
        })?;
    }
    Ok(Conn::Tls(Box::new(t)))
}

#[cfg(not(feature = "tls"))]
fn tls(_host: &str, _sock: TcpStream) -> Result<Conn, String> {
    Err("this build has no TLS (mqtts://)".into())
}

fn open(host: &str, login: &Option<(String, String)>, secure: bool) -> Result<Conn, String> {
    use std::net::ToSocketAddrs;
    // Each of the host's addresses in turn (localhost is often ::1 and 127.0.0.1).
    let mut last = format!("no address for {}", host);
    let mut sock = None;
    for addr in host.to_socket_addrs().map_err(|e| e.to_string())? {
        match TcpStream::connect_timeout(&addr, Duration::from_secs(10)) {
            Ok(s) => {
                sock = Some(s);
                break;
            }
            Err(e) => last = e.to_string(),
        }
    }
    let sock = sock.ok_or(last)?;
    let _ = sock.set_nodelay(true);
    let mut s = if secure { tls(host, sock)? } else { Conn::Plain(sock) };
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
fn with<T>(broker: &str, f: &dyn Fn(&mut Conn) -> Result<T, String>) -> Result<T, String> {
    let (host, login, secure) = parse_broker(broker);
    for attempt in 0..2 {
        let have = CONNECTIONS.with(|c| c.borrow_mut().remove(&host));
        let mut s = match have {
            Some(s) => s,
            None => open(&host, &login, secure)?,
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

/// A PUBLISH at QoS 1 or 2: it carries a packet number, which the
/// broker's PUBACK (QoS 1) or PUBREC (QoS 2) gives back. `again` marks it
/// as sent before (DUP).
pub fn publish_packet_qos(topic: &str, message: &[u8], retain: bool, qos: u8, id: u16, again: bool) -> Vec<u8> {
    let mut body = Vec::new();
    put_str(&mut body, topic.as_bytes());
    body.extend_from_slice(&id.to_be_bytes());
    body.extend_from_slice(message);
    packet(0x30 | (qos << 1) | retain as u8 | if again { 0x08 } else { 0 }, &body)
}

/// How long a QoS 1 message waits for the broker's PUBACK, each time it's sent.
const CONFIRM_WAIT: Duration = Duration::from_secs(3);

/// Send a packet and wait for the broker's answer of kind `reply` with
/// packet number `id`, sending it once more (`again`, the DUP form for a
/// PUBLISH) if none comes. Ok(false): no answer.
fn confirmed(s: &mut Conn, first: &[u8], again: &[u8], reply: u8, id: u16) -> Result<bool, String> {
    for p in [first, again] {
        s.write_all(p).map_err(|e| e.to_string())?;
        let until = Instant::now() + CONFIRM_WAIT;
        while let Some((kind, body)) = read_packet(s, until)? {
            if kind & 0xF0 == reply && body.len() >= 2 && u16::from_be_bytes([body[0], body[1]]) == id {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Send a QoS 1 message and wait for the broker's PUBACK; or a QoS 2
/// one: its PUBREC, then PUBREL from here and the broker's PUBCOMP, so the
/// message arrives exactly once. Each is sent once more if no answer comes.
fn publish_confirmed(s: &mut Conn, topic: &str, message: &[u8], retain: bool, qos: u8) -> Result<bool, String> {
    let id = next_id();
    let (p, dup) = (publish_packet_qos(topic, message, retain, qos, id, false), publish_packet_qos(topic, message, retain, qos, id, true));
    if qos == 1 {
        return confirmed(s, &p, &dup, 0x40, id);
    }
    if !confirmed(s, &p, &dup, 0x50, id)? {
        return Ok(false);
    }
    let release = packet(0x62, &id.to_be_bytes());
    confirmed(s, &release, &release, 0x70, id)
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
            let qos = match a.get(4) {
                Some(V::Int(n)) => *n,
                Some(V::Float(f)) => *f as i64,
                _ => 0,
            };
            if !(0..=2).contains(&qos) {
                write_err(&format!("mqtt publish to {} failed: QoS {} isn't one (0, 1 or 2)\n", broker, qos));
                return Some(Ok(V::Bool(false)));
            }
            let sent = with(&broker, &|s| {
                if qos > 0 {
                    publish_confirmed(s, &topic, message.as_bytes(), retain, qos as u8)
                } else {
                    s.write_all(&publish_packet(&topic, message.as_bytes(), retain)).map(|_| true).map_err(|e| e.to_string())
                }
            });
            match sent {
                Ok(true) => Ok(V::Bool(true)),
                Ok(false) => {
                    write_err(&format!("mqtt publish to {} failed: the broker didn't confirm the message (QoS {})\n", broker, qos));
                    Ok(V::Bool(false))
                }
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
    fn a_qos_1_message_carries_its_number() {
        let p = publish_packet_qos("a/b", b"hi", true, 1, 0x1234, true);
        assert_eq!(p, vec![0x3B, 9, 0, 3, b'a', b'/', b'b', 0x12, 0x34, b'h', b'i']);
        assert_eq!(publish_packet_qos("a", b"", false, 2, 7, false), vec![0x34, 5, 0, 1, b'a', 0, 7]);
    }

    #[test]
    fn brokers_topics_and_packets() {
        assert_eq!(parse_broker("test.mosquitto.org"), ("test.mosquitto.org:1883".into(), None, false));
        assert_eq!(parse_broker("mqtt://ann:pw@hub.local:1884/"), ("hub.local:1884".into(), Some(("ann".into(), "pw".into())), false));
        assert_eq!(parse_broker("mqtts://hub.local"), ("hub.local:8883".into(), None, true));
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
