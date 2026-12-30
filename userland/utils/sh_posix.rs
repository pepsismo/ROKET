use std::collections::HashMap;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use std::process::{self, Command, Stdio};

struct Shell {
    vars: HashMap<String, String>,
    arg0: String,
    args: Vec<String>,
    last_status: i32,
}

#[derive(Clone, Debug)]
struct Redirs {
    stdin_file: Option<String>,
    stdout_file: Option<String>,
    stdout_append: bool,
    err_to_out: bool,
}

impl Redirs {
    fn empty() -> Self {
        Self {
            stdin_file: None,
            stdout_file: None,
            stdout_append: false,
            err_to_out: false,
        }
    }
}

impl Shell {
    fn new(arg0: String, args: Vec<String>) -> Self {
        let mut vars = HashMap::new();
        for (k, v) in env::vars() {
            vars.insert(k, v);
        }
        vars.entry("PATH".into())
            .or_insert_with(|| "/bin:/c/Windows/System32:/boot".into());
        vars.entry("HOME".into()).or_insert_with(|| "/home/roket".into());
        vars.entry("USER".into()).or_insert_with(|| "roket".into());
        Self {
            vars,
            arg0,
            args,
            last_status: 0,
        }
    }

    fn get_var(&self, name: &str) -> String {
        match name {
            "?" => self.last_status.to_string(),
            "#" => self.args.len().to_string(),
            "0" => self.arg0.clone(),
            "@" | "*" => self.args.join(" "),
            other => {
                if let Ok(idx) = other.parse::<usize>() {
                    if idx >= 1 && idx <= self.args.len() {
                        return self.args[idx - 1].clone();
                    }
                    return String::new();
                }
                self.vars
                    .get(other)
                    .cloned()
                    .or_else(|| env::var(other).ok())
                    .unwrap_or_default()
            }
        }
    }

    fn set_var(&mut self, key: &str, val: &str, export: bool) {
        self.vars.insert(key.to_string(), val.to_string());
        if export {
            // SAFETY: `/bin/sh` is single-threaded.
            unsafe {
                env::set_var(key, val);
            }
        }
    }

    fn unset_var(&mut self, key: &str) {
        self.vars.remove(key);
        // SAFETY: `/bin/sh` is single-threaded.
        unsafe {
            env::remove_var(key);
        }
    }

    fn resolve_command(&self, cmd: &str) -> Option<String> {
        if cmd.contains('/') || cmd.contains('\\') {
            let norm = cmd.replace('\\', "/");
            if Path::new(&norm).is_file() {
                return Some(norm);
            }
            return None;
        }
        let path_val = self.get_var("PATH");
        let exts = ["", ".elf", ".exe", ".macho"];
        for dir in path_val.split(':').filter(|d| !d.is_empty()) {
            let base = if dir.ends_with('/') {
                format!("{dir}{cmd}")
            } else {
                format!("{dir}/{cmd}")
            };
            for ext in exts {
                let candidate = format!("{base}{ext}");
                if Path::new(&candidate).is_file() {
                    return Some(candidate);
                }
            }
        }
        None
    }

