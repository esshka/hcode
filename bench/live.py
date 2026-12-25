"""Full agent sessions with different edit tools. `run` costs money or quota.

python3 bench/live.py check                 the project without changes must fail each hidden test,
                                            and the script in bench/solutions must pass it
python3 bench/live.py run OUT REPS [ARM ..] run the sessions and append to OUT/results.jsonl
python3 bench/live.py report OUT            print the tables

Set ANCHOR_REPO to a clone of github.com/esshka/anchor-mcp (default: ~/anchor-mcp).
The agent works in a copy of its release v0.1.0. It can run `cargo check` in each arm, but no tests.
A hidden test grades the result. The method and the first five tasks are from the benchmark of anchor-mcp.
"""
import concurrent.futures as cf
import json, os, queue, random, re, shutil, statistics, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ANCHOR_REPO = os.path.expanduser(os.environ.get("ANCHOR_REPO", "~/anchor-mcp"))
HCODE = ROOT + "/target/release/hcode"
TAG = "v0.1.0"
ARMS = ["native", "anchor", "hcode"]
WORKERS = 3
END = " The crate and its tests must compile. Do not run the tests; I will do it."
REMINDER = ("Use the hcode tools to read and change code, not the built-in tools: `look` reads, `run` changes. "
            "Put all changes of the task in one `run`. It checks the result with the compiler.")
HIDDEN = """mod common;
#[allow(unused_imports)]
use common::Bed;
#[allow(unused_imports)]
use serde_json::json;
#[test]
fn hidden() {
    %s
}
"""


def documented(src, _):
    text = src.split("//FILE src/lang.rs\n")[1].split("//FILE ")[0].split("\n")
    for i, line in enumerate(text):
        if re.match(r"\s*pub (fn|struct) ", line):
            above = i - 1
            while text[above].strip().startswith("#["):
                above -= 1
            if not text[above].strip().startswith("///"):
                return False
    return True


def yes(src, tests):
    return True


# name: (prompt, hidden test body, extra check of the text of src and tests)
TASKS = {
    "rename": (
        "Rename the method `Doc::line_at` to `row_of` everywhere in this crate.",
        'let b = Bed::new(&[("a.txt", "a\\nb\\n")]); let d = b.ws.load(&b.ws.resolve("a.txt").unwrap()).unwrap(); assert_eq!(d.row_of(2), 1);',
        lambda src, tests: "line_at" not in src),
    "change one function": (
        "`replace_body` of anchor_edit empties lines that have only whitespace when it corrects the indentation. "
        "It must keep such lines exactly as the caller sent them. Fix it.",
        'let b = Bed::new(&[("a.rs", "fn a() {\\n    1\\n}\\n")]); let v = b.version("a.rs");'
        ' b.edit(json!({"path": "a.rs", "version": v, "edits": [{"op": "replace_body", "at": "a", "text": "x();\\n  \\ny()"}]})).unwrap();'
        ' assert_eq!(b.text("a.rs"), "fn a() {\\n    x();\\n  \\n    y()\\n}\\n");',
        yes),
    "find a bug": (
        "When I call anchor_read with `since` and the other agent removed exactly one line, the output shows the wrong "
        "number for the removed line: it is one too low. Find the cause and fix it.",
        'let b = Bed::new(&[("a.txt", "1\\n2\\n3\\n4\\n")]); let v = b.version("a.txt"); b.write("a.txt", "1\\n2\\n4\\n");'
        ' let out = anchor_mcp::ops::read(&b.ws, &common::from(json!({"targets": ["a.txt"], "since": v}))).unwrap();'
        ' assert!(out.lines().any(|l| l == "-3"), "{out}");',
        yes),
    "add a feature": (
        "Add an optional parameter `max` to anchor_search: the maximum number of matching lines in the full output, over all files. "
        "Also add it to the CLI as `--max`. No limit if it is not given.",
        'let b = Bed::new(&[("a.txt", "k1\\nk2\\nk3\\n"), ("b.txt", "k4\\nk5\\n")]);'
        ' let run = |p| anchor_mcp::review::search(&b.ws, &common::from(p)).unwrap().lines().filter(|l| l.contains("|k")).count();'
        ' assert_eq!(run(json!({"pattern": "k"})), 5); assert_eq!(run(json!({"pattern": "k", "max": 2})), 2); assert_eq!(run(json!({"pattern": "k", "max": 4})), 4);'
        ' let out = std::process::Command::new(env!("CARGO_BIN_EXE_anchor")).args(["search", "k", "--max", "1"]).current_dir(b.dir.path()).output().unwrap();'
        ' assert_eq!(String::from_utf8_lossy(&out.stdout).matches("|k").count(), 1);',
        yes),
    "many edits": (
        "In src/lang.rs, replace the fields `line` and `column` of `SyntaxError` with one field `at: (usize, usize)` "
        "and update all code that uses them. Also give each `pub fn` and each `pub struct` in src/lang.rs that has no doc comment a doc comment of one line.",
        'let b = Bed::new(&[("a.rs", "fn a( {\\n")]); let d = b.ws.load(&b.ws.resolve("a.rs").unwrap()).unwrap(); let p = d.parsed().unwrap(); assert_eq!(p.errors[0].at.0, 1);',
        documented),
    # The next three need the meaning of the code.
    "equal names": (
        "Rename the function `Doc::new` to `from_raw` everywhere in this crate, with its tests. "
        "Other types also have a function `new`. They keep it.",
        'let d = anchor_mcp::doc::Doc::from_raw("a\\nb".into(), std::path::Path::new("a.txt")); assert_eq!(d.lines.len(), 2);'
        ' let _ = anchor_mcp::render::Out::new(None);',
        lambda src, tests: "Doc::new(" not in src + tests and src.count("fn new(") == 3),
    "signature": (
        "Give `Workspace::load` a second parameter `keep: bool`. With `false`, it does not add the file to the snapshots. "
        "Each call that exists now, also in the tests, passes `true`.",
        'let b = Bed::new(&[("a.txt", "a\\n")]); let p = b.ws.resolve("a.txt").unwrap(); let v = b.ws.load(&p, false).unwrap().version;'
        ' assert!(b.ws.snapshot(&p, v).is_none()); b.ws.load(&p, true).unwrap(); assert!(b.ws.snapshot(&p, v).is_some());',
        yes),
    "module": (
        "Rename the module `store` to `workspace`, with its file, everywhere in src and tests.",
        'let b = Bed::new(&[]); let _: &anchor_mcp::workspace::Workspace = &b.ws;',
        lambda src, tests: "//FILE src/store.rs" not in src and not re.search(r"\bstore::", src + tests)),
}


