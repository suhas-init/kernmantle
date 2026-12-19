use std::process::Command;

fn km() -> Command {
    Command::new(env!("CARGO_BIN_EXE_km"))
}

#[test]
fn playback_cannot_apply_and_unsupported_flags_fail_closed() {
    for args in [
        &["wav", "assets/demo-volume.wav", "--apply"][..],
        &["demo", "--apply"],
        &["listen", "--apps"],
        &["listen", "--speak"],
        &["listen", "--apply", "--unknown"],
        &["exec", "open terminal"],
    ] {
        let out = km().args(args).output().unwrap();
        assert!(!out.status.success(), "{args:?}");
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn missing_model_does_not_fall_back_to_a_service() {
    let out = km()
        .env("KM_MODEL_DIR", "/dev/null")
        .arg("demo")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("missing encoder"));
}

#[test]
fn preview_runs_with_no_desktop_or_helpers() {
    let out = km()
        .env_clear()
        .env("PATH", "")
        .arg("demo")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let log = String::from_utf8(out.stdout).unwrap();
    assert!(log.contains("Preview · open calculator"));
    assert!(log.contains("Preview · increase volume"));
    assert!(log.contains("Stopped listening."));
}

#[test]
fn doctor_rejects_remote_audio() {
    let out = km()
        .env("PULSE_SERVER", "tcp:example.invalid")
        .arg("doctor")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let log = String::from_utf8(out.stdout).unwrap();
    assert!(log.contains("only a local unix:/") || log.contains("pactl missing"));
}
