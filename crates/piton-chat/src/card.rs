//! The project card: a short, deterministic orientation for the model.
//!
//! The card holds facts that stay the same for a session. These are the
//! root, the platform, the languages and toolchains, and the manifests. The
//! card also gives the top-level entries and the possible entry points. It
//! gives the commands that the project declares and the checks that the
//! harness infers. It names the Piton specifications and instruction files. It goes into the system prompt, so the provider can cache it.
//!
//! Facts that change during a session, such as the git status and the
//! date, are not in the card. They go into a session note of the first
//! message (see [`session_facts`]).
//!
//! The card never runs project code and never reads environment values.
//! Declared commands come from manifests; inferred checks are labelled as
//! inferred.

use std::collections::BTreeMap;
use std::path::Path;

/// The most files that the language count walks.
const WALK_LIMIT: usize = 6000;

/// Manifests, with the toolchain that each one shows.
const MANIFESTS: &[(&str, &str)] = &[
    ("Cargo.toml", "Rust (cargo)"),
    ("package.json", "JavaScript/TypeScript (npm)"),
    ("pnpm-workspace.yaml", "pnpm workspace"),
    ("pyproject.toml", "Python"),
    ("setup.py", "Python"),
    ("requirements.txt", "Python"),
    ("go.mod", "Go"),
    ("pom.xml", "Java (Maven)"),
    ("build.gradle", "Java/Kotlin (Gradle)"),
    ("build.gradle.kts", "Kotlin (Gradle)"),
    ("Gemfile", "Ruby"),
    ("composer.json", "PHP"),
    ("mix.exs", "Elixir"),
    ("CMakeLists.txt", "C/C++ (CMake)"),
    ("Makefile", "make"),
    ("justfile", "just"),
    ("deno.json", "Deno"),
    ("flake.nix", "Nix"),
    ("piton.config.pi", "Piton"),
];

const ENTRY_POINTS: &[&str] = &[
    "src/main.rs", "src/lib.rs", "main.go", "cmd", "src/index.ts", "src/index.tsx", "src/main.ts", "index.ts", "index.js",
    "src/index.js", "app.py", "main.py", "manage.py", "src/main.py", "src/App.tsx", "spec/index.pi",
];

fn language(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "rs" => "Rust",
        "ts" | "tsx" | "mts" | "cts" => "TypeScript",
        "js" | "jsx" | "mjs" | "cjs" => "JavaScript",
        "py" => "Python",
        "go" => "Go",
        "java" => "Java",
        "kt" | "kts" => "Kotlin",
        "rb" => "Ruby",
        "php" => "PHP",
        "c" | "h" => "C",
        "cc" | "cpp" | "hpp" | "cxx" => "C++",
        "cs" => "C#",
        "swift" => "Swift",
        "ex" | "exs" => "Elixir",
        "pi" => "Piton",
        "sh" | "bash" => "Shell",
        "lua" => "Lua",
        "zig" => "Zig",
        "scala" => "Scala",
        "dart" => "Dart",
        "vue" => "Vue",
        "svelte" => "Svelte",
        _ => return None,
    })
}

/// The facts of a project, for the card and for the settings view.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub languages: Vec<(String, usize)>,
    pub files_counted: usize,
    pub truncated: bool,
    pub manifests: Vec<(String, String)>,
    pub top_level: Vec<String>,
    pub top_level_more: usize,
    pub entry_points: Vec<String>,
    /// Commands that a manifest declares: (command, where).
    pub declared: Vec<(String, String)>,
    /// Checks that the toolchain suggests. The project does not declare
    /// them.
    pub inferred: Vec<String>,
    pub cargo_members: Option<usize>,
}

pub fn facts(root: &Path) -> Facts {
    let mut facts = Facts::default();
    let walk = piton_source::walk::Walk::new(root).limit(WALK_LIMIT).files();
    facts.files_counted = walk.files.len();
    facts.truncated = walk.truncated;
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for file in &walk.files {
        if let Some(name) = file.extension().and_then(|e| e.to_str()).and_then(language) {
            *counts.entry(name).or_default() += 1;
        }
    }
    let mut languages: Vec<(String, usize)> = counts.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    languages.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    languages.truncate(6);
    facts.languages = languages;
    for (name, kind) in MANIFESTS {
        if root.join(name).is_file() {
            facts.manifests.push((name.to_string(), kind.to_string()));
        }
    }
    let (entries, _) = piton_source::walk::list(root, root, 200);
    let shown: Vec<String> = entries.iter().filter(|e| !e.contains("(skipped")).cloned().collect();
    facts.top_level_more = shown.len().saturating_sub(30);
    facts.top_level = shown.into_iter().take(30).collect();
    for entry in ENTRY_POINTS {
        if root.join(entry).exists() {
            facts.entry_points.push(entry.to_string());
        }
    }
    commands(root, &mut facts);
    facts
}

