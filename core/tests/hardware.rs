// Hardware needs: kinds, `needs`, `when has`, elysium.json promises, device
// profiles and `elysium hardware`.

use std::path::{Path, PathBuf};
use std::process::Command;

fn project(name: &str, source: &str, manifest: Option<&str>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ely-hw-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("app.ely"), source).unwrap();
    if let Some(m) = manifest {
        std::fs::write(dir.join("elysium.json"), m).unwrap();
    }
    dir
}

/// What `elysium <args>` printed (both streams) and whether it succeeded.
fn elysium(dir: &Path, args: &[&str], device: Option<&str>) -> (String, bool) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_elysium"));
    cmd.args(args).current_dir(dir).env_remove("ELYSIUM_DEVICE");
    if let Some(d) = device {
        cmd.env("ELYSIUM_DEVICE", d);
    }
    let out = cmd.output().unwrap();
    (format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)), out.status.success())
}

const GPS: &str = "/// Summary: A GPS receiver.
hardware gps {
    accuracy: m
    rate: Hz
    probe {
        {\"accuracy\": 3.1, \"rate\": 10.0}
    }
}

/// Summary: Speed, in km/h.
func speed() -> Float needs gps(accuracy <= 10 m) {
    45.0
}

profile Hud: Esp32S3 {
    flash = 16 MB
    gps { accuracy = 2.5 m, rate = 10 Hz }
}
";

#[test]
fn a_call_that_needs_hardware_is_checked_for() {
    let cases: &[(&str, &str)] = &[
        ("func main() {\n    print(speed())\n}\n", "`main` needs gps(accuracy <= 10 m) (through speed), but doesn't check for it"),
        ("func show() {\n    print(speed())\n}\n\nfunc main() {\n    show()\n}\n", "(through show → speed)"),
        ("func main() {\n    when has gps(accuracy <= 20 m) {\n        print(speed())\n    }\n}\n", "`main` checks for gps(accuracy <= 20 m), but speed needs gps(accuracy <= 10 m)"),
        ("func main() {\n    when has gps(accuracy <= 5 MB) {\n        print(1)\n    }\n}\n", "gps's accuracy is a length (like `m`), not an amount of data (`MB`)"),
        ("func main() {\n    when has gsp {\n        print(1)\n    }\n}\n", "there's no hardware kind `gsp`: did you mean `gps`?"),
        ("func main() {\n    when has gps(acuracy <= 5 m) {\n        print(1)\n    }\n}\n", "`gps` has no figure `acuracy`: did you mean `accuracy`?"),
        ("func main() {\n    when has gps(accuracy <= 5) {\n        print(1)\n    }\n}\n", "gps's accuracy needs a unit: `5 m`"),
        ("func main() {\n    when has gps as g {\n        print(g.acc)\n    }\n}\n", "no field `acc`"),
    ];
    for (i, (main, want)) in cases.iter().enumerate() {
        let dir = project(&format!("err{}", i), &format!("{}\n{}", GPS, main), None);
        let (out, ok) = elysium(&dir, &["check", "app.ely"], None);
        assert!(!ok && out.contains(want), "case {}: wanted {:?} in\n{}", i, want, out);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    // Checked for, it runs.
    let dir = project("ok", &format!("{}\nfunc main() {{\n    when has gps(accuracy <= 5 m) as g {{\n        print(\"gps \" + g.accuracy + \" \" + speed())\n    }} else {{\n        print(\"none\")\n    }}\n}}\n", GPS), None);
    let (out, ok) = elysium(&dir, &["run", "--target", "js", "app.ely"], None);
    assert!(ok && out.contains("gps 3.1 45.0"), "{}", out);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn elysium_json_promises_and_the_device_must_keep_them() {
    let src = format!("{}\nfunc main() {{\n    print(speed())\n}}\n", GPS);
    let manifest = r#"{"name": "hud-app", "needs": {"gps": {"accuracy": "<= 10 m"}, "ram": ">= 256 KB"}, "prefers": {"gps": {"rate": ">= 20 Hz"}}}"#;
    let dir = project("promise", &src, Some(manifest));
    let (out, ok) = elysium(&dir, &["run", "--target", "js", "app.ely"], None);
    assert!(ok && out.contains("45.0"), "{}", out);
    // A board that has it, and one that hasn't.
    let (out, ok) = elysium(&dir, &["run", "--target", "js", "app.ely"], Some("Hud"));
    assert!(ok && out.contains("45.0") && out.contains("prefers gps(rate >= 20 Hz), and Hud's gps rate is 10 Hz"), "{}", out);
    let (out, ok) = elysium(&dir, &["check", "app.ely"], Some("Esp32"));
    assert!(!ok && out.contains("Esp32 can't run this program: it needs gps(accuracy <= 10 m), and Esp32 has no gps"), "{}", out);
    let (out, ok) = elysium(&dir, &["check", "app.ely"], Some("Esp32S4"));
    assert!(!ok && out.contains("there's no device profile `Esp32S4`: did you mean `Esp32S3`?"), "{}", out);
    // A device whose hardware falls short stops at start-up, saying why.
    std::fs::write(dir.join("app.ely"), src.replace("\"accuracy\": 3.1", "\"accuracy\": 30.0")).unwrap();
    let (out, ok) = elysium(&dir, &["run", "--target", "js", "app.ely"], None);
    assert!(!ok && out.contains("This device can't run hud-app: it needs gps(accuracy <= 10 m)"), "{}", out);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_board_profile_shows_what_it_inherits() {
    let dir = project("profile", &format!("{}\nfunc main() {{\n}}\n", GPS), None);
    let (out, ok) = elysium(&dir, &["hardware", "Hud", "--file", "app.ely"], None);
    assert!(ok, "{}", out);
    assert!(out.starts_with("Hud  (from Esp32S3)"), "{}", out);
    assert!(out.contains("16 MB") && out.contains("Hud (Esp32S3: 8 MB)") && out.contains("accuracy 2.5 m, rate 10 Hz"), "{}", out);
    let (out, ok) = elysium(&dir, &["hardware"], None);
    assert!(ok && out.contains("Esp32S3") && out.contains("RaspberryPi5") && out.contains("cpu(cores, clock Hz)"), "{}", out);
    std::fs::remove_dir_all(&dir).unwrap();
}
