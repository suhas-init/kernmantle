use serde_json::Value;
use std::{fs, process::Command};

fn km() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_km"));
    c.env_clear().env("PATH", "");
    c
}
#[test]
fn inventory_preserves_priority_without_trusting_names() {
    let base = std::env::temp_dir().join(format!("km-app-test-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let user = base.join("user");
    let sys = base.join("system");
    for path in [&user, &sys] {
        fs::create_dir_all(path.join("applications")).unwrap();
    }
    let write = |dir: &std::path::Path, id: &str, body: &str| {
        fs::write(
            dir.join(format!("applications/{id}.desktop")),
            format!("[Desktop Entry]\nType=Application\nExec=/bin/false\n{body}"),
        )
        .unwrap()
    };
    write(&sys, "masked", "Name=System");
    write(&user, "masked", "Hidden=true");
    write(&user, "bad", "Name=Bad\nName=Duplicate");
    write(&user, "hidden", "Name=Private\nNoDisplay=true");
    write(&user, "a", "Name=Calculator\nName[fr]=Calculatrice");
    write(&user, "b", "Name=Calculatrice");
    let run = || {
        let out = km()
            .env("LANG", "fr_FR.UTF-8")
            .env("XDG_DATA_HOME", &user)
            .env("XDG_DATA_DIRS", &sys)
            .args(["apps", "--json"])
            .output()
            .unwrap();
        assert!(out.status.success());
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let j = run();
    for key in ["bad.desktop", "masked.desktop", "hidden.desktop"] {
        assert!(j["entries"][key].is_null());
    }
    assert_eq!(j["entries"]["a.desktop"], "Calculatrice");
    assert_eq!(j["entries"]["b.desktop"], "Calculatrice");
    write(&user, "b", "Name=Changed");
    let refreshed = run();
    assert_eq!(refreshed["entries"]["b.desktop"], "Changed");
    assert_eq!(refreshed["approved"], j["approved"]);
    fs::remove_dir_all(base).unwrap();
}
#[test]
fn headless_is_not_permission() {
    let out = km()
        .env("XDG_CURRENT_DESKTOP", "PRIVATE")
        .env("DBUS_SESSION_BUS_ADDRESS", "tcp:host=PRIVATE")
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(!String::from_utf8_lossy(&out.stdout).contains("PRIVATE"));
    let j: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(j["capabilities"]["session_bus"], "Unavailable");
    assert_eq!(j["capabilities"]["window_management"], "Unsupported");
}
#[test]
fn local_counters_and_strict_status() {
    for key in [
        "uptime",
        "memory",
        "cpu",
        "network",
        "disk",
        "battery",
        "open firefox",
        "memory;id",
    ] {
        let out = km().args(["status", key]).output().unwrap();
        assert_eq!(out.status.success(), !key.contains([' ', ';']), "{key}");
        if key == "network" {
            assert!(String::from_utf8_lossy(&out.stdout).contains("unverified"));
        }
    }
}

#[test]
fn unsupported_or_missing_permissions_fail_closed() {
    for args in [
        &["window", "focus", "--app", "mousepad"][..],
        &["window", "close", "--app", "mousepad", "--apps", "--apply"],
        &[
            "window", "maximize", "--app", "mousepad", "--apps", "--apply",
        ],
        &["window", "focus", "--app", "arbitrary", "--apps", "--apply"],
        &["inspect", "--app", "browser"],
        &["calculate", "--apps", "--apply"],
        &["apps", "--apply"],
    ] {
        let output = km()
            .env("XDG_SESSION_TYPE", "wayland")
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn private_worker_requires_one_turn_and_rejects_transcripts() {
    for args in [
        &["listen", "--ui"][..],
        &["listen", "--ui", "--once", "--show-text"],
        &["listen", "--ui", "--once", "--apps"],
        &["gui", "--apply"],
    ] {
        let out = km().args(args).output().unwrap();
        assert!(!out.status.success());
        assert!(!String::from_utf8_lossy(&out.stdout).contains("Heard:"));
    }
}

#[test]
fn ui_checks_redact_paths_and_never_claim_wayland_control() {
    let out = km()
        .env("KM_MODEL_DIR", "/nonexistent/private-name")
        .env("XDG_SESSION_TYPE", "wayland")
        .args(["doctor", "--ui"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["checks"]["model"], false);
    assert_eq!(report["checks"]["microphone"], "missing");
    assert_eq!(report["capabilities"]["window_management"], "Unsupported");
    assert!(!report.to_string().contains("private-name"));
}