def fixture(d):
    os.makedirs(d)
    tar = subprocess.run(["git", "-C", ANCHOR_REPO, "archive", TAG, "src", "tests", "Cargo.toml", "Cargo.lock"], capture_output=True, check=True).stdout
    subprocess.run(["tar", "xf", "-", "-C", d], input=tar, check=True)
    path = d + "/src/render.rs"  # The bug for "find a bug".
    text = open(path).read()
    assert 'format!("-{}", o.end)' in text
    open(path, "w").write(text.replace('format!("-{}", o.end)', 'format!("-{}", o.start)'))
    open(d + "/.gitignore", "w").write("/target\n")
    git = ["git", "-C", d, "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]
    for args in (["init", "-q"], ["add", "."], ["commit", "-qm", "start"]):
        subprocess.run(git + args, check=True)


# Each worker has its own build directory, which has the dependencies after the first use.
TARGETS = queue.Queue()
for n in range(WORKERS):
    TARGETS.put(os.path.join(tempfile.gettempdir(), f"hcode-live-target-{n}"))


def text_of(d, top):
    out = ""
    for base, _, files in sorted(os.walk(f"{d}/{top}")):
        for f in sorted(files):
            path = os.path.join(base, f)
            out += f"//FILE {os.path.relpath(path, d)}\n" + open(path).read()
    return out


def grade(d, task, target):
    _, test, check = TASKS[task]
    if not check(text_of(d, "src"), text_of(d, "tests")):
        return "text check"
    open(d + "/tests/hidden.rs", "w").write(HIDDEN % test)
    # The injected bug fails this test in the other tasks.
    skip = [] if task == "find a bug" else ["--", "--skip", "delta_shows_only_changes"]
    # Cargo compares file times only. Without new times, it can use the build of a different run.
    for base, _, files in os.walk(d):
        if ".git" not in base:
            for f in files:
                os.utime(os.path.join(base, f))
    r = subprocess.run(["cargo", "test", "--offline", "-q", "--no-fail-fast"] + skip, cwd=d, capture_output=True, text=True, env={**os.environ, "CARGO_TARGET_DIR": target})
    os.remove(d + "/tests/hidden.rs")
    if r.returncode == 0:
        return "ok"
    found = re.search(r"^error.*|panicked at.*", r.stdout + r.stderr, re.M)
    return found.group()[:150] if found else "tests"


def claude(arm, prompt, target):
    cmd = ["claude", "-p", prompt + END, "--model", os.environ.get("MODEL", "sonnet"), "--setting-sources", "project", "--output-format", "stream-json", "--verbose",
           "--no-session-persistence", "--max-budget-usd", "1", "--permission-mode", "acceptEdits", "--strict-mcp-config",
           "--allowedTools", "mcp__*", "mcp__hcode", "mcp__plugin_anchor_anchor", "Read", "Edit", "Write", "Grep", "Glob", "Skill", "Bash(cargo check:*)",
           "Bash(git diff:*)", "Bash(git status:*)", "Bash(git mv:*)", "Bash(grep:*)", "Bash(rg:*)", "Bash(ls:*)", "Bash(cat:*)", "Bash(sed -n:*)", "Bash(wc:*)", "Bash(head:*)"]
    servers = {}
    if arm == "anchor":
        servers["plugin_anchor_anchor"] = {"command": "anchor", "args": ["mcp"], "alwaysLoad": True}
        cmd += ["--plugin-dir", ANCHOR_REPO + "/plugin"]
    if arm == "hcode":
        servers["hcode"] = {"command": HCODE, "args": ["mcp"], "alwaysLoad": True, "env": {"CARGO_TARGET_DIR": target}}
        cmd += ["--append-system-prompt", REMINDER]
    return cmd + ["--mcp-config", json.dumps({"mcpServers": servers})]


def parse(out):
    """The totals of a session. `failed` is the number of tool calls with an error, `rejected` the ones from `run`."""
    r = {"in": 0, "cached": 0, "out": 0, "usd": None, "units": None, "turns": 0, "tools": [], "failed": 0, "rejected": 0, "done": False}
    context = {}  # The size of the context at each request.
    for line in out.splitlines():
        try:
            m = json.loads(line)
        except ValueError:
            continue
        if m.get("type") == "assistant" and not m.get("parent_tool_use_id"):
            u = m["message"]["usage"]
            context[m["message"]["id"]] = u["input_tokens"] + u["cache_creation_input_tokens"] + u["cache_read_input_tokens"]
        content = m.get("message", {}).get("content") if isinstance(m.get("message"), dict) else None
        for b in content if isinstance(content, list) else []:
            if b["type"] == "tool_use":
                r["tools"].append(b["name"].split("__")[-1])
            if b["type"] == "tool_result":
                r["failed"] += bool(b.get("is_error"))
                r["rejected"] += "REJECTED: nothing written\n" in json.dumps(b.get("content")).replace("\\n", "\n")
        if m.get("type") == "result":
            u = m["usage"]
            r |= {"in": u["input_tokens"] + u["cache_creation_input_tokens"], "cached": u["cache_read_input_tokens"], "out": u["output_tokens"],
                  "usd": m["total_cost_usd"], "turns": m["num_turns"], "done": m["subtype"] == "success"}
    # The price in USD depends on the cache: the first session of an arm pays more for its tool texts.
    # `units` is the cost if each first request is in the cache, relative to one new input token:
    # a cache read is 0.1, a cache write is 2, and an output token is 5.
    sizes = list(context.values())
    if sizes:
        r["units"] = round(0.1 * (sizes[0] + sum(sizes[:-1])) + 2 * (sizes[-1] - sizes[0]) + 5 * r["out"])
    return r


def session(out, arm, task, rep):
    d = f"{out}/{task.replace(' ', '_')}-{arm}-{rep}"
    shutil.rmtree(d, ignore_errors=True)
    fixture(d)
    target = TARGETS.get()
    try:
        env = {**os.environ, "CARGO_TARGET_DIR": target}
        # A cold build is not a part of the measurement.
        subprocess.run(["cargo", "check", "-q", "--offline", "--all-targets"], cwd=d, env=env, capture_output=True)
        start = time.time()
        try:
            p = subprocess.run(claude(arm, TASKS[task][0], target), cwd=d, env=env, capture_output=True, text=True, timeout=600, stdin=subprocess.DEVNULL)
            log = p.stdout + p.stderr
        except subprocess.TimeoutExpired as e:
            log = (e.stdout or b"").decode()
        seconds = time.time() - start
        open(d + ".log", "w").write(log)
        return {"arm": arm, "task": task, "rep": rep, "sec": round(seconds), "grade": grade(d, task, target), **parse(log)}
    finally:
        TARGETS.put(target)


def run(out, reps, arms):
    out = os.path.abspath(out)
    os.makedirs(out, exist_ok=True)
    path, done = out + "/results.jsonl", set()
    if os.path.exists(path):
        done = {(r["arm"], r["task"], r["rep"]) for r in map(json.loads, open(path))}
    jobs = [(a, t, n) for n in range(reps) for a in arms or ARMS for t in TASKS if (a, t, n) not in done]
    random.Random(1).shuffle(jobs)
    with cf.ThreadPoolExecutor(WORKERS) as pool:
        for f in cf.as_completed([pool.submit(session, out, *j) for j in jobs]):
            r = f.result()
            open(path, "a").write(json.dumps(r) + "\n")
            print(r["arm"], "|", r["task"], r["rep"], r["grade"], f'{r["sec"]}s usd={r["usd"]} rejected={r["rejected"]}', " ".join(r["tools"]), flush=True)


def report(out):
    rows = [json.loads(l) for l in open(out + "/results.jsonl")]
    arms = [a for a in ARMS if any(r["arm"] == a for r in rows)]
    pick = lambda a, t: [r for r in rows if r["arm"] == a and r["task"] == t]
    head = lambda title: print(f"\n| {title} |", " | ".join(arms), "|\n|" + " --- |" * (len(arms) + 1))
    head("Correct results")
    for t in TASKS:
        print(f"| {t} |", " | ".join(f'{sum(r["grade"] == "ok" for r in pick(a, t))} of {len(pick(a, t))}' for a in arms), "|")
    show = {"Cost with an equal cache, in new input tokens": ("units", "{:,.0f}"), "Cost in USD, depends on the cache": ("usd", "{:.3f}"), "Tool calls": ("calls", "{:.0f}"), "Output tokens": ("out", "{:,.0f}"), "New input tokens": ("in", "{:,.0f}"),
            "Cached input tokens": ("cached", "{:,.0f}"), "Seconds": ("sec", "{:.0f}"), "Failed tool calls": ("failed", "{:.0f}"), "Rejected scripts": ("rejected", "{:.0f}")}
    for r in rows:
        r["calls"] = len(r["tools"])
    for title, (key, form) in show.items():
        head(title + ", median")
        total = {a: 0 for a in arms}
        for t in TASKS:
            cells = []
            for a in arms:
                v = [r[key] for r in pick(a, t) if r.get(key) is not None]
                m = statistics.median(v) if v else 0
                total[a] += m
                cells.append(form.format(m) + (f" ({form.format(min(v))} to {form.format(max(v))})" if v else ""))
            print(f"| {t} |", " | ".join(cells), "|")
        print("| sum of medians |", " | ".join(form.format(total[a]) for a in arms), "|")


def check():
    top = tempfile.mkdtemp()

    def one(task):
        d = f"{top}/{task.replace(' ', '_')}"
        fixture(d)
        target = TARGETS.get()
        try:
            before = grade(d, task, target)
            script = f"{ROOT}/bench/solutions/{task.replace(' ', '_')}.hc"
            r = subprocess.run([HCODE, "run", script], cwd=d, capture_output=True, text=True, env={**os.environ, "CARGO_TARGET_DIR": target})
            after = grade(d, task, target) if r.returncode == 0 else r.stderr
        finally:
            TARGETS.put(target)
        print(f"{task}: without changes: {before}. With the solution: {after}", flush=True)
        return before != "ok" and after == "ok"

    with cf.ThreadPoolExecutor(WORKERS) as pool:
        good = list(pool.map(one, TASKS))
    shutil.rmtree(top)
    sys.exit(0 if all(good) else 1)


if __name__ == "__main__":
    commands = {"check": lambda: check(), "report": lambda: report(sys.argv[2]), "run": lambda: run(sys.argv[2], int(sys.argv[3]), sys.argv[4:])}
    if len(sys.argv) < 2 or sys.argv[1] not in commands:
        sys.exit(__doc__)
    commands[sys.argv[1]]()
