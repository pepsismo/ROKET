use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(lkpi_builtin_c_drivers)");
    println!("cargo:rerun-if-changed=drivers");
    println!("cargo:rerun-if-changed=include/linux");

    let target = env::var("TARGET").unwrap_or_default();
    if target != "x86_64-unknown-none" {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let inc_dir = manifest_dir.join("include");

    let sources = ["drivers/lkpi_crt.c", "drivers/lkpi_selftest_drv.c"];
    let mut objs = Vec::new();

    for src in sources {
        let src_path = manifest_dir.join(src);
        let obj_name = src_path
            .file_stem()
            .and_then(|s| s.to_str())
            .expect("valid file stem");
        let obj_path = out_dir.join(format!("{obj_name}.o"));
        let status = Command::new("gcc")
            .args([
                "-ffreestanding",
                "-mcmodel=kernel",
                "-mno-red-zone",
                "-mno-sse",
                "-mno-sse2",
                "-mno-mmx",
                "-fno-pic",
                "-fno-pie",
                "-fno-stack-protector",
                "-O2",
                "-Wall",
                "-Wextra",
                "-I",
                inc_dir.to_str().expect("inc dir"),
                "-c",
                src_path.to_str().expect("src path"),
                "-o",
                obj_path.to_str().expect("obj path"),
            ])
            .status()
            .expect("failed to invoke gcc for linuxkpi C driver");
        assert!(status.success(), "gcc failed compiling {src}");
        objs.push(obj_path);
    }

    let lib_path = out_dir.join("liblkpi_drivers.a");
    let mut ar = Command::new("ar");
    ar.arg("rcs").arg(&lib_path);
    for obj in &objs {
        ar.arg(obj);
    }
    let status = ar.status().expect("failed to invoke ar for liblkpi_drivers.a");
    assert!(status.success(), "ar failed creating liblkpi_drivers.a");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=lkpi_drivers");
    println!("cargo:rustc-cfg=lkpi_builtin_c_drivers");
}
