use std::{env, path::Path};

fn main() {
    let lib = Path::new(env!("CARGO_MANIFEST_DIR")).join(".cache/speech/lib");
    assert_eq!(
        env::var("TARGET").unwrap(),
        "x86_64-unknown-linux-gnu",
        "this preview targets Linux amd64"
    );
    assert!(
        lib.join("libonnxruntime.a").is_file(),
        "run ./scripts/setup before building"
    );
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", lib.display());
    println!("cargo:rustc-link-search=native={}", lib.display());
    for name in [
        "sherpa-onnx-c-api",
        "sherpa-onnx-core",
        "kaldi-decoder-core",
        "sherpa-onnx-kaldifst-core",
        "sherpa-onnx-fstfar",
        "sherpa-onnx-fst",
        "kaldi-native-fbank-core",
        "kissfft-float",
        "onnxruntime",
        "ssentencepiece_core",
    ] {
        println!("cargo:rustc-link-lib=static={name}");
    }
    for name in ["stdc++", "m", "pthread", "dl"] {
        println!("cargo:rustc-link-lib={name}");
    }
}
