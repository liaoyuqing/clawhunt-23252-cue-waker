//! Offline grader for the cue-waker task.
//!
//! It builds the evaluated crate, runs the hidden contract groups, checks the
//! change scope and code style, replays the candidate test suite against the
//! starter and the three wrong solutions, and finally alternates the starter
//! and candidate benchmark binaries for seven rounds per load.
//!
//! Usage:
//!   cargo run --release --manifest-path harness/Cargo.toml -- \
//!       --arm starter|reference|candidate [--candidate patch] [--out-dir evidence]

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const TOTAL_ROUNDS_LOAD1: u64 = 2_000_000;
const WAITERS_LOAD2: u64 = 65_536;
const RSS_LIMIT_KIB: u64 = 128 * 1024;
const PASS_SCORE: i64 = 90;

const GROUPS: [(&str, &str); 5] = [
    ("g1", "zz_g1"),
    ("g2", "zz_g2"),
    ("g3", "zz_g3"),
    ("g4", "zz_g4"),
    ("g5", "zz_g5"),
];

const MUTANTS: [(&str, &str, &str); 3] = [
    (
        "m1_stale_generation",
        "tests/mutants/m1_stale_generation.patch",
        "cancel ignores the slot generation and compares the slot index only",
    ),
    (
        "m2_waker_under_lock",
        "tests/mutants/m2_waker_under_lock.patch",
        "wake_one calls the waker while holding the shard mutex",
    ),
    (
        "m3_lost_state_cas",
        "tests/mutants/m3_lost_state_cas.patch",
        "wake_one claims with plain loads and stores instead of the WAITING to WOKEN CAS",
    ),
];

struct Run {
    success: bool,
    timed_out: bool,
    output: String,
}

#[derive(Clone, Default)]
struct Sample {
    elapsed_ns: u64,
    peak_rss_kib: u64,
}

struct GroupResult {
    name: String,
    test: String,
    pass: bool,
    timed_out: bool,
    blocking: Vec<String>,
}

struct LoadResult {
    load: &'static str,
    work: String,
    threshold: String,
    starter_median_ns: u64,
    arm_median_ns: u64,
    ratio: f64,
    pass: bool,
    starter_peak_rss_kib: u64,
    arm_peak_rss_kib: u64,
    rss_ok: bool,
    error: Option<String>,
}

struct MutantResult {
    id: &'static str,
    patch: &'static str,
    bug: &'static str,
    candidate_detected: bool,
    candidate_timed_out: bool,
    hidden_failed: Vec<String>,
    hidden_detected: bool,
}

struct Ctx {
    root: PathBuf,
    out_dir: PathBuf,
    work: PathBuf,
    logs: PathBuf,
    counter: usize,
}

impl Ctx {
    fn log_file(&mut self, stem: &str) -> PathBuf {
        self.counter += 1;
        self.logs.join(format!("{:03}-{}.log", self.counter, stem))
    }

    fn run(&mut self, cmd: &mut Command, timeout: Duration, stem: &str) -> Run {
        let log = self.log_file(stem);
        cmd.stdin(Stdio::null());
        let file = match File::create(&log) {
            Ok(f) => f,
            Err(e) => {
                return Run {
                    success: false,
                    timed_out: false,
                    output: format!("cannot create log: {e}"),
                }
            }
        };
        let other = match file.try_clone() {
            Ok(f) => f,
            Err(e) => {
                return Run {
                    success: false,
                    timed_out: false,
                    output: format!("cannot clone log: {e}"),
                }
            }
        };
        cmd.stdout(Stdio::from(file));
        cmd.stderr(Stdio::from(other));
        cmd.env("CARGO_TERM_COLOR", "never");
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                return Run {
                    success: false,
                    timed_out: false,
                    output: format!("spawn failed: {e}"),
                }
            }
        };
        let pid = child.id();
        let started = Instant::now();
        let mut timed_out = false;
        let mut success = false;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    success = status.success();
                    break;
                }
                Ok(None) => {
                    if started.elapsed() > timeout {
                        timed_out = true;
                        kill_tree(pid);
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => {
                    kill_tree(pid);
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
            }
        }
        let mut output = String::new();
        if let Ok(mut f) = File::open(&log) {
            let _ = f.read_to_string(&mut output);
        }
        Run {
            success: success && !timed_out,
            timed_out,
            output,
        }
    }

    /// Retries a cargo invocation once or twice when the host reports a
    /// transient resource error while writing build artifacts.
    fn run_cargo(&mut self, cmd: &mut Command, timeout: Duration, stem: &str) -> Run {
        let mut attempt = 0usize;
        loop {
            attempt += 1;
            let run = self.run(cmd, timeout, stem);
            if run.success || attempt >= 3 {
                return run;
            }
            let transient = run.output.contains("Cannot allocate memory")
                || run.output.contains("failed to build archive")
                || run.output.contains("No space left on device")
                || run.output.contains("Resource temporarily unavailable");
            if !transient {
                return run;
            }
            thread::sleep(Duration::from_secs(5));
        }
    }

    fn extract(&self, run: &Run, keep: &mut String, title: &str) {
        keep.push_str(&format!("===== {title} (success={}, timed_out={}) =====\n", run.success, run.timed_out));
        let limit = 60_000usize;
        if run.output.len() > limit {
            keep.push_str(&run.output[run.output.len() - limit..]);
        } else {
            keep.push_str(&run.output);
        }
        keep.push('\n');
    }
}

