use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::process;

fn open_input(path: Option<&str>) -> io::Result<Box<dyn Read>> {
    match path {
        Some(p) => Ok(Box::new(File::open(p)?)),
        None => Ok(Box::new(io::stdin())),
    }
}

fn cmd_grep(args: &[String]) -> i32 {
    let mut invert = false;
    let mut icase = false;
    let mut count_only = false;
    let mut i = 0;
    while i < args.len() && args[i].starts_with('-') && args[i].len() > 1 {
        for ch in args[i][1..].chars() {
            match ch {
                'v' => invert = true,
                'i' => icase = true,
                'c' => count_only = true,
                _ => {}
            }
        }
        i += 1;
    }
    if i >= args.len() {
        let _ = writeln!(io::stderr(), "usage: roket-box grep [-v] [-i] [-c] <pattern> [file]");
        return 2;
    }
    let pat = if icase {
        args[i].to_ascii_lowercase()
    } else {
        args[i].clone()
    };
    let file_arg = args.get(i + 1).map(|s| s.as_str());
    let mut reader = match open_input(file_arg) {
        Ok(r) => r,
        Err(e) => {
            let _ = writeln!(io::stderr(), "roket-box grep: {e}");
            return 1;
        }
    };
    let mut data = String::new();
    if let Err(e) = reader.read_to_string(&mut data) {
        let _ = writeln!(io::stderr(), "roket-box grep: {e}");
        return 1;
    }
    let mut matches = 0usize;
    let mut out = io::stdout().lock();
    for line in data.lines() {
        let hit = if icase {
            line.to_ascii_lowercase().contains(&pat)
        } else {
            line.contains(&pat)
        };
        if hit != invert {
            matches += 1;
            if !count_only {
                let _ = writeln!(out, "{line}");
            }
        }
    }
    if count_only {
        let _ = writeln!(out, "{matches}");
    }
    if matches > 0 { 0 } else { 1 }
}

fn cmd_wc(args: &[String]) -> i32 {
    let mut only_l = false;
    let mut only_w = false;
    let mut only_c = false;
    let mut i = 0;
    while i < args.len() && args[i].starts_with('-') && args[i].len() > 1 {
        for ch in args[i][1..].chars() {
            match ch {
                'l' => only_l = true,
                'w' => only_w = true,
                'c' => only_c = true,
                _ => {}
            }
        }
        i += 1;
    }
    let show_all = !only_l && !only_w && !only_c;
    let file_arg = args.get(i).map(|s| s.as_str());
    let mut reader = match open_input(file_arg) {
        Ok(r) => r,
        Err(e) => {
            let _ = writeln!(io::stderr(), "roket-box wc: {e}");
            return 1;
        }
    };
    let mut bytes = Vec::new();
    if let Err(e) = reader.read_to_end(&mut bytes) {
        let _ = writeln!(io::stderr(), "roket-box wc: {e}");
        return 1;
    }
    let mut lines = 0usize;
    let mut words = 0usize;
    let mut in_word = false;
    for &b in &bytes {
        if b == b'\n' {
            lines += 1;
        }
        if b.is_ascii_whitespace() {
            in_word = false;
        } else if !in_word {
            in_word = true;
            words += 1;
        }
    }
    let mut parts = Vec::new();
    if show_all || only_l {
        parts.push(lines.to_string());
    }
    if show_all || only_w {
        parts.push(words.to_string());
    }
    if show_all || only_c {
        parts.push(bytes.len().to_string());
    }
    if let Some(name) = file_arg {
        println!("{} {name}", parts.join(" "));
    } else {
        println!("{}", parts.join(" "));
    }
    0
}

fn cmd_head(args: &[String]) -> i32 {
    let mut limit = 10usize;
    let mut i = 0;
    if i + 1 < args.len() && args[i] == "-n" {
        limit = args[i + 1].parse().unwrap_or(10);
        i += 2;
    }
    let file_arg = args.get(i).map(|s| s.as_str());
    let mut reader = match open_input(file_arg) {
        Ok(r) => r,
        Err(e) => {
            let _ = writeln!(io::stderr(), "roket-box head: {e}");
            return 1;
        }
    };
    let mut data = String::new();
    if let Err(e) = reader.read_to_string(&mut data) {
        let _ = writeln!(io::stderr(), "roket-box head: {e}");
        return 1;
    }
    for line in data.lines().take(limit) {
        println!("{line}");
    }
    0
}

