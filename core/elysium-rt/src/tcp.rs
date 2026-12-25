//! `tcp`: a connection to another program ("host:port") that sends and
//! receives bytes, for clients of services such as memcached. Each call
//! waits for its answer, as the rest of the native target does.

use crate::value::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

thread_local! {
    static CONNECTIONS: RefCell<HashMap<i64, TcpStream>> = RefCell::new(HashMap::new());
    static NEXT: Cell<i64> = const { Cell::new(1) };
}

fn int(v: Option<&V>) -> Option<i64> {
    match v {
        Some(V::Int(n)) => Some(*n),
        Some(V::Float(f)) => Some(*f as i64),
        _ => None,
    }
}

fn wait(v: Option<&V>) -> Duration {
    Duration::from_millis(int(v).unwrap_or(10_000).max(1) as u64)
}

fn connect(address: &str, timeout: Duration) -> Result<TcpStream, String> {
    let addrs = address.to_socket_addrs().map_err(|e| e.to_string())?;
    let mut last = "no address".to_string();
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(s) => {
                let _ = s.set_nodelay(true);
                return Ok(s);
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

pub fn call(name: &str, a: &[V]) -> Option<R> {
    Some(Ok(match name {
        "connect" => {
            let address = a.first().map(show).unwrap_or_default();
            match connect(&address, wait(a.get(1))) {
                Ok(s) => {
                    let id = NEXT.with(|n| {
                        let id = n.get();
                        n.set(id + 1);
                        id
                    });
                    CONNECTIONS.with(|c| c.borrow_mut().insert(id, s));
                    V::Int(id)
                }
                Err(e) => {
                    write_err(&format!("tcp connect to {} failed: {}\n", address, e));
                    V::Nil
                }
            }
        }
        "send" => {
            let id = int(a.first()).unwrap_or(0);
            let bytes: Vec<u8> = match a.get(1) {
                Some(V::List(l)) => l.borrow().iter().map(|v| int(Some(v)).unwrap_or(0) as u8).collect(),
                _ => Vec::new(),
            };
            V::Bool(CONNECTIONS.with(|c| match c.borrow_mut().get_mut(&id) {
                Some(s) => s.write_all(&bytes).and_then(|_| s.flush()).is_ok(),
                None => false,
            }))
        }
        "receive" => {
            let id = int(a.first()).unwrap_or(0);
            let timeout = wait(a.get(1));
            CONNECTIONS.with(|c| match c.borrow_mut().get_mut(&id) {
                Some(s) => {
                    let _ = s.set_read_timeout(Some(timeout));
                    let mut buf = vec![0u8; 65536];
                    match s.read(&mut buf) {
                        Ok(n) => list(buf[..n].iter().map(|b| V::Int(*b as i64)).collect()),
                        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => V::Nil,
                        Err(e) => {
                            write_err(&format!("tcp receive failed: {}\n", e));
                            V::Nil
                        }
                    }
                }
                None => V::Nil,
            })
        }
        "close" => {
            let id = int(a.first()).unwrap_or(0);
            CONNECTIONS.with(|c| c.borrow_mut().remove(&id));
            V::Nil
        }
        _ => return None,
    }))
}