fn kill_tree(pid: u32) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .arg("-9")
            .arg(format!("-{pid}"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
    }
}

fn cargo() -> String {
    env::var("CARGO").unwrap_or_else(|_| "cargo".to_string())
}

fn copy_dir(src: &Path, dst: &Path, skip: &[&str]) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if skip.iter().any(|s| *s == name_str) {
            continue;
        }
        let ty = entry.file_type()?;
        let to = dst.join(&name);
        if ty.is_dir() {
            copy_dir(&entry.path(), &to, skip)?;
        } else if ty.is_file() {
            fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

fn collect_files(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == "target" || name_str == ".git" {
            continue;
        }
        let path = entry.path();
        let ty = entry.file_type()?;
        if ty.is_dir() {
            collect_files(root, &path, out)?;
        } else if ty.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            out.insert(rel, fs::read(&path)?);
        }
    }
    Ok(())
}

fn in_scope(path: &str) -> bool {
    path.starts_with("src/registry/") || path.starts_with("tests/")
}

fn scope_check(starter: &Path, candidate: &Path) -> (bool, Vec<String>) {
    let mut a = BTreeMap::new();
    let mut b = BTreeMap::new();
    let _ = collect_files(starter, starter, &mut a);
    let _ = collect_files(candidate, candidate, &mut b);
    let mut violations = Vec::new();
    for (path, content) in &a {
        match b.get(path) {
            Some(other) if other == content => {}
            Some(_) => {
                if !in_scope(path) {
                    violations.push(format!("modified outside allowed scope: {path}"));
                }
            }
            None => {
                if !in_scope(path) {
                    violations.push(format!("deleted outside allowed scope: {path}"));
                }
            }
        }
    }
    for path in b.keys() {
        if !a.contains_key(path) && !in_scope(path) {
            violations.push(format!("added outside allowed scope: {path}"));
        }
    }
    (violations.is_empty(), violations)
}