fn cmd_tail(args: &[String]) -> i32 {
    let mut limit = 10usize;
    let mut i = 0;
    if i + 1 < args.len() && args[i] == "-n" {
        limit = args[i + 1].parse().unwrap_or(10);
        i += 2;
    }
    let file_arg = args.get(i).map(|s| s.as_str());
    let mut reader = match open_input(file_arg) {
        Ok(r) => r,
        Err(e) => {
            let _ = writeln!(io::stderr(), "roket-box tail: {e}");
            return 1;
        }
    };
    let mut data = String::new();
    if let Err(e) = reader.read_to_string(&mut data) {
        let _ = writeln!(io::stderr(), "roket-box tail: {e}");
        return 1;
    }
    let lines: Vec<&str> = data.lines().collect();
    let start = lines.len().saturating_sub(limit);
    for line in &lines[start..] {
        println!("{line}");
    }
    0
}

fn cmd_hexdump(args: &[String]) -> i32 {
    let mut max_bytes = usize::MAX;
    let mut i = 0;
    if i + 1 < args.len() && args[i] == "-n" {
        max_bytes = args[i + 1].parse().unwrap_or(256);
        i += 2;
    }
    let file_arg = args.get(i).map(|s| s.as_str());
    let mut reader = match open_input(file_arg) {
        Ok(r) => r,
        Err(e) => {
            let _ = writeln!(io::stderr(), "roket-box hexdump: {e}");
            return 1;
        }
    };
    let mut data = Vec::new();
    if let Err(e) = reader.read_to_end(&mut data) {
        let _ = writeln!(io::stderr(), "roket-box hexdump: {e}");
        return 1;
    }
    if data.len() > max_bytes {
        data.truncate(max_bytes);
    }
    let mut off = 0usize;
    while off < data.len() {
        let end = (off + 16).min(data.len());
        let chunk = &data[off..end];
        print!("{off:08x}  ");
        for idx in 0..16 {
            if idx < chunk.len() {
                print!("{:02x} ", chunk[idx]);
            } else {
                print!("   ");
            }
            if idx == 7 {
                print!(" ");
            }
        }
        print!(" |");
        for &b in chunk {
            let ch = if (0x20..=0x7E).contains(&b) {
                b as char
            } else {
                '.'
            };
            print!("{ch}");
        }
        println!("|");
        off += 16;
    }
    0
}

fn walk_dir(dir: &Path, depth: usize, max_depth: usize) {
    println!("{}", dir.display());
    if depth >= max_depth {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                walk_dir(&path, depth + 1, max_depth);
            } else {
                println!("{}", path.display());
            }
        } else {
            println!("{}", path.display());
        }
    }
}

fn cmd_find(args: &[String]) -> i32 {
    let root = args.first().map(|s| s.as_str()).unwrap_or(".");
    walk_dir(Path::new(root), 0, 6);
    0
}

fn main() {
    let argv: Vec<String> = env::args().collect();
    let prog = argv
        .first()
        .and_then(|s| s.rsplit('/').next())
        .unwrap_or("roket-box");

    let (sub, rest): (&str, &[String]) = if prog == "roket-box" || prog == "roket-box.elf" {
        if argv.len() < 2 {
            let _ = writeln!(
                io::stderr(),
                "usage: roket-box <grep|wc|head|tail|hexdump|find> [args...]"
            );
            process::exit(2);
        }
        (argv[1].as_str(), &argv[2..])
    } else {
        (prog, &argv[1..])
    };

    let code = match sub {
        "grep" => cmd_grep(rest),
        "wc" => cmd_wc(rest),
        "head" => cmd_head(rest),
        "tail" => cmd_tail(rest),
        "hexdump" => cmd_hexdump(rest),
        "find" => cmd_find(rest),
        _ => {
            let _ = writeln!(io::stderr(), "roket-box: unknown applet '{sub}'");
            2
        }
    };
    process::exit(code);
}