fn commands(root: &Path, facts: &mut Facts) {
    if let Ok(text) = std::fs::read_to_string(root.join("Cargo.toml")) {
        if let Ok(value) = text.parse::<toml::Table>() {
            if let Some(members) = value.get("workspace").and_then(|w| w.get("members")).and_then(|m| m.as_array()) {
                facts.cargo_members = Some(members.len());
            }
        }
        facts.inferred.extend(["cargo check", "cargo test", "cargo clippy"].map(str::to_string));
    }
    if let Ok(text) = std::fs::read_to_string(root.join("package.json")) {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
            let runner = if root.join("pnpm-lock.yaml").is_file() {
                "pnpm"
            } else if root.join("yarn.lock").is_file() {
                "yarn"
            } else if root.join("bun.lockb").is_file() || root.join("bun.lock").is_file() {
                "bun"
            } else {
                "npm"
            };
            if let Some(scripts) = value.get("scripts").and_then(|s| s.as_object()) {
                for name in scripts.keys().take(14) {
                    let command = match (runner, name.as_str()) {
                        ("npm", "test" | "start") => format!("npm {name}"),
                        ("npm", _) => format!("npm run {name}"),
                        _ => format!("{runner} {name}"),
                    };
                    facts.declared.push((command, "package.json scripts".into()));
                }
            }
        }
    }
    for (file, runner) in [("Makefile", "make"), ("makefile", "make"), ("justfile", "just"), ("Justfile", "just")] {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        let mut found = 0;
        for line in text.lines() {
            if found >= 12 {
                break;
            }
            let Some((target, rest)) = line.split_once(':') else { continue };
            if line.starts_with(char::is_whitespace) || rest.starts_with('=') || target.contains(['$', '%', '.', ' ', '=']) || target.is_empty() {
                continue;
            }
            facts.declared.push((format!("{runner} {target}"), file.to_string()));
            found += 1;
        }
    }
    if root.join("go.mod").is_file() {
        facts.inferred.extend(["go build ./...", "go test ./...", "go vet ./..."].map(str::to_string));
    }
    if root.join("pyproject.toml").is_file() || root.join("setup.py").is_file() {
        facts.inferred.push("pytest".into());
    }
    if root.join("tsconfig.json").is_file() && !facts.declared.iter().any(|(c, _)| c.contains("typecheck") || c.contains("tsc")) {
        facts.inferred.push("npx tsc --noEmit".into());
    }
    if root.join("piton.config.pi").is_file() {
        facts.inferred.push("piton check".into());
    }
}

/// The card text. `instructions` lists the instruction files: the root
/// files in the prompt and the scoped files that load later.
pub fn card(root: &Path, facts: &Facts, specs: bool, instructions: &[String]) -> String {
    let mut out = String::new();
    out.push_str(&format!("Root: {}\n", root.display()));
    let shell = std::env::var("SHELL").ok().map(|s| format!("; your shell is {s}")).unwrap_or_default();
    out.push_str(&format!("Platform: {} {}; commands run with sh{shell}\n", std::env::consts::OS, std::env::consts::ARCH));
    if !facts.languages.is_empty() {
        let list: Vec<String> = facts.languages.iter().map(|(name, count)| format!("{name} ({count})")).collect();
        let note = if facts.truncated { format!(", counted in the first {} files", facts.files_counted) } else { String::new() };
        out.push_str(&format!("Languages by file count: {}{note}\n", list.join(", ")));
    }
    if !facts.manifests.is_empty() {
        let list: Vec<String> = facts
            .manifests
            .iter()
            .map(|(file, kind)| match (file.as_str(), facts.cargo_members) {
                ("Cargo.toml", Some(n)) => format!("{file} (workspace, {n} members)"),
                _ => format!("{file} ({kind})"),
            })
            .collect();
        out.push_str(&format!("Manifests: {}\n", list.join(", ")));
    }
    if !facts.top_level.is_empty() {
        let more = if facts.top_level_more > 0 { format!(", and {} more", facts.top_level_more) } else { String::new() };
        out.push_str(&format!("Top level: {}{more}\n", facts.top_level.join(" ")));
    }
    if !facts.entry_points.is_empty() {
        out.push_str(&format!("Likely entry points: {}\n", facts.entry_points.join(", ")));
    }
    if !facts.declared.is_empty() {
        let mut by_source: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (command, source) in &facts.declared {
            by_source.entry(source.as_str()).or_default().push(command.as_str());
        }
        for (source, commands) in by_source {
            out.push_str(&format!("Declared commands ({source}): {}\n", commands.join(", ")));
        }
    }
    if !facts.inferred.is_empty() {
        out.push_str(&format!("Checks the toolchain suggests (inferred, not declared): {}\n", facts.inferred.join(", ")));
    }
    if specs {
        out.push_str("Piton specifications: yes\n");
    }
    if !instructions.is_empty() {
        out.push_str(&format!("Instruction files: {}\n", instructions.join("; ")));
    }
    out.trim_end().to_string()
}

