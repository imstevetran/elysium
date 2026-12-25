//! `sqlite`: a SQLite database in a file (or ":memory:"), for the `sql`
//! module. SQLite is compiled in (rusqlite's bundled copy) when a program
//! uses it: the `sqlite` feature.

use crate::value::*;

fn int(v: Option<&V>) -> i64 {
    match v {
        Some(V::Int(n)) => *n,
        Some(V::Float(f)) => *f as i64,
        _ => 0,
    }
}

#[cfg(feature = "sqlite")]
mod db {
    use super::*;
    use rusqlite::types::{Value, ValueRef};
    use rusqlite::{params_from_iter, Connection};
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::rc::Rc;

    thread_local! {
        static DBS: RefCell<HashMap<i64, Connection>> = RefCell::new(HashMap::new());
        static ERRORS: RefCell<HashMap<i64, String>> = RefCell::new(HashMap::new());
        static NEXT: Cell<i64> = const { Cell::new(1) };
    }

    fn param(v: &V) -> Value {
        match v {
            V::Nil => Value::Null,
            V::Bool(b) => Value::Integer(*b as i64),
            V::Int(n) => Value::Integer(*n),
            V::Float(f) => Value::Real(*f),
            V::List(l) => Value::Blob(l.borrow().iter().map(|x| int(Some(x)) as u8).collect()),
            other => Value::Text(show(other)),
        }
    }

    fn params(v: Option<&V>) -> Vec<Value> {
        match v {
            Some(V::List(l)) => l.borrow().iter().map(param).collect(),
            _ => Vec::new(),
        }
    }

    fn value(v: ValueRef) -> V {
        match v {
            ValueRef::Null => V::Nil,
            ValueRef::Integer(n) => V::Int(n),
            ValueRef::Real(f) => V::Float(f),
            ValueRef::Text(t) => string(String::from_utf8_lossy(t).into_owned()),
            ValueRef::Blob(b) => list(b.iter().map(|x| V::Int(*x as i64)).collect()),
        }
    }

    fn failed(id: i64, e: impl ToString) -> V {
        ERRORS.with(|m| m.borrow_mut().insert(id, e.to_string()));
        V::Nil
    }

    fn with(id: i64, f: impl FnOnce(&Connection) -> V) -> V {
        ERRORS.with(|m| m.borrow_mut().remove(&id));
        DBS.with(|d| match d.borrow().get(&id) {
            Some(c) => f(c),
            None => failed(id, "the database is closed"),
        })
    }

    pub fn call(name: &str, a: &[V]) -> Option<R> {
        let id = int(a.first());
        Some(Ok(match name {
            "open" => {
                let path = a.first().map(show).unwrap_or_default();
                match Connection::open(&path) {
                    Ok(c) => {
                        let _ = c.busy_timeout(std::time::Duration::from_secs(5));
                        let id = NEXT.with(|n| {
                            let id = n.get();
                            n.set(id + 1);
                            id
                        });
                        DBS.with(|d| d.borrow_mut().insert(id, c));
                        V::Int(id)
                    }
                    Err(e) => {
                        write_err(&format!("sqlite: can't open {}: {}\n", path, e));
                        V::Nil
                    }
                }
            }
            "exec" => with(id, |c| match c.execute_batch(&a.get(1).map(show).unwrap_or_default()) {
                Ok(()) => V::Bool(true),
                Err(e) => {
                    failed(id, e);
                    V::Bool(false)
                }
            }),
            "run" => with(id, |c| {
                let text = a.get(1).map(show).unwrap_or_default();
                match c.execute(&text, params_from_iter(params(a.get(2)))) {
                    Ok(n) => rec(vec![("changes", V::Int(n as i64)), ("lastId", V::Int(c.last_insert_rowid()))]),
                    Err(e) => failed(id, e),
                }
            }),
            "query" => with(id, |c| {
                let text = a.get(1).map(show).unwrap_or_default();
                let mut stmt = match c.prepare(&text) {
                    Ok(s) => s,
                    Err(e) => return failed(id, e),
                };
                let names: Vec<Rc<str>> = stmt.column_names().iter().map(|n| Rc::from(*n)).collect();
                let mut rows = match stmt.query(params_from_iter(params(a.get(2)))) {
                    Ok(r) => r,
                    Err(e) => return failed(id, e),
                };
                let mut out = Vec::new();
                loop {
                    match rows.next() {
                        Ok(Some(row)) => {
                            let mut fields = Vec::with_capacity(names.len());
                            for (i, n) in names.iter().enumerate() {
                                fields.push((n.clone(), row.get_ref(i).map(value).unwrap_or(V::Nil)));
                            }
                            out.push(V::Rec(Rc::new(RefCell::new(fields))));
                        }
                        Ok(None) => break,
                        Err(e) => return failed(id, e),
                    }
                }
                list(out)
            }),
            "error" => string(ERRORS.with(|m| m.borrow().get(&id).cloned().unwrap_or_default())),
            "close" => {
                DBS.with(|d| d.borrow_mut().remove(&id));
                V::Nil
            }
            _ => return None,
        }))
    }
}

#[cfg(feature = "sqlite")]
pub use db::call;

#[cfg(not(feature = "sqlite"))]
pub fn call(name: &str, _a: &[V]) -> Option<R> {
    match name {
        "open" | "exec" | "run" | "query" | "error" | "close" => Some(Err(Ctl::Panic("SQLite isn't in this build of the runtime (the `sqlite` feature)".into()))),
        _ => None,
    }
}
