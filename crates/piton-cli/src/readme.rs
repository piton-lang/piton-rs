//! The command table of README.md comes from the clap command tree.
//!
//! The test renders a table row for each visible command and compares the
//! table with the text between the markers in README.md. Thus the README and
//! the help cannot differ. Plugin commands are not in the clap tree of the
//! compiler. Their table in README.md is outside the markers.

use clap::CommandFactory;

const START: &str = "<!-- commands:start -->";
const END: &str = "<!-- commands:end -->";
const REGENERATE: &str = "PITON_BLESS=1 cargo test -p piton-cli readme_command_table";

/// The Markdown table of the commands of the compiler.
pub fn command_table(command: &clap::Command) -> String {
    let mut out = String::from("| Command | What it does |\n| --- | --- |\n");
    rows(command, "piton", &mut out);
    out
}

/// Adds one row for each visible command below `command`. A command that has
/// subcommands gives a row for each subcommand, not for itself.
fn rows(command: &clap::Command, prefix: &str, out: &mut String) {
    for sub in command.get_subcommands() {
        if sub.is_hide_set() || sub.get_name() == "help" {
            continue;
        }
        let name = format!("{prefix} {}", sub.get_name());
        if sub.has_subcommands() {
            rows(sub, &name, out);
            continue;
        }
        let mut usage = name;
        for argument in sub.get_positionals() {
            if argument.is_hide_set() {
                continue;
            }
            let value = argument
                .get_value_names()
                .and_then(|names| names.first())
                .map(|name| name.to_lowercase())
                .unwrap_or_else(|| argument.get_id().as_str().to_lowercase());
            let many = argument.get_num_args().is_some_and(|range| range.max_values() > 1);
            let dots = if many { "..." } else { "" };
            if argument.is_required_set() {
                usage.push_str(&format!(" <{value}>{dots}"));
            } else {
                usage.push_str(&format!(" [{value}]{dots}"));
            }
        }
        let about = sub.get_about().map(|about| about.to_string()).unwrap_or_default();
        out.push_str(&format!("| `{}` | {} |\n", escape(&usage), escape(&about)));
    }
}

/// A pipe ends a cell of a Markdown table. Thus a pipe in the text gets a
/// backslash.
fn escape(text: &str) -> String {
    text.replace('|', "\\|")
}

// piton: Cli.commands
#[test]
fn readme_command_table() {
    let table = command_table(&crate::Cli::command());
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md");
    let readme = std::fs::read_to_string(&path).expect("read README.md");
    let start = readme.find(START).expect("README.md has the commands:start marker") + START.len();
    let end = readme.find(END).expect("README.md has the commands:end marker");
    let current = readme[start..end].trim();
    if current == table.trim() {
        return;
    }
    if std::env::var_os("PITON_BLESS").is_some() {
        let updated = format!("{}\n{}{}", &readme[..start], table, &readme[end..]);
        std::fs::write(&path, updated).expect("write README.md");
        return;
    }
    panic!("the command table of README.md is not the same as the clap commands; run `{REGENERATE}`\n\nexpected:\n{table}");
}
