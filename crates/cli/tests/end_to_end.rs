//! Runs the real `brain` program against a throwaway home folder.
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

struct Env(PathBuf);

impl Env {
    fn new(name: &str) -> Env {
        let root = std::env::temp_dir().join(format!("brain-test-{name}-{}", std::process::id()));
        _ = fs::remove_dir_all(&root);
        let e = Env(root);
        e.put("dev/.brain/RULES.md", "# Rules\n\nCommit only when asked.\n");
        e.put("dev/.brain/global/about.md", "# About\n\nPrefers zebra stripes.\n");
        e.put("dev/.brain/work/shop/notes/deploy.md", "# Deploy\n\nThe walrus server runs nightly.\n");
        e.put("dev/.brain/personal/blog/notes/theme.md", "# Theme\n\nThe penguin theme is final.\n");
        for p in ["work/shop", "personal/blog"] {
            e.put(&format!("dev/{p}/README.md"), "# Readme\n\nIguana documentation.\n");
            e.put(&format!("dev/{p}/.gitignore"), "private/\n.env\n");
            e.put(&format!("dev/{p}/private/secret.md"), "# Hidden\n\nnarwhal\n");
            e.git(p, &["init", "-q", "-b", "main"]);
            e.git(p, &["add", "."]);
            e.git(p, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "Add flamingo support"]);
        }
        e
    }
    fn put(&self, path: &str, text: &str) {
        let p = self.0.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    fn git(&self, project: &str, args: &[&str]) {
        assert!(Command::new("git").arg("-C").arg(self.0.join("dev").join(project)).args(args).status().unwrap().success());
    }
    fn cmd(&self, cwd: &str) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_brain"));
        c.env("BRAIN_HOME", &self.0).current_dir(self.0.join(cwd));
        c
    }
    fn run(&self, args: &[&str]) -> String {
        let o = self.cmd("dev").args(args).output().unwrap();
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap()
    }
    /// Sends tool calls the way an agent does; returns each reply as (text, failed).
    fn mcp(&self, cwd: &str, calls: &[(&str, Value)]) -> Vec<(String, bool)> {
        let mut p = self.cmd(cwd).arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut i = p.stdin.take().unwrap();
        writeln!(i, "{}", json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18"}})).unwrap();
        writeln!(i, "{}", json!({"jsonrpc":"2.0","method":"notifications/initialized"})).unwrap();
        for (n, (name, a)) in calls.iter().enumerate() {
            writeln!(i, "{}", json!({"jsonrpc":"2.0","id":n + 1,"method":"tools/call","params":{"name":name,"arguments":a}})).unwrap();
        }
        drop(i);
        let out = String::from_utf8(p.wait_with_output().unwrap().stdout).unwrap();
        let replies: Vec<Value> = out.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(replies.len(), calls.len() + 1, "one reply per request, none for the notification");
        assert_eq!(replies[0]["result"]["serverInfo"]["name"], "brain");
        replies[1..].iter().map(|r| (r["result"]["content"][0]["text"].as_str().unwrap().to_string(), r["result"]["isError"] == true)).collect()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn work_and_personal_stay_apart() {
    let e = Env::new("areas");
    e.run(&["reindex"]);
    let find = |cwd: &str, q: &str| e.mcp(cwd, &[("brain_search", json!({"query":q}))]).remove(0);

    assert!(find("dev/work/shop", "walrus").0.contains("Deploy"));
    assert!(find("dev/work/shop", "penguin").0.contains("Nothing"));
    assert!(find("dev/personal/blog", "penguin").0.contains("Theme"));
    assert!(find("dev/personal/blog", "walrus").0.contains("Nothing"));
    for cwd in ["dev/work/shop", "dev/personal/blog"] {
        assert!(find(cwd, "zebra").0.contains("About"), "global notes are shared");
        assert!(find(cwd, "narwhal").0.contains("Nothing"), "git-ignored files stay out");
    }

    // Asking for the other side by name, by project or by id doesn't work either.
    let id = |hit: &str| hit.split("[id ").nth(1).unwrap().split(']').next().unwrap().parse::<i64>().unwrap();
    let work_note = id(&find("dev/work/shop", "walrus").0);
    let r = e.mcp(
        "dev/personal/blog",
        &[
            ("brain_search", json!({"query":"walrus","area":"work"})),
            ("brain_context", json!({"project":"shop"})),
            ("brain_read", json!({"id":work_note})),
            ("brain_read", json!({"id":work_note,"area":"work"})),
            ("brain_handoff", json!({"project":"shop","title":"x","body":"y"})),
            ("brain_handoff", json!({"project":"../../work/shop","title":"x","body":"y"})),
        ],
    );
    for (text, failed) in r {
        assert!(failed, "should have been refused: {text}");
        assert!(!text.contains("walrus server"));
    }

    // Outside both folders, the agent has to choose one.
    let r = e.mcp("dev", &[("brain_search", json!({"query":"walrus"})), ("brain_search", json!({"query":"walrus","area":"work"})), ("brain_read", json!({"id":work_note}))]);
    assert!(r[0].1 && !r[1].1 && r[1].0.contains("Deploy") && r[2].1);
}

#[test]
fn agents_can_hand_over() {
    let e = Env::new("handoff");
    e.run(&["reindex"]);
    let key = format!("sk-or-v1-{}", "aB3dE5gH7jK9mN1pQ3sT5vW7");
    let w = e.mcp(
        "dev/personal/blog",
        &[
            ("brain_handoff", json!({"title":"Half done","body":format!("Next: fix the ocelot page. Key {key}")})),
            ("brain_save_note", json!({"title":"Fonts","body":"Uses Inter."})),
            ("brain_save_note", json!({"title":"Fonts","body":"Uses Geist."})),
            ("brain_save_note", json!({"title":"Fonts","body":"Uses Geist.","replace":true})),
            ("brain_save_note", json!({"title":"","body":"x"})),
        ],
    );
    assert!(!w[0].1 && w[0].0.contains("masked"), "{}", w[0].0);
    assert_eq!([w[1].1, w[2].1, w[3].1, w[4].1], [false, true, false, true]);

    let c = e.mcp("dev/personal/blog", &[("brain_context", json!({}))]).remove(0).0;
    for want in ["ocelot", "[REDACTED]", "Fonts", "Add flamingo support", "Branch: main", "About"] {
        assert!(c.contains(want), "missing {want}: {c}");
    }
    assert!(!c.contains(&key) && !c.contains("shop"));

    // The replaced note is still in history.
    let old = fs::read_dir(e.0.join("dev/.brain/.history/personal/blog/notes")).unwrap().count();
    assert_eq!(old, 1);
}

#[test]
fn live_sessions_are_followed() {
    let e = Env::new("live");
    let blog = e.0.canonicalize().unwrap().join("dev/personal/blog");
    let say = |who: &str, text: &str, cwd: &Path| format!("{}\n", json!({"type":who,"cwd":cwd,"message":{"role":who,"content":[{"type":"text","text":text},{"type":"tool_use","input":"toucan"}]}}));
    let log = ".claude/projects/x/s1.jsonl";
    e.put(log, &say("user", "Fix the manatee bug", &blog));
    e.put(".claude/projects/y/s2.jsonl", &say("user", "platypus outside", Path::new("/tmp")));
    e.run(&["reindex"]);
    assert!(e.run(&["search", "manatee"]).contains("personal/blog  session"));
    assert!(e.run(&["search", "platypus"]).is_empty(), "sessions outside both folders are not read");
    assert!(e.run(&["search", "toucan"]).is_empty(), "tool calls are left out");

    // Only the new, finished lines are added.
    let mut f = fs::OpenOptions::new().append(true).open(e.0.join(log)).unwrap();
    write!(f, "{}{{\"type\":\"user\",\"half", say("assistant", "Fixed the axolotl part", &blog)).unwrap();
    e.run(&["reindex"]);
    assert_eq!(e.run(&["search", "axolotl"]).matches("session").count(), 1);
    assert_eq!(e.run(&["search", "manatee"]).matches("session").count(), 1);
    fs::remove_file(e.0.join(log)).unwrap();
    e.run(&["reindex"]);
    assert!(e.run(&["search", "manatee"]).contains("session"), "a deleted log stays searchable");
}

#[test]
fn service_notices_changes() {
    let e = Env::new("service");
    let mut s = e.cmd("dev").arg("serve").spawn().unwrap();
    let wait = |q: &str, want: bool| {
        let t = Instant::now();
        while e.run(&["search", q]).is_empty() == want {
            assert!(t.elapsed() < Duration::from_secs(15), "{q}: still {}", if want { "missing" } else { "there" });
            sleep(Duration::from_millis(200));
        }
    };
    wait("walrus", true);
    e.put("dev/.brain/global/new.md", "# New\n\nchinchilla\n");
    e.put("dev/personal/blog/docs/guide.md", "# Guide\n\ncapybara\n");
    e.put("dev/personal/fresh/README.md", "# Fresh\n\nbinturong\n");
    e.git("personal/fresh", &["init", "-q"]);
    for q in ["chinchilla", "capybara", "binturong"] {
        wait(q, true);
    }
    fs::remove_file(e.0.join("dev/.brain/global/new.md")).unwrap();
    wait("chinchilla", false);
    let second = e.cmd("dev").arg("serve").output().unwrap();
    assert!(!second.status.success(), "only one service at a time");
    s.kill().unwrap();
    s.wait().unwrap();
}

#[test]
fn folders_can_be_moved() {
    let e = Env::new("folders");
    e.put("code/acme/api/README.md", "# Api\n\naxolotl\n");
    e.git("../code/acme/api", &["init", "-q"]);
    let (dev, app) = (e.0.canonicalize().unwrap().join("code"), e.0.join("Library/Application Support/brain"));
    let brain = |args: &[&str]| e.cmd("dev").args(args).output().unwrap();
    let said = |o: std::process::Output| (o.status.success(), String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned());

    let (ok, text) = said(brain(&["folders", "work", dev.join("acme").to_str().unwrap()]));
    assert!(ok && text.contains("~/code/acme") && text.contains("~/dev/personal"), "{text}");
    assert!(brain(&["reindex"]).status.success());
    let (_, found) = said(brain(&["search", "axolotl"]));
    assert!(found.contains("work/api"), "{found}");

    // One inside another, or the whole home folder, would mix up what belongs where.
    for bad in ["code/acme/mine", "."] {
        let (ok, text) = said(brain(&["folders", "personal", e.0.join(bad).to_str().unwrap()]));
        assert!(!ok, "{bad}: {text}");
    }
    assert!(!fs::read_to_string(app.join("folders.json")).unwrap().contains("personal"));

    // A damaged setting stops it, so it never indexes the wrong folders.
    fs::write(app.join("folders.json"), "{ nope").unwrap();
    let (ok, text) = said(brain(&["reindex"]));
    assert!(!ok && text.contains("folders.json"), "{text}");
}
