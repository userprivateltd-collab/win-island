use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../assets/win_island.ico");
    println!("cargo:rerun-if-changed=../assets/app.rc");

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let out_obj = out_dir.join("app_res.o");

    let status = Command::new("windres")
        .args(["-I", "../assets", "../assets/app.rc", "-O", "coff", "-o"])
        .arg(&out_obj)
        .status()
        .expect("Failed to run windres");

    if !status.success() {
        panic!("windres failed with status {status}");
    }

    println!("cargo:rustc-link-arg-bins={}", out_obj.display());
}
