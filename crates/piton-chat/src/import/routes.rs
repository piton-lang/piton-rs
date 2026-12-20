//! The entry points that a web framework finds by the name and the place of
//! a file.
//!
//! piton: ImportAnalysis.entryPoints

const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "fallback"];

/// A framework whose files are routes, and the package that shows its use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Framework {
    SvelteKit,
    Next,
}

impl Framework {
    /// The frameworks that a manifest names as a dependency.
    pub fn of(manifest: &str) -> Vec<Framework> {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(manifest) else { return Vec::new() };
        let uses = |name: &str| ["dependencies", "devDependencies"].iter().any(|k| value[*k].get(name).is_some());
        [("@sveltejs/kit", Framework::SvelteKit), ("next", Framework::Next)].into_iter().filter(|(name, _)| uses(name)).map(|(_, f)| f).collect()
    }
}

/// An entry point: its name in the file, its line, and what it is. Without a
/// name the whole file is the entry point.
pub type Entry = (Option<String>, usize, String);

/// The exported names of a script with their lines.
fn exports(text: &str) -> Vec<(String, usize)> {
    let pattern = regex::Regex::new(r"^\s*export\s+(?:default\s+)?(?:const|let|async\s+function|function)\s+(\w+)").ok();
    text.lines().enumerate().filter_map(|(i, l)| Some((pattern.as_ref()?.captures(l)?[1].to_string(), i + 1))).collect()
}

/// The address of a directory of routes. A group in parentheses has no part
/// in it.
fn address(directory: &str) -> String {
    let parts: Vec<&str> = directory.split('/').filter(|p| !p.is_empty() && !(p.starts_with('(') && p.ends_with(')')) && !p.starts_with('@')).collect();
    format!("/{}", parts.join("/"))
}

/// The entry points of a file. `file` is relative to the part with the
/// manifest.
pub fn entries(framework: Framework, file: &str, text: &str) -> Vec<Entry> {
    let (directory, name) = file.rsplit_once('/').unwrap_or(("", file));
    let (stem, _) = name.split_once('.').unwrap_or((name, ""));
    let script = ["ts", "js", "tsx", "jsx"].iter().any(|e| name.rsplit('.').next() == Some(e));
    let named = |known: &dyn Fn(&str) -> Option<String>| -> Vec<Entry> { exports(text).into_iter().filter_map(|(n, line)| known(&n).map(|what| (Some(n), line, what))).collect() };
    let page = |what: String| vec![(None, 1, what)];
    match framework {
        Framework::SvelteKit => {
            if directory == "src" && name.starts_with("hooks.") && script {
                return named(&|n| matches!(n, "handle" | "handleFetch" | "handleError" | "init" | "reroute").then(|| "hook of each request".into()));
            }
            let Some(route) = format!("{directory}/").strip_prefix("src/routes/").map(address) else { return Vec::new() };
            match stem {
                "+page" if name.ends_with(".svelte") => page(format!("page {route}")),
                "+layout" if name.ends_with(".svelte") => page(format!("layout of the pages from {route}")),
                "+error" => page(format!("error page from {route}")),
                "+server" if script => named(&|n| METHODS.contains(&n).then(|| format!("endpoint {n} {route}"))),
                "+page" | "+layout" if script => named(&|n| match n {
                    "load" => Some(format!("data of {route}")),
                    "actions" => Some(format!("form actions of {route}")),
                    _ => None,
                }),
                _ => Vec::new(),
            }
        }
        Framework::Next => {
            let inner = format!("{directory}/");
            let inner = inner.strip_prefix("src/").unwrap_or(&inner);
            if let Some(route) = inner.strip_prefix("app/").map(address) {
                return match stem {
                    "page" if script => page(format!("page {route}")),
                    "layout" if script => page(format!("layout of the pages from {route}")),
                    "route" if script => named(&|n| METHODS.contains(&n).then(|| format!("endpoint {n} {route}"))),
                    _ => Vec::new(),
                };
            }
            let Some(route) = inner.strip_prefix("pages/").filter(|_| script && !stem.starts_with('_')) else { return Vec::new() };
            let route = address(&format!("{route}{}", if stem == "index" { "" } else { stem }));
            page(format!("{} {route}", if route.starts_with("/api/") { "endpoint" } else { "page" }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_of_a_framework_are_entry_points() {
        let found = |f, file: &str, text: &str| entries(f, file, text).into_iter().map(|(n, l, w)| format!("{} {l} {w}", n.unwrap_or_default())).collect::<Vec<_>>();
        assert_eq!(Framework::of(r#"{"devDependencies": {"@sveltejs/kit": "2"}}"#), [Framework::SvelteKit]);
        assert!(Framework::of(r#"{"dependencies": {"express": "5"}}"#).is_empty() && Framework::of("no json").is_empty());
        let kit = Framework::SvelteKit;
        assert_eq!(found(kit, "src/routes/(app)/notes/[id]/+page.svelte", ""), [" 1 page /notes/[id]"]);
        assert_eq!(found(kit, "src/routes/+page.server.ts", "const a = 1;\nexport const load = async () => ({});\nexport const actions = {\n};\n"), ["load 2 data of /", "actions 3 form actions of /"]);
        assert_eq!(found(kit, "src/routes/api/notes/+server.ts", "export const GET = () => 1;\nexport async function POST() {}\nexport const helper = 1;\n"), ["GET 1 endpoint GET /api/notes", "POST 2 endpoint POST /api/notes"]);
        assert_eq!(found(kit, "src/hooks.server.ts", "export const handle = sequence(a, b);\n"), ["handle 1 hook of each request"]);
        assert!(found(kit, "src/lib/Page.svelte", "").is_empty());
        assert_eq!(found(Framework::Next, "src/app/notes/page.tsx", ""), [" 1 page /notes"]);
        assert_eq!(found(Framework::Next, "app/api/notes/route.ts", "export async function GET() {}"), ["GET 1 endpoint GET /api/notes"]);
        assert_eq!(found(Framework::Next, "pages/api/notes/index.ts", ""), [" 1 endpoint /api/notes"]);
    }
}