    fn eval_capture(&mut self, cmd_str: &str) -> String {
        let mut buf = Vec::new();
        let saved = self.last_status;
        self.last_status = self.eval_script(cmd_str, Some(&mut buf), None);
        if self.last_status != 0 {
            let _ = saved;
        }
        while matches!(buf.last(), Some(b'\n' | b'\r')) {
            buf.pop();
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    fn expand_word(&mut self, raw: &str) -> String {
        let chars: Vec<char> = raw.chars().collect();
        let mut out = String::new();
        let mut i = 0usize;
        let mut in_sq = false;
        let mut in_dq = false;

        while i < chars.len() {
            let c = chars[i];
            if in_sq {
                if c == '\'' {
                    in_sq = false;
                } else {
                    out.push(c);
                }
                i += 1;
                continue;
            }
            if c == '\\' && i + 1 < chars.len() {
                let next = chars[i + 1];
                if !in_dq || matches!(next, '$' | '`' | '"' | '\\' | '\n') {
                    if next != '\n' {
                        out.push(next);
                    }
                    i += 2;
                    continue;
                }
            }
            if c == '\'' && !in_dq {
                in_sq = true;
                i += 1;
                continue;
            }
            if c == '"' {
                in_dq = !in_dq;
                i += 1;
                continue;
            }
            if c == '$' {
                if i + 1 < chars.len() && chars[i + 1] == '(' {
                    // Command substitution $(...)
                    let mut depth = 1usize;
                    let start = i + 2;
                    let mut j = start;
                    while j < chars.len() && depth > 0 {
                        if chars[j] == '(' && (j == 0 || chars[j - 1] != '\\') {
                            depth += 1;
                        } else if chars[j] == ')' && (j == 0 || chars[j - 1] != '\\') {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        j += 1;
                    }
                    let inner: String = chars[start..j].iter().collect();
                    let val = self.eval_capture(&inner);
                    out.push_str(&val);
                    i = if j < chars.len() { j + 1 } else { j };
                    continue;
                }
                if i + 1 < chars.len() && chars[i + 1] == '{' {
                    let start = i + 2;
                    let mut j = start;
                    while j < chars.len() && chars[j] != '}' {
                        j += 1;
                    }
                    let name: String = chars[start..j].iter().collect();
                    out.push_str(&self.get_var(&name));
                    i = if j < chars.len() { j + 1 } else { j };
                    continue;
                }
                if i + 1 < chars.len() {
                    let n = chars[i + 1];
                    if matches!(n, '?' | '#' | '@' | '*' | '0'..='9') {
                        out.push_str(&self.get_var(&n.to_string()));
                        i += 2;
                        continue;
                    }
                    if n.is_ascii_alphabetic() || n == '_' {
                        let start = i + 1;
                        let mut j = start;
                        while j < chars.len()
                            && (chars[j].is_ascii_alphanumeric() || chars[j] == '_')
                        {
                            j += 1;
                        }
                        let name: String = chars[start..j].iter().collect();
                        out.push_str(&self.get_var(&name));
                        i = j;
                        continue;
                    }
                }
                out.push('$');
                i += 1;
                continue;
            }
            out.push(c);
            i += 1;
        }
        out
    }

    fn eval_script(
        &mut self,
        script: &str,
        capture_out: Option<&mut Vec<u8>>,
        stdin_data: Option<&[u8]>,
    ) -> i32 {
        let stmts = split_statements(script);
        let mut status = 0;
        let mut skip_next_and = false;
        let mut skip_next_or = false;

        let mut i = 0usize;
        let mut cap_opt = capture_out;

        while i < stmts.len() {
            let (raw_stmt, op) = &stmts[i];
            let stmt = raw_stmt.trim();

            if skip_next_and {
                skip_next_and = false;
                if *op == ListOp::And {
                    skip_next_and = true;
                }
                i += 1;
                continue;
            }
            if skip_next_or {
                skip_next_or = false;
                if *op == ListOp::Or {
                    skip_next_or = true;
                }
                i += 1;
                continue;
            }

            if !stmt.is_empty() {
                if stmt.starts_with("if ") || stmt == "if" {
                    let (rc, next_i) =
                        self.eval_if(&stmts, i, cap_opt.as_deref_mut(), stdin_data);
                    status = rc;
                    self.last_status = rc;
                    i = next_i;
                    continue;
                }
                if stmt.starts_with("for ") {
                    let (rc, next_i) =
                        self.eval_for(&stmts, i, cap_opt.as_deref_mut(), stdin_data);
                    status = rc;
                    self.last_status = rc;
                    i = next_i;
                    continue;
                }
                if stmt.starts_with("while ") {
                    let (rc, next_i) =
                        self.eval_while(&stmts, i, cap_opt.as_deref_mut(), stdin_data);
                    status = rc;
                    self.last_status = rc;
                    i = next_i;
                    continue;
                }

                status = self.eval_pipeline(stmt, cap_opt.as_deref_mut(), stdin_data);
                self.last_status = status;
            }

            match op {
                ListOp::And if status != 0 => skip_next_and = true,
                ListOp::Or if status == 0 => skip_next_or = true,
                _ => {}
            }
            i += 1;
        }
        status
    }

    fn find_matching_block(
        stmts: &[(String, ListOp)],
        start: usize,
        open_kws: &[&str],
        close_kw: &str,
    ) -> usize {
        let mut depth = 0usize;
        for (idx, (raw, _)) in stmts.iter().enumerate().skip(start) {
            let s = raw.trim();
            let first = first_word(s);
            if open_kws.contains(&first) {
                depth += 1;
            } else if first == close_kw {
                if depth <= 1 {
                    return idx;
                }
                depth -= 1;
            }
        }
        stmts.len().saturating_sub(1)
    }

    fn eval_if(
        &mut self,
        stmts: &[(String, ListOp)],
        start: usize,
        mut cap: Option<&mut Vec<u8>>,
        stdin_data: Option<&[u8]>,
    ) -> (i32, usize) {
        let fi_idx = Self::find_matching_block(stmts, start, &["if"], "fi");
        let mut branches: Vec<(Option<String>, String)> = Vec::new();
        let mut depth = 0usize;
        let mut cur_cond: Option<String> = None;
        let mut cur_body = String::new();
        let mut in_cond = false;
        let mut cond_buf = String::new();

        let mut i = start;
        while i <= fi_idx && i < stmts.len() {
            let s = stmts[i].0.trim();
            let fw = first_word(s);
            if i == start {
                depth = 1;
                in_cond = true;
                cond_buf = s.strip_prefix("if").unwrap_or("").trim().to_string();
                i += 1;
                continue;
            }
            if fw == "if" {
                depth += 1;
                cur_body.push_str(s);
                cur_body.push('\n');
            } else if fw == "fi" {
                if depth == 1 {
                    if !in_cond {
                        branches.push((cur_cond.take(), cur_body.clone()));
                    }
                    break;
                }
                depth -= 1;
                cur_body.push_str(s);
                cur_body.push('\n');
            } else if depth == 1 && fw == "then" {
                cur_cond = Some(cond_buf.clone());
                cond_buf.clear();
                in_cond = false;
                let rest = s.strip_prefix("then").unwrap_or("").trim();
                cur_body.clear();
                if !rest.is_empty() {
                    cur_body.push_str(rest);
                    cur_body.push('\n');
                }
            } else if depth == 1 && fw == "elif" {
                branches.push((cur_cond.take(), cur_body.clone()));
                cur_body.clear();
                in_cond = true;
                cond_buf = s.strip_prefix("elif").unwrap_or("").trim().to_string();
            } else if depth == 1 && fw == "else" {
                branches.push((cur_cond.take(), cur_body.clone()));
                cur_cond = None;
                in_cond = false;
                let rest = s.strip_prefix("else").unwrap_or("").trim();
                cur_body.clear();
                if !rest.is_empty() {
                    cur_body.push_str(rest);
                    cur_body.push('\n');
                }
            } else if in_cond {
                cond_buf.push_str("; ");
                cond_buf.push_str(s);
            } else {
                cur_body.push_str(s);
                cur_body.push('\n');
            }
            i += 1;
        }

        for (cond_opt, body) in branches {
            match cond_opt {
                Some(cond) => {
                    let crc = self.eval_script(&cond, None, None);
                    if crc == 0 {
                        let rc = self.eval_script(&body, cap.as_deref_mut(), stdin_data);
                        return (rc, fi_idx + 1);
                    }
                }
                None => {
                    let rc = self.eval_script(&body, cap.as_deref_mut(), stdin_data);
                    return (rc, fi_idx + 1);
                }
            }
        }
        (0, fi_idx + 1)
    }

    fn eval_for(
        &mut self,
        stmts: &[(String, ListOp)],
        start: usize,
        mut cap: Option<&mut Vec<u8>>,
        stdin_data: Option<&[u8]>,
    ) -> (i32, usize) {
        let done_idx = Self::find_matching_block(stmts, start, &["for", "while"], "done");
        let hdr = stmts[start].0.trim().strip_prefix("for").unwrap_or("").trim();
        let (var_name, items_raw) = if let Some((v, rest)) = hdr.split_once(" in ") {
            (v.trim().to_string(), rest.trim().to_string())
        } else {
            (hdr.to_string(), self.args.join(" "))
        };
        let items: Vec<String> = split_words(&items_raw)
            .into_iter()
            .map(|w| self.expand_word(&w))
            .collect();

        let mut body = String::new();
        let mut saw_do = false;
        for (raw, _) in &stmts[start + 1..done_idx.min(stmts.len())] {
            let s = raw.trim();
            if !saw_do && (s == "do" || s.starts_with("do ")) {
                saw_do = true;
                let rest = s.strip_prefix("do").unwrap_or("").trim();
                if !rest.is_empty() {
                    body.push_str(rest);
                    body.push('\n');
                }
            } else {
                body.push_str(s);
                body.push('\n');
            }
        }

        let mut rc = 0;
        for item in items {
            self.set_var(&var_name, &item, false);
            rc = self.eval_script(&body, cap.as_deref_mut(), stdin_data);
        }
        (rc, done_idx + 1)
    }

    fn eval_while(
        &mut self,
        stmts: &[(String, ListOp)],
        start: usize,
        mut cap: Option<&mut Vec<u8>>,
        stdin_data: Option<&[u8]>,
    ) -> (i32, usize) {
        let done_idx = Self::find_matching_block(stmts, start, &["for", "while"], "done");
        let cond = stmts[start]
            .0
            .trim()
            .strip_prefix("while")
            .unwrap_or("")
            .trim()
            .to_string();

        let mut body = String::new();
        let mut saw_do = false;
        for (raw, _) in &stmts[start + 1..done_idx.min(stmts.len())] {
            let s = raw.trim();
            if !saw_do && (s == "do" || s.starts_with("do ")) {
                saw_do = true;
                let rest = s.strip_prefix("do").unwrap_or("").trim();
                if !rest.is_empty() {
                    body.push_str(rest);
                    body.push('\n');
                }
            } else {
                body.push_str(s);
                body.push('\n');
            }
        }

        let mut rc = 0;
        for _ in 0..10_000 {
            if self.eval_script(&cond, None, None) != 0 {
                break;
            }
            rc = self.eval_script(&body, cap.as_deref_mut(), stdin_data);
        }
        (rc, done_idx + 1)
    }

    fn eval_pipeline(
        &mut self,
        line: &str,
        cap_out: Option<&mut Vec<u8>>,
        stdin_data: Option<&[u8]>,
    ) -> i32 {
        let stages = split_pipeline(line);
        if stages.is_empty() {
            return 0;
        }
        if stages.len() == 1 {
            return self.eval_simple(&stages[0], cap_out, stdin_data);
        }

        // Run multi-stage pipeline deterministically passing stdout -> stdin across builtins & external binaries.
        let mut pipe_buf: Option<Vec<u8>> = stdin_data.map(|d| d.to_vec());
        let mut status = 0;
        for (idx, stage) in stages.iter().enumerate() {
            let is_last = idx + 1 == stages.len();
            if is_last {
                status = self.eval_simple(stage, cap_out, pipe_buf.as_deref());
                return status;
            } else {
                let mut next_buf = Vec::new();
                status = self.eval_simple(stage, Some(&mut next_buf), pipe_buf.as_deref());
                pipe_buf = Some(next_buf);
            }
        }
        status
    }

    fn eval_simple(
        &mut self,
        stage: &str,
        mut cap_out: Option<&mut Vec<u8>>,
        stdin_data: Option<&[u8]>,
    ) -> i32 {
        let raw_words = split_words(stage);
        if raw_words.is_empty() {
            return 0;
        }

        let mut words: Vec<String> = Vec::new();
        let mut redirs = Redirs::empty();
        let mut i = 0usize;
        while i < raw_words.len() {
            let w = &raw_words[i];
            if w == "<" && i + 1 < raw_words.len() {
                redirs.stdin_file = Some(self.expand_word(&raw_words[i + 1]));
                i += 2;
            } else if w == ">>" && i + 1 < raw_words.len() {
                redirs.stdout_file = Some(self.expand_word(&raw_words[i + 1]));
                redirs.stdout_append = true;
                i += 2;
            } else if w == ">" && i + 1 < raw_words.len() {
                redirs.stdout_file = Some(self.expand_word(&raw_words[i + 1]));
                redirs.stdout_append = false;
                i += 2;
            } else if w == "2>&1" {
                redirs.err_to_out = true;
                i += 1;
            } else {
                words.push(self.expand_word(w));
                i += 1;
            }
        }

        // Leading KEY=VALUE assignments
        let mut assign_end = 0usize;
        while assign_end < words.len() && is_assignment(&words[assign_end]) {
            assign_end += 1;
        }
        if assign_end == words.len() {
            for a in &words {
                if let Some((k, v)) = a.split_once('=') {
                    self.set_var(k, v, false);
                }
            }
            return 0;
        }
        let argv = &words[assign_end..];
        let cmd_name = argv[0].as_str();
        let args = &argv[1..];

        // Load stdin from redirection file if provided
        let file_stdin = if let Some(ref p) = redirs.stdin_file {
            match fs::read(p) {
                Ok(b) => Some(b),
                Err(e) => {
                    let _ = writeln!(io::stderr(), "sh: {p}: {e}");
                    return 1;
                }
            }
        } else {
            None
        };
        let eff_stdin = file_stdin.as_deref().or(stdin_data);

        // Builtin output sink helper
        let mut builtin_buf = Vec::new();
        let need_buf = cap_out.is_some() || redirs.stdout_file.is_some();

        let builtin_rc = match cmd_name {
            "true" | ":" => Some(0),
            "false" => Some(1),
            "exit" => {
                let code = args.first().and_then(|s| s.parse::<i32>().ok()).unwrap_or(self.last_status);
                process::exit(code);
            }
            "cd" => {
                let target = args
                    .first()
                    .cloned()
                    .unwrap_or_else(|| self.get_var("HOME"));
                let norm = target.replace('\\', "/");
                match env::set_current_dir(&norm) {
                    Ok(()) => Some(0),
                    Err(e) => {
                        let _ = writeln!(io::stderr(), "sh: cd: {norm}: {e}");
                        Some(1)
                    }
                }
            }
            "pwd" => {
                let cwd = env::current_dir()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| "/".into());
                let line = format!("{cwd}\n");
                if need_buf {
                    builtin_buf.extend_from_slice(line.as_bytes());
                } else {
                    let _ = io::stdout().write_all(line.as_bytes());
                }
                Some(0)
            }
            "echo" => {
                let mut no_nl = false;
                let mut idx = 0;
                if args.first().is_some_and(|s| s == "-n") {
                    no_nl = true;
                    idx = 1;
                }
                let mut s = args[idx..].join(" ");
                if !no_nl {
                    s.push('\n');
                }
                if need_buf {
                    builtin_buf.extend_from_slice(s.as_bytes());
                } else {
                    let _ = io::stdout().write_all(s.as_bytes());
                }
                Some(0)
            }
            "printf" => {
                if let Some(fmt) = args.first() {
                    let s = fmt.replace("\\n", "\n").replace("\\t", "\t").replace("\\r", "\r");
                    if need_buf {
                        builtin_buf.extend_from_slice(s.as_bytes());
                    } else {
                        let _ = io::stdout().write_all(s.as_bytes());
                    }
                }
                Some(0)
            }
            "export" => {
                if args.is_empty() {
                    for (k, v) in &self.vars {
                        let line = format!("{k}={v}\n");
                        if need_buf {
                            builtin_buf.extend_from_slice(line.as_bytes());
                        } else {
                            let _ = io::stdout().write_all(line.as_bytes());
                        }
                    }
                } else {
                    for a in args {
                        if let Some((k, v)) = a.split_once('=') {
                            self.set_var(k, v, true);
                        } else {
                            let v = self.get_var(a);
                            self.set_var(a, &v, true);
                        }
                    }
                }
                Some(0)
            }
            "unset" => {
                for a in args {
                    self.unset_var(a);
                }
                Some(0)
            }
            "env" => {
                for (k, v) in &self.vars {
                    let line = format!("{k}={v}\n");
                    if need_buf {
                        builtin_buf.extend_from_slice(line.as_bytes());
                    } else {
                        let _ = io::stdout().write_all(line.as_bytes());
                    }
                }
                Some(0)
            }
            "test" => Some(if eval_test(args) { 0 } else { 1 }),
            "[" => {
                let inner = if args.last().is_some_and(|s| s == "]") {
                    &args[..args.len() - 1]
                } else {
                    args
                };
                Some(if eval_test(inner) { 0 } else { 1 })
            }
            "shift" => {
                let n = args.first().and_then(|s| s.parse::<usize>().ok()).unwrap_or(1);
                let drop_n = n.min(self.args.len());
                self.args.drain(0..drop_n);
                Some(0)
            }
            "which" | "type" => {
                let mut rc = 0;
                for name in args {
                    if let Some(path) = self.resolve_command(name) {
                        let line = format!("{path}\n");
                        if need_buf {
                            builtin_buf.extend_from_slice(line.as_bytes());
                        } else {
                            let _ = io::stdout().write_all(line.as_bytes());
                        }
                    } else {
                        rc = 1;
                    }
                }
                Some(rc)
            }
            "." | "source" => {
                let Some(path) = args.first() else {
                    return 2;
                };
                match fs::read_to_string(path) {
                    Ok(content) => Some(self.eval_script(&content, cap_out.as_deref_mut(), eff_stdin)),
                    Err(e) => {
                        let _ = writeln!(io::stderr(), "sh: {path}: {e}");
                        Some(1)
                    }
                }
            }
            _ => None,
        };

        if let Some(rc) = builtin_rc {
            if need_buf && !builtin_buf.is_empty() {
                if let Some(ref out_path) = redirs.stdout_file {
                    let _ = write_redir_file(out_path, redirs.stdout_append, &builtin_buf);
                } else if let Some(cap) = cap_out.as_deref_mut() {
                    cap.extend_from_slice(&builtin_buf);
                }
            }
            return rc;
        }

        // External command execution (supports Linux ELF64, Windows PE32+, macOS Mach-O)
        let Some(resolved) = self.resolve_command(cmd_name) else {
            let msg = format!("sh: {cmd_name}: command not found\n");
            if redirs.err_to_out && cap_out.is_some() {
                if let Some(cap) = cap_out.as_deref_mut() {
                    cap.extend_from_slice(msg.as_bytes());
                }
            } else {
                let _ = io::stderr().write_all(msg.as_bytes());
            }
            return 127;
        };

        let mut cmd = Command::new(&resolved);
        cmd.args(args);
        for a in &words[..assign_end] {
            if let Some((k, v)) = a.split_once('=') {
                cmd.env(k, v);
            }
        }
        if eff_stdin.is_some() {
            cmd.stdin(Stdio::piped());
        } else {
            cmd.stdin(Stdio::inherit());
        }
        if need_buf {
            cmd.stdout(Stdio::piped());
        } else {
            cmd.stdout(Stdio::inherit());
        }
        if redirs.err_to_out && need_buf {
            cmd.stderr(Stdio::piped());
        } else {
            cmd.stderr(Stdio::inherit());
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = writeln!(io::stderr(), "sh: {resolved}: {e}");
                return 126;
            }
        };

        if let Some(data) = eff_stdin {
            if let Some(mut child_in) = child.stdin.take() {
                let _ = child_in.write_all(data);
            }
        }

        if need_buf {
            let output = match child.wait_with_output() {
                Ok(o) => o,
                Err(_) => return 1,
            };
            let mut combined = output.stdout;
            if redirs.err_to_out {
                combined.extend_from_slice(&output.stderr);
            }
            if let Some(ref out_path) = redirs.stdout_file {
                if let Err(e) = write_redir_file(out_path, redirs.stdout_append, &combined) {
                    let _ = writeln!(io::stderr(), "sh: {out_path}: {e}");
                    return 1;
                }
            } else if let Some(cap) = cap_out.as_deref_mut() {
                cap.extend_from_slice(&combined);
            }
            output.status.code().unwrap_or(1)
        } else {
            match child.wait() {
                Ok(st) => st.code().unwrap_or(1),
                Err(_) => 1,
            }
        }
    }
}

fn write_redir_file(path: &str, append: bool, data: &[u8]) -> io::Result<()> {
    let mut f = if append {
        OpenOptions::new().create(true).append(true).open(path)?
    } else {
        File::create(path)?
    };
    f.write_all(data)
}

fn is_assignment(word: &str) -> bool {
    let Some((k, _)) = word.split_once('=') else {
        return false;
    };
    let mut chars = k.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn first_word(s: &str) -> &str {
    s.split_whitespace().next().unwrap_or("")
}

fn eval_test(args: &[String]) -> bool {
    if args.is_empty() {
        return false;
    }
    if args[0] == "!" {
        return !eval_test(&args[1..]);
    }
    if args.len() == 1 {
        return !args[0].is_empty();
    }
    if args.len() == 2 {
        return match args[0].as_str() {
            "-z" => args[1].is_empty(),
            "-n" => !args[1].is_empty(),
            "-e" => Path::new(&args[1]).exists(),
            "-f" => Path::new(&args[1]).is_file(),
            "-d" => Path::new(&args[1]).is_dir(),
            _ => false,
        };
    }
    if args.len() >= 3 {
        let a = args[0].as_str();
        let op = args[1].as_str();
        let b = args[2].as_str();
        return match op {
            "=" | "==" => a == b,
            "!=" => a != b,
            "-eq" => a.parse::<i64>().ok() == b.parse::<i64>().ok(),
            "-ne" => a.parse::<i64>().ok() != b.parse::<i64>().ok(),
            "-lt" => a.parse::<i64>().unwrap_or(0) < b.parse::<i64>().unwrap_or(0),
            "-le" => a.parse::<i64>().unwrap_or(0) <= b.parse::<i64>().unwrap_or(0),
            "-gt" => a.parse::<i64>().unwrap_or(0) > b.parse::<i64>().unwrap_or(0),
            "-ge" => a.parse::<i64>().unwrap_or(0) >= b.parse::<i64>().unwrap_or(0),
            _ => false,
        };
    }
    false
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListOp {
    Seq,
    And,
    Or,
}

fn split_statements(script: &str) -> Vec<(String, ListOp)> {
    let mut out = Vec::new();
    let chars: Vec<char> = script.chars().collect();
    let mut cur = String::new();
    let mut i = 0usize;
    let mut in_sq = false;
    let mut in_dq = false;
    let mut sub_depth = 0usize;

    while i < chars.len() {
        let c = chars[i];
        if in_sq {
            cur.push(c);
            if c == '\'' {
                in_sq = false;
            }
            i += 1;
            continue;
        }
        if c == '\\' && i + 1 < chars.len() {
            cur.push(c);
            cur.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '\'' && !in_dq {
            in_sq = true;
            cur.push(c);
            i += 1;
            continue;
        }
        if c == '"' {
            in_dq = !in_dq;
            cur.push(c);
            i += 1;
            continue;
        }
        if !in_dq && c == '$' && i + 1 < chars.len() && chars[i + 1] == '(' {
            sub_depth += 1;
            cur.push(c);
            cur.push('(');
            i += 2;
            continue;
        }
        if !in_dq && sub_depth > 0 {
            if c == '(' {
                sub_depth += 1;
            } else if c == ')' {
                sub_depth -= 1;
            }
            cur.push(c);
            i += 1;
            continue;
        }
        if !in_dq && c == '#' && (cur.trim().is_empty() || cur.ends_with(' ') || cur.ends_with('\t'))
        {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if !in_dq && c == '&' && i + 1 < chars.len() && chars[i + 1] == '&' {
            out.push((std::mem::take(&mut cur), ListOp::And));
            i += 2;
            continue;
        }
        if !in_dq && c == '|' && i + 1 < chars.len() && chars[i + 1] == '|' {
            out.push((std::mem::take(&mut cur), ListOp::Or));
            i += 2;
            continue;
        }
        if !in_dq && (c == ';' || c == '\n') {
            if !cur.trim().is_empty() {
                out.push((std::mem::take(&mut cur), ListOp::Seq));
            } else {
                cur.clear();
            }
            i += 1;
            continue;
        }
        cur.push(c);
        i += 1;
    }
    if !cur.trim().is_empty() {
        out.push((cur, ListOp::Seq));
    }
    out
}

fn split_pipeline(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = line.chars().collect();
    let mut cur = String::new();
    let mut i = 0usize;
    let mut in_sq = false;
    let mut in_dq = false;
    let mut sub_depth = 0usize;

    while i < chars.len() {
        let c = chars[i];
        if in_sq {
            cur.push(c);
            if c == '\'' {
                in_sq = false;
            }
            i += 1;
            continue;
        }
        if c == '\\' && i + 1 < chars.len() {
            cur.push(c);
            cur.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '\'' && !in_dq {
            in_sq = true;
            cur.push(c);
            i += 1;
            continue;
        }
        if c == '"' {
            in_dq = !in_dq;
            cur.push(c);
            i += 1;
            continue;
        }
        if !in_dq && c == '$' && i + 1 < chars.len() && chars[i + 1] == '(' {
            sub_depth += 1;
            cur.push(c);
            cur.push('(');
            i += 2;
            continue;
        }
        if !in_dq && sub_depth > 0 {
            if c == '(' {
                sub_depth += 1;
            } else if c == ')' {
                sub_depth -= 1;
            }
            cur.push(c);
            i += 1;
            continue;
        }
        if !in_dq && c == '|' {
            out.push(std::mem::take(&mut cur));
            i += 1;
            continue;
        }
        cur.push(c);
        i += 1;
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

fn split_words(s: &str) -> Vec<String> {
    let mut words = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut cur = String::new();
    let mut i = 0usize;
    let mut in_sq = false;
    let mut in_dq = false;
    let mut sub_depth = 0usize;

    while i < chars.len() {
        let c = chars[i];
        if in_sq {
            cur.push(c);
            if c == '\'' {
                in_sq = false;
            }
            i += 1;
            continue;
        }
        if c == '\\' && i + 1 < chars.len() {
            cur.push(c);
            cur.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '\'' && !in_dq {
            in_sq = true;
            cur.push(c);
            i += 1;
            continue;
        }
        if c == '"' {
            in_dq = !in_dq;
            cur.push(c);
            i += 1;
            continue;
        }
        if !in_dq && c == '$' && i + 1 < chars.len() && chars[i + 1] == '(' {
            sub_depth += 1;
            cur.push(c);
            cur.push('(');
            i += 2;
            continue;
        }
        if !in_dq && sub_depth > 0 {
            if c == '(' {
                sub_depth += 1;
            } else if c == ')' {
                sub_depth -= 1;
            }
            cur.push(c);
            i += 1;
            continue;
        }
        if !in_dq && (c == ' ' || c == '\t' || c == '\r') {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            i += 1;
            continue;
        }
        if !in_dq && (c == '>' || c == '<') {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            if c == '>' && i + 1 < chars.len() && chars[i + 1] == '>' {
                words.push(">>".into());
                i += 2;
            } else {
                words.push(c.to_string());
                i += 1;
            }
            continue;
        }
        cur.push(c);
        i += 1;
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

fn main() {
    let argv: Vec<String> = env::args().collect();
    let arg0 = argv.first().cloned().unwrap_or_else(|| "/bin/sh".into());

    if argv.len() >= 3 && argv[1] == "-c" {
        let script = argv[2].clone();
        let script_arg0 = argv.get(3).cloned().unwrap_or_else(|| arg0.clone());
        let script_args = if argv.len() > 4 {
            argv[4..].to_vec()
        } else {
            Vec::new()
        };
        let mut sh = Shell::new(script_arg0, script_args);
        let rc = sh.eval_script(&script, None, None);
        process::exit(rc);
    }

    if argv.len() >= 2 && argv[1] != "-" {
        let path = argv[1].clone();
        let mut content = String::new();
        let mut f = match File::open(&path) {
            Ok(f) => f,
            Err(e) => {
                let _ = writeln!(io::stderr(), "sh: {path}: {e}");
                process::exit(127);
            }
        };
        if let Err(e) = f.read_to_string(&mut content) {
            let _ = writeln!(io::stderr(), "sh: {path}: {e}");
            process::exit(1);
        }
        let mut sh = Shell::new(path, argv[2..].to_vec());
        let rc = sh.eval_script(&content, None, None);
        process::exit(rc);
    }

    // Interactive REPL mode
    let mut sh = Shell::new(arg0, Vec::new());
    let stdin = io::stdin();
    let mut line = String::new();
    loop {
        let cwd = env::current_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "/".into());
        print!("sh:{cwd}$ ");
        let _ = io::stdout().flush();
        line.clear();
        match stdin.lock().read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                let _ = sh.eval_script(&line, None, None);
            }
            Err(_) => break,
        }
    }
    process::exit(sh.last_status);
}
