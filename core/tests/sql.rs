//! The sql module: the query builder on SQLite, and both the PostgreSQL
//! client and the builder against a PostgreSQL server of the test's own (a
//! fresh cluster made with initdb, when PostgreSQL is installed), the same
//! answers on every target.

use std::path::{Path, PathBuf};
use std::process::Command;

fn have(cmd: &str) -> bool {
    Command::new(cmd).arg("--version").output().is_ok()
}

fn targets() -> Vec<&'static str> {
    let mut t = vec!["js"];
    if have("cargo") {
        t.push("native");
    }
    if have("dart") {
        t.push("dart");
    }
    t
}

fn run_everywhere(program: &str, want: &str, env: &[(&str, &str)]) -> Vec<String> {
    let root = env!("CARGO_MANIFEST_DIR");
    let want = std::fs::read_to_string(format!("{}/{}", root, want)).unwrap();
    let mut failures = Vec::new();
    for t in targets() {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_elysium"));
        cmd.args(["run", "--target", t, program]).current_dir(root);
        for (k, v) in env {
            cmd.env(k, v);
        }
        let out = cmd.output().unwrap();
        let got = String::from_utf8_lossy(&out.stdout).to_string();
        if got != want {
            failures.push(format!("{} --target {}:\n{}\n{}", program, t, got, String::from_utf8_lossy(&out.stderr)));
        }
    }
    failures
}

#[test]
fn the_query_builder_gives_the_same_answers_on_sqlite_everywhere() {
    if !have("node") {
        eprintln!("node isn't installed; skipping");
        return;
    }
    let mut failures = run_everywhere("tests/sql/builder.ely", "tests/sql/builder.out", &[]);
    failures.extend(run_everywhere("tests/sql/orm.ely", "tests/sql/orm.out", &[]));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// PostgreSQL's own programs: on PATH, or where Homebrew and Debian put them.
fn postgres_bin() -> Option<PathBuf> {
    let mut places: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    places.push(PathBuf::from("/opt/homebrew/bin"));
    places.push(PathBuf::from("/usr/local/bin"));
    if let Ok(dirs) = std::fs::read_dir("/usr/lib/postgresql") {
        let mut versions: Vec<PathBuf> = dirs.flatten().map(|d| d.path().join("bin")).collect();
        versions.sort();
        places.extend(versions.into_iter().rev());
    }
    places.into_iter().find(|d| d.join("initdb").exists() && d.join("pg_ctl").exists())
}

struct Server {
    bin: PathBuf,
    data: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = Command::new(self.bin.join("pg_ctl")).arg("-D").arg(&self.data).args(["-m", "immediate", "stop"]).output();
        let _ = std::fs::remove_dir_all(self.data.parent().unwrap());
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn start(bin: &Path) -> Option<(Server, u16)> {
    let dir = std::env::temp_dir().join(format!("ely-pg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let data = dir.join("data");
    let pw = dir.join("pw");
    std::fs::write(&pw, "elypass\n").unwrap();
    let init = Command::new(bin.join("initdb")).arg("-D").arg(&data).args(["-U", "ely", "--auth=scram-sha-256", "-E", "UTF8"]).arg(format!("--pwfile={}", pw.display())).output().ok()?;
    if !init.status.success() {
        eprintln!("initdb failed; skipping:\n{}", String::from_utf8_lossy(&init.stderr));
        return None;
    }
    let server = Server { bin: bin.to_path_buf(), data: data.clone() };
    let port = free_port();
    let opts = format!("-p {} -k {} -c listen_addresses=127.0.0.1", port, dir.display());
    let started = Command::new(bin.join("pg_ctl")).arg("-D").arg(&data).args(["-w", "-o", &opts, "-l"]).arg(dir.join("log")).arg("start").output().ok()?;
    if !started.status.success() {
        eprintln!("postgres didn't start; skipping:\n{}", std::fs::read_to_string(dir.join("log")).unwrap_or_default());
        return None;
    }
    Some((server, port))
}

#[test]
fn postgres_gives_the_same_answers_on_every_target() {
    if !have("node") {
        eprintln!("node isn't installed; skipping");
        return;
    }
    let Some(bin) = postgres_bin() else {
        eprintln!("PostgreSQL isn't installed; skipping");
        return;
    };
    let Some((_server, port)) = start(&bin) else { return };
    let url = format!("postgres://ely:elypass@127.0.0.1:{}/postgres", port);
    let mut failures = run_everywhere("tests/sql/postgres.ely", "tests/sql/postgres.out", &[("PG_URL", &url)]);
    // The builder gives what it gives on SQLite.
    failures.extend(run_everywhere("tests/sql/builder.ely", "tests/sql/builder.out", &[("DB", &url)]));
    failures.extend(run_everywhere("tests/sql/orm.ely", "tests/sql/orm.out", &[("DB", &url)]));
    let wrong = format!("postgres://ely:nope@127.0.0.1:{}/postgres", port);
    let out = Command::new(env!("CARGO_BIN_EXE_elysium")).args(["run", "--target", "js", "tests/sql/postgres.ely"]).env("PG_URL", &wrong).current_dir(env!("CARGO_MANIFEST_DIR")).output().unwrap();
    let got = String::from_utf8_lossy(&out.stdout).to_string();
    if !got.contains("no: password authentication failed for user \"ely\"") {
        failures.push(format!("a wrong password:\n{}", got));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
