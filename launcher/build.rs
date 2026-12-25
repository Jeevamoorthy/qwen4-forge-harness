use std::path::PathBuf;
use std::process::Command;

fn main() {
    let ico = PathBuf::from("../assets/qwen4_app.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    if !ico.exists() {
        return;
    }
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc_path = out_dir.join("app.rc");
    let res_path = out_dir.join("app_res.o");
    let ico_abs = std::fs::canonicalize(&ico).unwrap();
    let ico_escaped = ico_abs.to_string_lossy().replace('\\', "/").replace("//?/", "");
    std::fs::write(&rc_path, format!("1 ICON \"{ico_escaped}\"\n")).unwrap();

    let status = Command::new("windres")
        .args([rc_path.to_str().unwrap(), "-o", res_path.to_str().unwrap()])
        .status();
    if let Ok(s) = status {
        if s.success() {
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
    }
}