/// Facts that change during a session: the date and the git state. They
/// go into a session note, not into the system prompt.
pub fn session_facts(root: &Path) -> Option<String> {
    let date = crate::session::now();
    let mut parts = vec![format!("today is {}", &date[..10])];
    if root.join(".git").exists() {
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(root)
                .args(args)
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        };
        if let Some(branch) = git(&["rev-parse", "--abbrev-ref", "HEAD"]) {
            parts.push(format!("git branch {}", branch.trim()));
        }
        if let Some(status) = git(&["status", "--porcelain=v1", "--untracked-files=normal"]) {
            let lines: Vec<&str> = status.lines().collect();
            let untracked = lines.iter().filter(|l| l.starts_with("??")).count();
            let changed = lines.len() - untracked;
            if lines.is_empty() {
                parts.push("the working tree is clean".into());
            } else {
                let mut shown: Vec<String> = lines.iter().take(8).map(|l| l.get(3..).unwrap_or(l).to_string()).collect();
                if lines.len() > 8 {
                    shown.push(format!("{} more", lines.len() - 8));
                }
                parts.push(format!(
                    "{changed} changed and {untracked} untracked paths before this session ({}); those changes are the user's",
                    shown.join(", ")
                ));
            }
        }
    }
    if let Some(display) = display_facts() {
        parts.push(display);
    }
    Some(parts.join("; "))
}

/// The screen tools that the display facts name when they are on PATH.
const SCREEN_TOOLS: &[&str] = &["olo-screen", "grim", "import", "scrot", "xdotool", "ydotool", "wtype"];

// piton: ExecutionReliability.optional
/// The display and the screen tools of the harness, learned without a
/// command. None when there is no display.
pub fn display_facts() -> Option<String> {
    display_facts_from(|name| std::env::var_os(name))
}

/// The display facts from the variables that `lookup` gives.
pub fn display_facts_from(lookup: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<String> {
    let mut displays = Vec::new();
    for name in ["WAYLAND_DISPLAY", "DISPLAY", "OLO_SESSION"] {
        if let Some(value) = lookup(name).filter(|v| !v.is_empty()) {
            displays.push(format!("{name}={}", value.to_string_lossy()));
        }
    }
    if displays.is_empty() {
        return None;
    }
    let path = lookup("PATH")?;
    let tools: Vec<&str> = SCREEN_TOOLS.iter().copied().filter(|t| std::env::split_paths(&path).any(|d| d.join(t).is_file())).collect();
    let tools = if tools.is_empty() { "no screen tool on PATH".to_string() } else { format!("screen tools on PATH: {}", tools.join(", ")) };
    Some(format!("display {} ({tools}); a capture can wait until you need it", displays.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_of_a_small_crate() {
        let root = std::env::temp_dir().join(format!("piton-chat-card-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        std::fs::write(root.join("src/lib.rs"), "pub fn x() {}\n").unwrap();
        std::fs::write(root.join("Makefile"), "build:\n\tcargo build\nFOO := 1\n.PHONY: build\n").unwrap();
        let facts = facts(&root);
        let text = card(&root, &facts, false, &[]);
        assert!(text.contains("Languages by file count: Rust (1)"), "{text}");
        assert!(text.contains("Manifests: Cargo.toml (Rust (cargo)), Makefile (make)"), "{text}");
        assert!(text.contains("Declared commands (Makefile): make build"), "{text}");
        assert!(text.contains("(inferred, not declared): cargo check"), "{text}");
        assert!(text.contains("Likely entry points: src/lib.rs"), "{text}");
        assert!(!text.contains("FOO"));
    }
}