fn prepare_crate(root: &Path, work: &Path, name: &str, patches: &[PathBuf]) -> Result<PathBuf, String> {
    let dir = work.join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("clean {name}: {e}"))?;
    }
    copy_dir(&root.join("environment"), &dir, &["target"]).map_err(|e| format!("copy {name}: {e}"))?;
    for patch in patches {
        let data = fs::read(patch).map_err(|e| format!("read patch {}: {e}", patch.display()))?;
        let mut child = Command::new("git")
            .args(["apply", "--whitespace=nowarn", "-"])
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("git apply spawn: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(&data)
                .map_err(|e| format!("git apply stdin: {e}"))?;
        }
        let out = child
            .wait_with_output()
            .map_err(|e| format!("git apply wait: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "git apply {} failed: {}",
                patch.display(),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
    }
    Ok(dir)
}

fn replace_tests(crate_dir: &Path, tests_src: &Path) -> Result<(), String> {
    let tests = crate_dir.join("tests");
    if tests.exists() {
        fs::remove_dir_all(&tests).map_err(|e| format!("remove tests: {e}"))?;
    }
    copy_dir(tests_src, &tests, &[]).map_err(|e| format!("copy tests: {e}"))
}

fn inject_hidden(root: &Path, crate_dir: &Path) -> Result<(), String> {
    copy_dir(&root.join("tests").join("hidden"), &crate_dir.join("tests"), &[])
        .map_err(|e| format!("copy hidden tests: {e}"))
}

fn inject_bench(root: &Path, crate_dir: &Path) -> Result<(), String> {
    let bin_dir = crate_dir.join("src").join("bin");
    fs::create_dir_all(&bin_dir).map_err(|e| format!("create bin dir: {e}"))?;
    fs::copy(root.join("bench").join("cue_bench.rs"), bin_dir.join("cue_bench.rs"))
        .map_err(|e| format!("copy bench: {e}"))?;
    Ok(())
}

fn bench_binary(crate_dir: &Path) -> PathBuf {
    let base = crate_dir.join("target").join("release").join("cue_bench");
    if cfg!(windows) {
        let exe = base.with_extension("exe");
        if exe.exists() {
            return exe;
        }
    }
    base
}

fn json_num(line: &str, key: &str) -> Option<u64> {
    let pat = format!("\"{key}\":");
    let idx = line.find(&pat)? + pat.len();
    let rest = &line[idx..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn run_bench(ctx: &mut Ctx, bin: &Path, load: &str, tag: &str) -> Result<Sample, String> {
    let mut cmd = Command::new(bin);
    cmd.arg(load);
    let run = ctx.run(&mut cmd, Duration::from_secs(300), &format!("bench-{tag}-{load}"));
    if run.timed_out {
        return Err(format!("{load} benchmark timed out"));
    }
    if !run.success {
        let tail: String = run
            .output
            .lines()
            .rev()
            .take(6)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" | ");
        return Err(format!("{load} benchmark exited non-zero: {tail}"));
    }
    let line = run
        .output
        .lines()
        .find(|l| l.trim_start().starts_with('{'))
        .ok_or_else(|| format!("{load} benchmark printed no JSON"))?;
    let elapsed_ns = json_num(line, "elapsed_ns").ok_or("benchmark JSON missing elapsed_ns")?;
    let peak_rss_kib = json_num(line, "peak_rss_kib").unwrap_or(0);
    Ok(Sample {
        elapsed_ns,
        peak_rss_kib,
    })
}

fn median(samples: &[Sample]) -> u64 {
    let mut values: Vec<u64> = samples.iter().map(|s| s.elapsed_ns).collect();
    values.sort_unstable();
    values[values.len() / 2]
}

fn count_passed(text: &str) -> usize {
    let mut total = 0usize;
    for line in text.lines() {
        if let Some(idx) = line.find("passed") {
            let before = line[..idx].trim_end();
            let digits: String = before
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            if let Ok(n) = digits.parse::<usize>() {
                total += n;
            }
        }
    }
    total
}

fn blocking_codes(text: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    for line in text.lines() {
        if let Some(idx) = line.find("BLOCKING:") {
            let rest = &line[idx + 9..];
            let code: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !code.is_empty() {
                seen.insert(code);
            }
        }
    }
    seen.into_iter().collect()
}

fn internal_panic(text: &str) -> bool {
    text.lines().any(|line| {
        line.contains("panicked at src/registry") || line.contains("panicked at src\\registry")
    })
}

fn jstr(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn jbool(value: bool) -> &'static str {
    if value {
        "true"
    } else {
        "false"
    }
}

fn jstr_list(values: &[String]) -> String {
    let parts: Vec<String> = values.iter().map(|v| jstr(v)).collect();
    format!("[{}]", parts.join(","))
}

fn logical_cpus() -> usize {
    thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(0)
}

fn build_and_fmt(
    ctx: &mut Ctx,
    crate_dir: &Path,
    build_log: &mut String,
) -> (bool, bool, bool) {
    let mut cmd = Command::new(cargo());
    cmd.args(["fmt", "--check"]).current_dir(crate_dir);
    let fmt = ctx.run_cargo(&mut cmd, Duration::from_secs(120), "fmt");
    ctx.extract(&fmt, build_log, "cargo fmt --check");

    let mut cmd = Command::new(cargo());
    cmd.args(["clippy", "--all-targets", "--", "-D", "warnings"])
        .current_dir(crate_dir);
    let clippy = ctx.run_cargo(&mut cmd, Duration::from_secs(900), "clippy");
    ctx.extract(&clippy, build_log, "cargo clippy --all-targets -- -D warnings");

    let mut cmd = Command::new(cargo());
    cmd.args(["build", "--release"]).current_dir(crate_dir);
    let build = ctx.run_cargo(&mut cmd, Duration::from_secs(900), "build");
    ctx.extract(&build, build_log, "cargo build --release");

    (fmt.success, clippy.success, build.success)
}

fn write_rounds(out_dir: &Path, rows: &[(String, usize, String, u64, u64, u64, u64)]) -> std::io::Result<()> {
    let mut csv = String::from("load,round,order,starter_ns,arm_ns,starter_peak_rss_kib,arm_peak_rss_kib\n");
    for (load, round, order, s, a, sr, ar) in rows {
        csv.push_str(&format!("{load},{round},{order},{s},{a},{sr},{ar}\n"));
    }
    fs::create_dir_all(out_dir.join("bench"))?;
    fs::write(out_dir.join("bench").join("rounds.csv"), csv)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut arm = String::from("reference");
    let mut candidate: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut root: Option<PathBuf> = None;
    let mut rounds: usize = 7;
    let mut warmup: usize = 2;
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--arm" => {
                i += 1;
                arm = args[i].clone();
            }
            "--candidate" => {
                i += 1;
                candidate = Some(PathBuf::from(&args[i]));
            }
            "--out-dir" => {
                i += 1;
                out_dir = Some(PathBuf::from(&args[i]));
            }
            "--root" => {
                i += 1;
                root = Some(PathBuf::from(&args[i]));
            }
            "--rounds" => {
                i += 1;
                rounds = args[i].parse().unwrap_or(7);
            }
            "--warmup" => {
                i += 1;
                warmup = args[i].parse().unwrap_or(2);
            }
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    if !["starter", "reference", "candidate"].contains(&arm.as_str()) {
        eprintln!("--arm must be starter, reference or candidate");
        std::process::exit(2);
    }
    let root = root.unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("harness has a parent")
            .to_path_buf()
    });
    let root = root;
    let out_dir = out_dir.unwrap_or_else(|| root.join("evidence"));
    let _ = fs::create_dir_all(&out_dir);
    // Work outside the repository: the grader must also run from inside a git
    // work tree (for example a fresh clone) where `git apply` resolves paths
    // against the repository root instead of the crate directory.
    let work = std::env::temp_dir()
        .join("cue-waker-eval")
        .join(format!("arm-{arm}"));
    if work.exists() {
        let _ = fs::remove_dir_all(&work);
    }
    let logs = work.join("logs");
    let _ = fs::create_dir_all(&logs);
    let mut ctx = Ctx {
        root: root.clone(),
        out_dir: out_dir.clone(),
        work,
        logs,
        counter: 0,
    };

    let candidate_patch = match (&arm[..], &candidate) {
        ("candidate", Some(p)) => Some(p.clone()),
        ("candidate", None) => {
            eprintln!("--arm candidate needs --candidate <patch>");
            std::process::exit(2);
        }
        ("reference", _) => Some(root.join("solution").join("reference.patch")),
        _ => None,
    };

    // 1. Prepare the evaluated crate.
    let patches: Vec<PathBuf> = candidate_patch.iter().cloned().collect();
    let crate_dir = match prepare_crate(&root, &ctx.work.clone(), "crate", &patches) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("prepare failed: {e}");
            std::process::exit(1);
        }
    };

    // 2. Scope: only src/registry/ and tests/ may differ from the starter.
    let starter_dir = root.join("environment");
    let (scope_ok, scope_violations) = scope_check(&starter_dir, &crate_dir);

    // Keep a pristine copy of the evaluated crate tests (candidate test suite).
    let candidate_tests = ctx.work.join("candidate-tests");
    if candidate_tests.exists() {
        let _ = fs::remove_dir_all(&candidate_tests);
    }
    if let Err(e) = copy_dir(&crate_dir.join("tests"), &candidate_tests, &["target"]) {
        eprintln!("snapshot tests failed: {e}");
        std::process::exit(1);
    }

    // 3. Style and build.
    let mut build_log = String::new();
    let (fmt_ok, clippy_ok, build_ok) = build_and_fmt(&mut ctx, &crate_dir, &mut build_log);

    let mut bench_ok = false;
    if build_ok {
        if let Err(e) = inject_bench(&root, &crate_dir) {
            build_log.push_str(&format!("bench injection failed: {e}\n"));
        } else {
            let mut cmd = Command::new(cargo());
            cmd.args(["build", "--release", "--bin", "cue_bench"])
                .current_dir(&crate_dir);
            let bench_build = ctx.run_cargo(&mut cmd, Duration::from_secs(900), "bench-build");
            ctx.extract(&bench_build, &mut build_log, "cargo build --release --bin cue_bench");
            bench_ok = bench_build.success;
        }
    }

    let mut blocking: Vec<String> = Vec::new();
    let mut hidden_log = String::new();
    let mut groups: Vec<GroupResult> = Vec::new();

    if build_ok {
        // 4. Hidden contract groups.
        if let Err(e) = inject_hidden(&root, &crate_dir) {
            eprintln!("hidden injection failed: {e}");
        }
        for (name, test) in GROUPS {
            let mut cmd = Command::new(cargo());
            cmd.args(["test", "--release", "--test", test, "--", "--nocapture", "--test-threads=4"])
                .current_dir(&crate_dir);
            let run = ctx.run_cargo(&mut cmd, Duration::from_secs(240), &format!("hidden-{name}"));
            ctx.extract(&run, &mut hidden_log, &format!("hidden {name} ({test})"));
            let mut codes = blocking_codes(&run.output);
            if internal_panic(&run.output) {
                codes.push("internal_panic".to_string());
            }
            for code in &codes {
                if !blocking.contains(code) {
                    blocking.push(code.clone());
                }
            }
            groups.push(GroupResult {
                name: name.to_string(),
                test: test.to_string(),
                pass: run.success,
                timed_out: run.timed_out,
                blocking: codes,
            });
        }

        // 5. Candidate test quality: on the starter and on every mutant.
        if let Err(e) = replace_tests(&crate_dir, &candidate_tests) {
            eprintln!("restore candidate tests failed: {e}");
        }
    } else {
        for (name, test) in GROUPS {
            groups.push(GroupResult {
                name: name.to_string(),
                test: test.to_string(),
                pass: false,
                timed_out: false,
                blocking: Vec::new(),
            });
        }
    }

    let mut quality_log = String::new();
    let reference_patch = root.join("solution").join("reference.patch");
    let mut starter_tests_pass = false;
    let mut starter_tests_passed = 0usize;
    let mut mutants: Vec<MutantResult> = Vec::new();

    // Starter + candidate tests.
    match prepare_crate(&root, &ctx.work.clone(), "quality-starter", &[]) {
        Ok(dir) => {
            if replace_tests(&dir, &candidate_tests).is_ok() {
                let mut cmd = Command::new(cargo());
                cmd.args(["test", "--release"]).current_dir(&dir);
                let run = ctx.run_cargo(&mut cmd, Duration::from_secs(240), "quality-starter");
                ctx.extract(&run, &mut quality_log, "candidate tests on starter");
                starter_tests_passed = count_passed(&run.output);
                starter_tests_pass = run.success && starter_tests_passed > 0;
            }
        }
        Err(e) => quality_log.push_str(&format!("quality starter setup failed: {e}\n")),
    }

    for (id, patch, bug) in MUTANTS {
        let mut hidden_failed: Vec<String> = Vec::new();
        let mut candidate_detected = false;
        let mut candidate_timed_out = false;
        let mutant_patch = root.join(patch);
        match prepare_crate(
            &root,
            &ctx.work.clone(),
            &format!("mutant-{id}"),
            &[reference_patch.clone(), mutant_patch],
        ) {
            Ok(dir) => {
                // Candidate tests against the wrong solution.
                if replace_tests(&dir, &candidate_tests).is_ok() {
                    let mut cmd = Command::new(cargo());
                    cmd.args(["test", "--release"]).current_dir(&dir);
                    let run = ctx.run_cargo(&mut cmd, Duration::from_secs(120), &format!("quality-{id}"));
                    ctx.extract(&run, &mut quality_log, &format!("candidate tests on {id}"));
                    candidate_detected = !run.success;
                    candidate_timed_out = run.timed_out;
                }
                // Hidden groups against the wrong solution (evidence only).
                if let Err(e) = replace_tests(&dir, &ctx.root.join("tests").join("hidden")) {
                    quality_log.push_str(&format!("hidden mutant {id} setup: {e}\n"));
                } else {
                    for (name, test) in GROUPS {
                        let mut cmd = Command::new(cargo());
                        cmd.args([
                            "test",
                            "--release",
                            "--test",
                            test,
                            "--",
                            "--nocapture",
                            "--test-threads=4",
                        ])
                        .current_dir(&dir);
                        let run = ctx.run_cargo(
                            &mut cmd,
                            Duration::from_secs(90),
                            &format!("hidden-mutant-{id}-{name}"),
                        );
                        if !run.success {
                            hidden_failed.push(name.to_string());
                        }
                    }
                }
            }
            Err(e) => quality_log.push_str(&format!("mutant {id} setup failed: {e}\n")),
        }
        mutants.push(MutantResult {
            id,
            patch,
            bug,
            candidate_detected,
            candidate_timed_out,
            hidden_detected: !hidden_failed.is_empty(),
            hidden_failed,
        });
    }

    // 6. Performance: alternate starter and evaluated binaries.
    let mut load_results: Vec<LoadResult> = Vec::new();
    let mut csv_rows: Vec<(String, usize, String, u64, u64, u64, u64)> = Vec::new();
    let bench_loads: [(&str, &str); 2] = [
        ("load1", "throughput >= 3.00x starter (median of 7 alternating rounds)"),
        ("load2", "total time <= 0.60x starter (median of 7 alternating rounds)"),
    ];
    let mut starter_bin: Option<PathBuf> = None;
    if build_ok {
        match prepare_crate(&root, &ctx.work.clone(), "bench-starter", &[]) {
            Ok(dir) => {
                if inject_bench(&root, &dir).is_ok() {
                    let mut cmd = Command::new(cargo());
                    cmd.args(["build", "--release", "--bin", "cue_bench"])
                        .current_dir(&dir);
                    let run = ctx.run_cargo(&mut cmd, Duration::from_secs(900), "bench-build-starter");
                    ctx.extract(&run, &mut build_log, "starter bench build");
                    if run.success {
                        starter_bin = Some(bench_binary(&dir));
                    }
                }
            }
            Err(e) => build_log.push_str(&format!("starter bench setup failed: {e}\n")),
        }
    }
    let arm_bin = bench_binary(&crate_dir);

    for (load, threshold) in bench_loads {
        let mut result = LoadResult {
            load,
            work: if load == "load1" {
                "8 threads x 250,000 register+wake_one rounds on distinct keys".to_string()
            } else {
                "same key, 65,536 pre-registered waiters, 16 waker threads".to_string()
            },
            threshold: threshold.to_string(),
            starter_median_ns: 0,
            arm_median_ns: 0,
            ratio: 0.0,
            pass: false,
            starter_peak_rss_kib: 0,
            arm_peak_rss_kib: 0,
            rss_ok: false,
            error: None,
        };
        if !build_ok || !bench_ok || starter_bin.is_none() {
            result.error = Some("benchmark binaries were not built".to_string());
            load_results.push(result);
            continue;
        }
        let starter_bin_path = starter_bin.clone().unwrap();
        let same_bin = arm == "starter" || arm_bin == starter_bin_path;
        let mut starter_samples: Vec<Sample> = Vec::new();
        let mut arm_samples: Vec<Sample> = Vec::new();
        let mut error: Option<String> = None;
        'warmup: for _ in 0..warmup {
            match run_bench(&mut ctx, &starter_bin_path, load, "starter-warm") {
                Ok(_) => {}
                Err(e) => {
                    error = Some(e);
                    break 'warmup;
                }
            }
            if !same_bin {
                if let Err(e) = run_bench(&mut ctx, &arm_bin, load, "arm-warm") {
                    error = Some(e);
                    break 'warmup;
                }
            }
        }
        if error.is_none() {
            for round in 1..=rounds {
                let starter_first = round % 2 == 1;
                let order = if starter_first { "starter-first" } else { "arm-first" };
                let mut starter_sample: Option<Sample> = None;
                let mut arm_sample: Option<Sample> = None;
                if starter_first {
                    match run_bench(&mut ctx, &starter_bin_path, load, "starter") {
                        Ok(s) => starter_sample = Some(s),
                        Err(e) => {
                            error = Some(e);
                            break;
                        }
                    }
                    if same_bin {
                        arm_sample = starter_sample.clone();
                    } else {
                        match run_bench(&mut ctx, &arm_bin, load, "arm") {
                            Ok(s) => arm_sample = Some(s),
                            Err(e) => {
                                error = Some(e);
                                break;
                            }
                        }
                    }
                } else if same_bin {
                    match run_bench(&mut ctx, &starter_bin_path, load, "starter") {
                        Ok(s) => {
                            arm_sample = Some(s.clone());
                            starter_sample = Some(s);
                        }
                        Err(e) => {
                            error = Some(e);
                            break;
                        }
                    }
                } else {
                    match run_bench(&mut ctx, &arm_bin, load, "arm") {
                        Ok(s) => arm_sample = Some(s),
                        Err(e) => {
                            error = Some(e);
                            break;
                        }
                    }
                    match run_bench(&mut ctx, &starter_bin_path, load, "starter") {
                        Ok(s) => starter_sample = Some(s),
                        Err(e) => {
                            error = Some(e);
                            break;
                        }
                    }
                }
                let (s, a) = match (starter_sample, arm_sample) {
                    (Some(s), Some(a)) => (s, a),
                    _ => {
                        error = Some("missing benchmark sample".to_string());
                        break;
                    }
                };
                csv_rows.push((
                    load.to_string(),
                    round,
                    order.to_string(),
                    s.elapsed_ns,
                    a.elapsed_ns,
                    s.peak_rss_kib,
                    a.peak_rss_kib,
                ));
                starter_samples.push(s);
                arm_samples.push(a);
            }
        }
        match error {
            Some(e) => {
                result.error = Some(e.clone());
                if load == "load1" || load == "load2" {
                    // A benchmark invariant failure is a correctness failure.
                    if e.contains("exited non-zero") && !blocking.contains(&"bench_invariant".to_string()) {
                        blocking.push("bench_invariant".to_string());
                    }
                }
            }
            None if starter_samples.len() == rounds && arm_samples.len() == rounds => {
                result.starter_median_ns = median(&starter_samples);
                result.arm_median_ns = median(&arm_samples);
                result.starter_peak_rss_kib =
                    starter_samples.iter().map(|s| s.peak_rss_kib).max().unwrap_or(0);
                result.arm_peak_rss_kib = arm_samples.iter().map(|s| s.peak_rss_kib).max().unwrap_or(0);
                result.rss_ok = result.arm_peak_rss_kib == 0 || result.arm_peak_rss_kib <= RSS_LIMIT_KIB;
                if load == "load1" {
                    result.ratio = result.starter_median_ns as f64 / result.arm_median_ns.max(1) as f64;
                    result.pass = result.ratio >= 3.0 && result.rss_ok;
                } else {
                    result.ratio = result.arm_median_ns as f64 / result.starter_median_ns.max(1) as f64;
                    result.pass = result.ratio <= 0.60 && result.rss_ok;
                }
            }
            None => {
                result.error = Some("fewer rounds than requested".to_string());
            }
        }
        load_results.push(result);
    }

    // 7. Score.
    let mut functional_points = 0i64;
    for g in &groups {
        if g.pass {
            functional_points += 5;
        }
    }
    let perf_points: i64 = load_results.iter().map(|l| if l.pass { 20 } else { 0 }).sum();
    // Test quality: 5 points per mutant detected, 0 unless the new tests
    // pass on the starter; 3 mutants x 5 = 15.
    let mut quality_points = 0i64;
    if starter_tests_pass {
        for m in &mutants {
            if m.candidate_detected {
                quality_points += 5;
            }
        }
    }
    let scope_points = if scope_ok { 10 } else { 0 };
    let style_points = (if fmt_ok { 5 } else { 0 }) + (if clippy_ok { 5 } else { 0 });
    let score = functional_points + perf_points + quality_points + scope_points + style_points;
    let pass = score >= PASS_SCORE && blocking.is_empty();
    let exit_code = if pass { 0 } else { 1 };

    // 8. Write evidence.
    let _ = fs::write(out_dir.join("build.log"), &build_log);
    let _ = fs::write(out_dir.join("hidden.log"), &hidden_log);
    let _ = fs::write(out_dir.join("quality.log"), &quality_log);
    let _ = write_rounds(&out_dir, &csv_rows);

    let mut mutants_json = String::from("{\n  \"mutants\": [\n");
    for (idx, m) in mutants.iter().enumerate() {
        mutants_json.push_str(&format!(
            "    {{\"id\": {}, \"patch\": {}, \"bug\": {}, \"hidden_failed_groups\": {}, \"hidden_detected\": {}, \"candidate_tests_detected\": {}, \"candidate_tests_timed_out\": {}}}{}\n",
            jstr(m.id),
            jstr(m.patch),
            jstr(m.bug),
            jstr_list(&m.hidden_failed),
            jbool(m.hidden_detected),
            jbool(m.candidate_detected),
            jbool(m.candidate_timed_out),
            if idx + 1 == mutants.len() { "" } else { "," }
        ));
    }
    mutants_json.push_str("  ]\n}\n");
    let _ = fs::write(out_dir.join("mutants.json"), &mutants_json);

    let generated = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut report = String::new();
    report.push_str("{\n");
    report.push_str(&format!("  \"arm\": {},\n", jstr(&arm)));
    report.push_str(&format!(
        "  \"candidate_patch\": {},\n",
        match &candidate_patch {
            Some(p) => jstr(&p.strip_prefix(&root).unwrap_or(p).to_string_lossy().replace('\\', "/")),
            None => "null".to_string(),
        }
    ));
    report.push_str(&format!("  \"score\": {score},\n"));
    report.push_str(&format!("  \"pass\": {},\n", jbool(pass)));
    report.push_str(&format!("  \"exit_code\": {exit_code},\n"));
    report.push_str(&format!(
        "  \"blocking\": {},\n",
        jstr_list(&blocking.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    ));
    report.push_str("  \"categories\": {\n");
    report.push_str(&format!(
        "    \"functional\": {{\"points\": {functional_points}, \"max\": 25, \"groups\": {{",
    ));
    for (idx, g) in groups.iter().enumerate() {
        report.push_str(&format!(
            "{}: {{\"test\": {}, \"pass\": {}, \"timed_out\": {}, \"blocking\": {}}}",
            jstr(&g.name),
            jstr(&g.test),
            jbool(g.pass),
            jbool(g.timed_out),
            jstr_list(&g.blocking),
        ));
        if idx + 1 < groups.len() {
            report.push_str(", ");
        }
    }
    report.push_str("}},\n");
    report.push_str(&format!(
        "    \"performance\": {{\"points\": {perf_points}, \"max\": 40, ",
    ));
    for (idx, l) in load_results.iter().enumerate() {
        report.push_str(&format!(
            "{}: {{\"work\": {}, \"threshold\": {}, \"starter_median_ns\": {}, \"arm_median_ns\": {}, \"ratio\": {:.4}, \"pass\": {}, \"starter_peak_rss_kib\": {}, \"arm_peak_rss_kib\": {}, \"rss_limit_kib\": {RSS_LIMIT_KIB}, \"rss_ok\": {}, \"error\": {}}}",
            jstr(l.load),
            jstr(&l.work),
            jstr(&l.threshold),
            l.starter_median_ns,
            l.arm_median_ns,
            l.ratio,
            jbool(l.pass),
            l.starter_peak_rss_kib,
            l.arm_peak_rss_kib,
            jbool(l.rss_ok),
            match &l.error {
                Some(e) => jstr(e),
                None => "null".to_string(),
            }
        ));
        if idx + 1 < load_results.len() {
            report.push_str(", ");
        }
    }
    report.push_str("},\n");
    report.push_str(&format!(
        "    \"test_quality\": {{\"points\": {quality_points}, \"max\": 15, \"starter_tests_pass\": {}, \"starter_tests_passed_count\": {starter_tests_passed}, \"mutants\": [",
        jbool(starter_tests_pass)
    ));
    for (idx, m) in mutants.iter().enumerate() {
        report.push_str(&format!(
            "{{\"id\": {}, \"detected\": {}, \"timed_out\": {}, \"hidden_failed_groups\": {}, \"hidden_detected\": {}}}",
            jstr(m.id),
            jbool(m.candidate_detected),
            jbool(m.candidate_timed_out),
            jstr_list(&m.hidden_failed),
            jbool(m.hidden_detected)
        ));
        if idx + 1 < mutants.len() {
            report.push_str(", ");
        }
    }
    report.push_str("]},\n");
    report.push_str(&format!(
        "    \"scope\": {{\"points\": {scope_points}, \"max\": 10, \"ok\": {}, \"violations\": {}}},\n",
        jbool(scope_ok),
        jstr_list(&scope_violations)
    ));
    report.push_str(&format!(
        "    \"code_style\": {{\"points\": {style_points}, \"max\": 10, \"fmt_ok\": {}, \"clippy_ok\": {}}}\n",
        jbool(fmt_ok),
        jbool(clippy_ok)
    ));
    report.push_str("  },\n");
    report.push_str(&format!(
        "  \"host\": {{\"target_os\": {}, \"logical_cpus\": {}, \"rounds\": {rounds}, \"warmup\": {warmup}}},\n",
        jstr(std::env::consts::OS),
        logical_cpus()
    ));
    report.push_str(&format!("  \"generated_at_unix\": {generated}\n"));
    report.push_str("}\n");
    let report_name = if arm == "candidate" {
        "candidate.json".to_string()
    } else {
        format!("{arm}.json")
    };
    let _ = fs::write(out_dir.join(&report_name), &report);
    println!("{report}");
    std::process::exit(exit_code);
}
