// Standard Rust `std` userland test binary (NO `#![no_std]`, NO `#![no_main]`!)
// Compiled with `rustc --target x86_64-unknown-linux-musl` and executed on roket.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::{env, fs, process, thread};

fn main() {
    // 1. `std::env::current_exe()` -> real `readlink("/proc/self/exe")`
    let exe = match env::current_exe() {
        Ok(p) => p,
        Err(_) => process::exit(10),
    };
    let exe_str = exe.to_string_lossy();
    if !exe_str.ends_with("/std_app.elf") {
        process::exit(11);
    }

    // 2. Virtual `/proc` introspection (`meminfo`, `cpuinfo`, `self/maps`, `self/status`)
    let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    if !meminfo.contains("MemTotal:") || !meminfo.contains("MemAvailable:") {
        process::exit(12);
    }
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    if !cpuinfo.contains("roket x86_64") {
        process::exit(13);
    }
    let maps = fs::read_to_string("/proc/self/maps").unwrap_or_default();
    if !maps.contains("[stack]") {
        process::exit(14);
    }
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    if !status.contains("Name:\tstd_app.elf") {
        process::exit(15);
    }

    // 3. `HashMap` (`getrandom` RandomState + `malloc`/`free`)
    let mut map = HashMap::new();
    map.insert("kernel", "roket");
    map.insert("abi", "tri-personality");
    if map.get("abi") != Some(&"tri-personality") {
        process::exit(16);
    }

    // 4. Real `std::thread::spawn` + `Arc<Mutex<u64>>` (musl `pthread_create` + `futex` + `__unmapself`)
    let acc = Arc::new(Mutex::new(0u64));
    let mut handles = Vec::new();
    for id in 1..=2u64 {
        let shared = Arc::clone(&acc);
        handles.push(thread::spawn(move || {
            let mut sum = 0u64;
            for k in 1..=100u64 {
                sum += k * id;
            }
            let mut guard = shared.lock().unwrap();
            *guard += sum;
            id * 10
        }));
    }
    let mut join_sum = 0u64;
    for h in handles {
        join_sum += h.join().unwrap_or(0);
    }
    // 1..=100 sum = 5050; id=1 -> 5050, id=2 -> 10100 => total = 15150; join_sum = 30.
    if *acc.lock().unwrap() != 15150 || join_sum != 30 {
        process::exit(17);
    }

    // 5. Write cross-OS artifact to `/c/Temp/rust_std_out.txt` for Windows `win_std_app.exe` to read via `fopen`!
    if fs::write("/c/Temp/rust_std_out.txt", b"rust-std-to-msvcrt-ok").is_err() {
        process::exit(18);
    }

    println!("[TEST:linux-std] PASS (rust-std+procfs+readlink-exe+pthread+HashMap)");
}
