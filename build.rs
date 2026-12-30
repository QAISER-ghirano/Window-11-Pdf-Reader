//! Build script for Rust PDF Reader v2.0.0 — embeds the Windows application icon and resources.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/AppIcon.ico");

    #[cfg(windows)]
    {
        let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let res_file = out_dir.join("app.res");
        let rc_script = PathBuf::from("assets/app.rc");

        if !rc_script.exists() {
            return;
        }

        if let Some(rc_exe) = find_rc_exe() {
            let status = Command::new(rc_exe)
                .args(["/nologo", "/fo"])
                .arg(&res_file)
                .arg(&rc_script)
                .status();
            if let Ok(s) = status {
                if s.success() && res_file.exists() {
                    println!("cargo:rustc-link-arg-bins={}", res_file.display());
                }
            }
        }
    }
}

#[cfg(windows)]
fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(kits) {
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path().join("x64").join("rc.exe"))
            .filter(|p| p.exists())
            .collect();
        versions.sort();
        return versions.pop();
    }
    None
}
