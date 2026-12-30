use std::env;
use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=resources/macdock.rc");
    println!("cargo:rerun-if-changed=resources/macdock.ico");
    println!("cargo:rerun-if-changed=resources/macdock.manifest");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let out_dir = env::var("OUT_DIR").expect("OUT_DIR not set");
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let rc_path = Path::new("resources/macdock.rc");

    if !rc_path.exists() {
        return;
    }

    if target_env == "gnu" {
        let obj_path = Path::new(&out_dir).join("macdock_res.o");
        let windres_candidates = ["windres", "x86_64-w64-mingw32-windres"];
        let mut compiled = false;
        for tool in windres_candidates {
            if let Ok(status) = Command::new(tool)
                .args([
                    rc_path.to_str().unwrap(),
                    "-O",
                    "coff",
                    "-o",
                    obj_path.to_str().unwrap(),
                ])
                .status()
            {
                if status.success() {
                    println!("cargo:rustc-link-arg-bin=MacDock={}", obj_path.display());
                    compiled = true;
                    break;
                }
            }
        }
        if !compiled {
            println!("cargo:warning=windres not found or failed; proceeding without embedded rc resource");
        }
    } else if target_env == "msvc" {
        let res_path = Path::new(&out_dir).join("macdock.res");
        if let Ok(status) = Command::new("rc.exe")
            .args([
                "/nologo",
                &format!("/fo{}", res_path.display()),
                rc_path.to_str().unwrap(),
            ])
            .status()
        {
            if status.success() {
                println!("cargo:rustc-link-arg-bins={}", res_path.display());
            }
        }
    }
}
