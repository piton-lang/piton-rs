//! The Piton command-line compiler.

mod commands;
mod config_edit;
mod packages;
mod project;
mod render;
mod report;
mod style;
mod diff;
mod inspection;
mod plugins;
#[cfg(test)]
mod readme;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};

/// The exit codes of all commands. Success is 0. Reported errors are 1.
pub const EXIT_SUCCESS: u8 = 0;
pub const EXIT_ERRORS: u8 = 1;

/// The version that `piton --version` shows, for example `0.2.562`. The edge
/// workflow publishes this commit with this version. `build.rs` calculates it.
pub const VERSION: &str = env!("PITON_BUILD_VERSION");

#[derive(Parser)]
#[command(
    name = "piton",
    version = VERSION,
    about = "Compile Piton sources into agent guidance and structured data",
    long_about = "The Piton compiler turns declarative Piton sources into JSON, YAML, or \
Markdown, and compiles Belay projects into the artifacts agentic coding tools read."
)]
#[command(args_conflicts_with_subcommands = true, arg_required_else_help = true)]
struct Cli {
    /// Replace this piton with the latest release, and show the old and new
    /// versions. This is not `piton tether --reinstall`. That command
    /// reinstalls packages
    #[arg(long)]
    update: bool,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Build the project with the configuration in piton.config.pi; `--dry-run` reports without writing
    Build {
        /// Path to a piton.config.pi file
        config: Option<PathBuf>,
        /// Report the files that the build will write. Do not write them
        #[arg(long)]
        dry_run: bool,
    },

    /// Validate syntax, imports, references, types, inheritance, composition, exports and circular dependencies; exit 1 on any error
    Check {
        /// Optional file, directory, or glob. The default is the project.
        /// When there is no piton.config.pi, the default is all .pi files
        /// below the current directory
        paths: Vec<PathBuf>,
        /// Output form: text or json. Json prints the diagnostics as one
        /// object on stdout
        #[arg(long, default_value = "text", value_parser = ["text", "json"])]
        format: String,
    },

    /// Print the output of one file, or write the output of a glob with `--write`; `--renderer json|yaml|markdown`
    ///
    /// For a single file, the compiled result goes to stdout. A glob path
    /// must have --write. Many results cannot use the same stream.
    Compile {
        /// File or glob
        path: String,
        /// Renderer: json, yaml, or markdown
        #[arg(long, default_value = "json")]
        renderer: String,
        /// Write each result next to its input, with the extension of the
        /// renderer
        #[arg(long)]
        write: bool,
        /// Put the result together with its source files. A build tool can
        /// then watch these files
        #[arg(long)]
        dependencies: bool,
    },

    /// Apply the canonical format; `--check` reports without writing, and `piton format -` formats stdin to stdout
    Format {
        /// File or glob. The default is the project. `-` reads the source from
        /// stdin and writes the formatted text to stdout
        path: Option<String>,
        /// Only check the files and report problems. Do not write
        #[arg(long)]
        check: bool,
    },

    /// Count the total, code, comment and blank lines of each Piton file, for specific files or the project
    Loc {
        /// Optional file, directory, or glob. The default is the project
        paths: Vec<PathBuf>,
    },

    /// Run the Piton language server over stdio
    Lsp {
        /// Use stdin and stdout. This is the only transport. Thus this flag
        /// changes nothing. Many language clients of editors send it. Thus
        /// the server accepts it.
        #[arg(long, hide = true)]
        stdio: bool,
    },

    /// Report the reachable anchors with their depth and path, and what is unreachable; `--no-paths` and `--no-unreachable` trim the report
    ///
    /// Analyzes which parts of the specbase are reachable from specific
    /// files, anchors, or the project.
    Reach {
        /// Optional file, glob, or anchor at the start. The default is the
        /// entry of the project
        targets: Vec<String>,
        /// Do not list the unreachable parts
        #[arg(long = "no-unreachable")]
        no_unreachable: bool,
        /// Do not show the path to each reachable anchor
        #[arg(long = "no-paths")]
        no_paths: bool,
        /// Also examine the installed packages below tethers/. By default,
        /// reach does not examine them
        #[arg(long = "include-tethers")]
        include_tethers: bool,
        /// Output form: text or json. Json prints only the unreachable
        /// parts, as one JSON object for a program
        #[arg(long, value_parser = ["text", "json"])]
        format: Option<String>,
        /// The same as `--format json`. It stays for compatibility
        #[arg(long, hide = true, conflicts_with = "format")]
        json: bool,
    },

    /// List the plugins of the project, their commands, and their permissions
    Plugins,

    /// Delete an installed package and drop it from `dependencies`; refuse when it was edited or something still imports it
    Remove {
        /// Name of the package to remove
        package: String,
    },

    /// Print what one anchor, property or variable depends on, as one Markdown document; the target is `file.pi#Anchor`, `file.pi#Anchor.property` or a bare name
    ///
    /// Follows the anchors that the target extends, reads, refers to, and
    /// embeds. Also follows the names in its types. It follows them
    /// transitively. It prints the result as one Markdown document. This
    /// document is the context that is necessary to implement the target.
    Slice {
        /// `file.pi#Anchor`, `file.pi#Anchor.property`, or a bare name to
        /// find in the project
        target: String,
    },

    /// Show what a declaration is: its properties, `--resolved` values, `--explain` provenance and `--compiled` output; an ambiguous name lists its matches
    ///
    /// Without --resolved, shows what the declaration writes itself. With
    /// --resolved, shows each resolved property and where it comes from:
    /// declared, inherited, or an override.
    Query {
        /// A name, `Name.property`, or a key such as `spec/ui.pi#Button`
        target: String,
        /// Show only this property
        #[arg(long)]
        property: Option<String>,
        /// Show the resolved properties with their provenance
        #[arg(long)]
        resolved: bool,
        /// Explain why each property resolves as it does
        #[arg(long)]
        explain: bool,
        /// Also show the compiled Markdown
        #[arg(long)]
        compiled: bool,
        /// Output form: text, markdown or json
        #[arg(long)]
        format: Option<String>,
    },

    /// List the declarations of the project; `--kind`, `--path`, `--packages`, `--limit`
    List {
        /// Only this keyword, or the descendants of this anchor
        #[arg(long)]
        kind: Option<String>,
        /// Only keys below this path, for example spec/ui/
        #[arg(long)]
        path: Option<String>,
        /// Also list installed and bundled packages
        #[arg(long)]
        packages: bool,
        /// Do not list abstract anchors
        #[arg(long = "no-abstract")]
        no_abstract: bool,
        #[arg(long, default_value_t = 200)]
        limit: usize,
        /// Output form: text, markdown or json
        #[arg(long)]
        format: Option<String>,
    },

    /// Search the specification by name and prose, ranked
    Search {
        query: String,
        #[arg(long, default_value_t = 20)]
        limit: usize,
        /// Output form: text, markdown or json
        #[arg(long)]
        format: Option<String>,
    },

    /// Show the declarations that refer to, embed, read or extend a target directly: `piton dependents --depth 1`
    References {
        target: String,
        /// Output form: text, markdown or json
        #[arg(long)]
        format: Option<String>,
    },

    /// Show what a declaration depends on, transitively; `--depth`, `--relation`
    Dependencies {
        target: String,
        #[arg(long, default_value_t = 1)]
        depth: usize,
        /// Follow only these relations: inherits, constrains, reads,
        /// references, composes
        #[arg(long = "relation")]
        relations: Vec<String>,
        /// Output form: text, markdown or json
        #[arg(long)]
        format: Option<String>,
    },

    /// Show what depends on a declaration, transitively; `--depth`, `--relation`
    Dependents {
        target: String,
        #[arg(long, default_value_t = 1)]
        depth: usize,
        /// Follow only these relations: inherits, constrains, reads,
        /// references, composes
        #[arg(long = "relation")]
        relations: Vec<String>,
        /// Output form: text, markdown or json
        #[arg(long)]
        format: Option<String>,
    },

    /// Compile one bounded Markdown document for an agent: the targets, then dependencies, dependents, associated source and recent changes; omissions are listed
    ///
    /// Without targets, gives an overview of the project. The output states
    /// what it leaves out.
    Context {
        targets: Vec<String>,
        /// overview, declaration, resolved or full
        #[arg(long, default_value = "resolved")]
        detail: String,
        /// How many relation steps to related declarations
        #[arg(long, default_value_t = 1)]
        depth: usize,
        /// Do not list the dependents
        #[arg(long = "no-dependents")]
        no_dependents: bool,
        /// Do not show implementation associations
        #[arg(long = "no-implementation")]
        no_implementation: bool,
        /// Include outlines and source of associated code
        #[arg(long)]
        source: bool,
        /// Show changes since `baseline`, a git revision, or `none`
        #[arg(long)]
        changes: Option<String>,
        /// Keys that the reader has already. They are not repeated
        #[arg(long)]
        known: Vec<String>,
        #[arg(long = "max-bytes", default_value_t = 24_000)]
        max_bytes: usize,
    },

    /// Show the structural diff of two states (working tree, git revision, directory or `baseline`) with its impact; never checks anything out
    ///
    /// `piton diff` compares HEAD with the working tree. `piton diff main`
    /// compares a revision with the working tree. `piton diff v1 v2`
    /// compares two revisions. A directory can take the place of a
    /// revision. No checkout happens.
    Diff {
        from: Option<String>,
        to: Option<String>,
        /// Compare the implementation baseline with the working tree
        #[arg(long)]
        baseline: bool,
        /// Do not show the impact on dependent declarations
        #[arg(long = "no-impact")]
        no_impact: bool,
        /// Show values before and after
        #[arg(long)]
        detail: bool,
        /// Output form: text, markdown or json
        #[arg(long)]
        format: Option<String>,
    },

    /// The same as `piton baseline status`. It stays for compatibility
    #[command(hide = true)]
    Status(StatusArgs),

    /// The same as `piton baseline outstanding`. It stays for compatibility
    #[command(hide = true)]
    Outstanding(OutstandingArgs),

    /// The same as `piton baseline acknowledge`. It stays for compatibility
    #[command(hide = true)]
    Acknowledge(AcknowledgeArgs),

    /// Manage the optional implementation baseline in `.piton/baseline.json`
    #[command(subcommand)]
    Baseline(BaselineCommand),

    /// Inspect the knowledge selection of Piton Chat
    #[command(subcommand)]
    Guidance(GuidanceCommand),

    /// Show the source files that declarations name through `implementation:`, `verification:` and `documentation:`, both ways; `--file <path>`
    ///
    /// With a target, the files that it names. With --file, the
    /// declarations that name a file. Without either, all associations and
    /// their problems. With --landmarks, the `piton:` comments of the code.
    Associations {
        target: Option<String>,
        #[arg(long)]
        file: Option<String>,
        /// Count the landmarks of the code in each directory and show the
        /// landmarks that name no declaration
        #[arg(long)]
        landmarks: bool,
        /// Output form: text, markdown or json
        #[arg(long)]
        format: Option<String>,
    },

    /// Navigate source code
    ///
    /// Indexes Rust, TypeScript, JavaScript, Python and Go by lexical
    /// structure. This works in any directory, also without a Piton project.
    Source(SourceArgs),

    /// Serve the Piton tools to an agent over MCP on stdio; `--allow-writes` adds acknowledgement
    Mcp {
        /// Also offer the tool that acknowledges work in the baseline
        #[arg(long = "allow-writes")]
        allow_writes: bool,
    },

    /// Start Piton Chat, a coding agent in the terminal; `piton` alone opens it, and `piton chat -p` runs one prompt without the interface
    ///
    /// It talks to the model API directly. Credentials come from the
    /// environment (ANTHROPIC_API_KEY, OPENAI_API_KEY, ...). Configure models
    /// in ~/.config/piton/chat.toml. Commands run as you; only in auto mode does a command that the check does not know run confined (bubblewrap).
    Chat {
        /// Run this prompt without the interface and print the answer. `-`
        /// reads it from stdin
        #[arg(short = 'p', long = "print", value_name = "PROMPT")]
        prompt: Option<String>,
        /// The model, by its configured name (opus, sonnet, ...) or its id
        #[arg(short, long)]
        model: Option<String>,
        /// The permission mode: read-only, ask, auto or full
        #[arg(long)]
        mode: Option<String>,
        /// Resume a session: its id, an id prefix, or `last`
        #[arg(long, num_args = 0..=1, default_missing_value = "last")]
        resume: Option<String>,
        /// Resume a session of another directory
        #[arg(long)]
        force: bool,
        /// Do not save the session
        #[arg(long)]
        ephemeral: bool,
        /// Use the offline demo provider: no model, no network, no cost
        #[arg(long)]
        demo: bool,
        /// With --print: permit the actions that would ask. Else they are refused
        #[arg(long)]
        approve: bool,
        /// With --print: print events as JSON lines
        #[arg(long)]
        json: bool,
        /// List the saved sessions of this project
        #[arg(long)]
        sessions: bool,
        /// Print a saved session as Markdown
        #[arg(long, value_name = "ID")]
        show: Option<String>,
        /// The harness profile: default, reference, minimal, explicit, or
        /// one of the user configuration
        #[arg(long)]
        profile: Option<String>,
        /// List the harness profiles
        #[arg(long)]
        profiles: bool,
        /// Print the request that this prompt would send, through the
        /// provider serializer. It sends nothing and needs no credential
        #[arg(long, value_name = "PROMPT")]
        dump_request: Option<String>,
        /// Print the outstanding declarations of this project and their last
        /// attempts. It starts no session and changes no ledger or baseline
        #[arg(long, hide = true)]
        outstanding: bool,
        /// Print the prompt that gives the specification to a coding agent,
        /// with a note if you give one. It calls no model
        #[arg(long, value_name = "NOTE", num_args = 0..=1, default_missing_value = "")]
        build: Option<String>,
        /// End the work of this project: no edit and no command runs, and the
        /// model only accounts for the outstanding declarations
        #[arg(long, hide = true)]
        report: bool,
        /// Only write the specification with the model: no implementation
        /// starts. At present this is the only mode
        #[arg(long, hide = true, value_name = "on|off", value_parser = ["on", "off"], num_args = 0..=1, require_equals = true, default_missing_value = "on", conflicts_with = "report")]
        spec_only: Option<String>,
    },

    /// Install every dependency, or add `source` to `dependencies` and install it; `--as` picks the name, `--reinstall` fetches the dependencies again
    ///
    /// Clones and "un-gits" repositories into the tethers directory.
    /// Without a source, installs all the dependencies in piton.config.pi.
    /// With a source, adds it to piton.config.pi and installs it.
    Tether {
        /// Optional URL (or path) of the git repository
        source: Option<String>,
        /// Install it with this name, not the name that it publishes
        #[arg(long = "as")]
        rename: Option<String>,
        /// List the guidance packages that this Piton bundles, and change nothing
        #[arg(long, conflicts_with_all = ["source", "rename", "reinstall"])]
        list: bool,
        #[command(flatten)]
        reinstall: ReinstallArgs,
    },

    /// Move an installed package to `<root>/untethered/` and rewrite the imports that name it; `--as` renames it, `--no-rewrite` only moves it
    Untether {
        /// The name of the package to untether
        package: String,
        /// The name to give the untethered package
        #[arg(long = "as")]
        rename: Option<String>,
        /// Do not change imports. Only move the package
        #[arg(long = "no-rewrite")]
        no_rewrite: bool,
    },

    /// The same as `piton tether --reinstall`. It stays for compatibility
    #[command(hide = true)]
    Update {
        /// Packages to reinstall. When there are no names, reinstall all
        packages: Vec<String>,
        /// Replace packages with edits after their installation. This discards
        /// the edits
        #[arg(long)]
        force: bool,
        /// Show a diff of each file that a reinstall changes
        #[arg(long)]
        diff: bool,
    },
}

// piton: Tether.namedArguments
/// The reinstall options of `piton tether`.
#[derive(Args)]
struct ReinstallArgs {
    /// Fetch the dependencies in piton.config.pi again at their pins, and
    /// replace the installed packages. Without names, reinstall all
    #[arg(long, value_name = "PACKAGE", num_args = 0.., conflicts_with_all = ["source", "rename"])]
    reinstall: Option<Vec<String>>,
    /// With --reinstall, replace packages with edits after their
    /// installation. This discards the edits
    #[arg(long, requires = "reinstall")]
    force: bool,
    /// With --reinstall, show a diff of each file that a reinstall changes
    #[arg(long, requires = "reinstall")]
    diff: bool,
}

#[derive(Args)]
struct StatusArgs {
    /// Output form: text, markdown or json
    #[arg(long)]
    format: Option<String>,
}

#[derive(Args)]
struct OutstandingArgs {
    targets: Vec<String>,
    /// Output form: text, markdown or json
    #[arg(long)]
    format: Option<String>,
}

#[derive(Args)]
struct AcknowledgeArgs {
    targets: Vec<String>,
    /// The fingerprint that you saw. The acknowledgement is refused if
    /// the declaration changed since then
    #[arg(long)]
    expect: Option<String>,
    /// Acknowledge all outstanding work
    #[arg(long)]
    all: bool,
}

// piton: Source.subcommands
#[derive(Args)]
struct SourceArgs {
    #[command(subcommand)]
    action: SourceCommand,
    /// The most results to show
    #[arg(long, global = true, default_value_t = 100)]
    limit: usize,
}

#[derive(Subcommand)]
enum SourceCommand {
    /// List the imports and symbols of a file in Rust, TypeScript, JavaScript, Python or Go; no project needed
    Outline {
        /// The file, relative to the current directory
        file: String,
    },
    /// Show the source of one symbol of a file, with line numbers
    Symbol {
        /// The file, relative to the current directory
        file: String,
        /// The name of the symbol, also qualified as `Type::method`
        name: String,
    },
    /// Find symbols by name
    Find {
        /// The name of the symbol, also qualified as `Type::method`
        name: String,
    },
    /// List the places that call or mention a name
    Refs {
        /// The name of the symbol
        name: String,
    },
    /// List the tests that name a symbol
    Tests {
        /// The name of the symbol
        name: String,
    },
    /// Find text in the files; respects .gitignore
    Search {
        /// The literal text to find
        text: String,
    },
}

// piton: GuidancePreview
#[derive(Subcommand)]
enum GuidanceCommand {
    /// Show the guidance that Piton Chat selects for a task in this project,
    /// without a session, a build or a change. No model call without --assisted
    Preview {
        /// The task, as a user would write it
        task: String,
        /// author, implementer or reviewer
        #[arg(long, default_value = "author")]
        role: String,
        /// Print the assembled guidance text as the model gets it
        #[arg(long)]
        text: bool,
        /// Make the discovery call as well. This is a paid model call
        #[arg(long)]
        assisted: bool,
    },
    /// Show which guidance this executable and the project use: the
    /// embedded revision, the library fingerprint, tethered and activatable
    /// packages and the cache
    // piton: GuidanceStatus
    Status,
}

#[derive(Subcommand)]
enum BaselineCommand {
    /// Start the optional implementation baseline in `.piton/baseline.json`; `--include`, `--exclude`, `--acknowledge-all`
    Init {
        /// Track only keys with these prefixes
        #[arg(long)]
        include: Vec<String>,
        /// Do not track keys with these prefixes, or `keyword:<keyword>`
        #[arg(long)]
        exclude: Vec<String>,
        /// Record the current specification as implemented. Else all of it
        /// starts as outstanding
        #[arg(long = "acknowledge-all")]
        acknowledge_all: bool,
    },
    /// Summarize the work against the baseline: the tracked declarations that are current, changed, new and removed
    Status(StatusArgs),
    /// List the outstanding work with fingerprints and structural diffs, or the changes of targets
    Outstanding(OutstandingArgs),
    /// Record that declarations are implemented in their current form; `--expect <fingerprint>` guards a change, `--all` takes all
    ///
    /// An acknowledgement is a report, not a proof. A target is a name, a
    /// key, or a key prefix that ends in `/`.
    Acknowledge(AcknowledgeArgs),
}

fn baseline_status(args: StatusArgs) -> u8 {
    commands::spec::status(&[], false, args.format.as_deref())
}

fn baseline_outstanding(args: OutstandingArgs) -> u8 {
    commands::spec::status(&args.targets, true, args.format.as_deref())
}

fn baseline_acknowledge(args: AcknowledgeArgs) -> u8 {
    commands::spec::acknowledge(&args.targets, args.expect.as_deref(), args.all)
}

fn dependents(target: &str, depth: usize, relations: &[String], format: Option<&str>) -> u8 {
    commands::spec::relations(target, "dependents", depth, relations, format)
}

fn main() -> ExitCode {
    // Plugins add commands from their declarations. Thus, before it parses,
    // the CLI loads the built-in commands and the commands of all plugins of
    // the project.
    piton_plugin::bundled::register();
    piton_chat_core::set_version(VERSION);
    let (project, config_diagnostics, mut manifests, mut problems) = plugins::load();
    // A plugin with a module hook gives the modules of files that are not
    // Piton, for example `.emul` files.
    piton_plugin::modules::install(&project, &manifests);
    let mut command = Cli::command();
    plugins::withhold_builtins(&command, &mut manifests, &mut problems);
    command = plugins::add_commands(command, &manifests);
    // piton: Cli.withoutCommand
    // Without arguments, the interface opens on a terminal. Elsewhere clap
    // prints the help.
    let terminal = std::io::IsTerminal::is_terminal(&std::io::stdin()) && std::io::IsTerminal::is_terminal(&std::io::stdout());
    let matches = match std::env::args_os().len() {
        0 | 1 if terminal => command.get_matches_from(["piton", "chat"]),
        _ => command.get_matches(),
    };

    // Plugins that inspect projects examine the project before the command
    // runs. They offer to update a project for an older Piton. They do not
    // run before the language server. Its stdout is the protocol of the editor.
    let mut deferred = None;
    if matches.subcommand_name() != Some("lsp") && !matches.get_flag("update") {
        let running = plugins::matched(&manifests, &matches).map(|(manifest, _, _)| manifest.name.clone());
        // The check itself never writes a file. Thus it examines the project
        // as it is. The CLI applies an update that the user accepted after
        // the check ends.
        let read_only = matches.subcommand_name() == Some("check");
        match inspection::offer(&project, &manifests, running.as_deref(), read_only) {
            inspection::Offer::Run => {}
            inspection::Offer::Ran(code) => {
                report::flush();
                return ExitCode::from(code);
            }
            inspection::Offer::After(findings) => deferred = Some(findings),
        }
    }

    if let Some((manifest, spec, arguments)) = plugins::matched(&manifests, &matches) {
        let code = plugins::run(project, config_diagnostics, &manifests, &problems, manifest, spec, arguments);
        report::flush();
        return ExitCode::from(code);
    }
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    let Some(command) = cli.command else {
        // Because of `arg_required_else_help`, only `--update` comes here.
        let code = commands::self_update::run();
        report::flush();
        return ExitCode::from(code);
    };
    let code = match command {
        Command::Build { config, dry_run } => commands::build::run(config.as_deref(), dry_run),
        Command::Check { paths, format } => commands::check::run(&paths, format == "json"),
        Command::Compile {
            path,
            renderer,
            write,
            dependencies,
        } => commands::compile::run(&path, &renderer, write, dependencies),
        Command::Format { path, check } => commands::format::run(path.as_deref(), check),
        Command::Loc { paths } => commands::loc::run(&paths),
        Command::Lsp { .. } => commands::lsp::run(),
        Command::Reach {
            targets,
            no_unreachable,
            no_paths,
            include_tethers,
            format,
            json,
        } => commands::reach::run(&targets, !no_unreachable, !no_paths, include_tethers, json || format.as_deref() == Some("json")),
        Command::Plugins => commands::plugins::run(),
        Command::Remove { package } => commands::remove::run(&package),
        Command::Slice { target } => commands::slice::run(&target),
        Command::Query { target, property, resolved, explain, compiled, format } => {
            commands::spec::query(commands::spec::QueryArgs {
                target: &target,
                property: property.as_deref(),
                resolved,
                explain,
                compiled,
                format: format.as_deref(),
            })
        }
        Command::List { kind, path, packages, no_abstract, limit, format } => commands::spec::tool(
            "piton_list",
            serde_json::json!({"kind": kind, "path": path, "packages": packages, "abstract": !no_abstract, "limit": limit}),
            format.as_deref(),
        ),
        Command::Search { query, limit, format } => {
            commands::spec::tool("piton_search", serde_json::json!({"query": query, "limit": limit}), format.as_deref())
        }
        // piton: Query.family
        // `references` is `dependents --depth 1` over all relations. Both use
        // the same function, so that they cannot differ.
        Command::References { target, format } => dependents(&target, 1, &[], format.as_deref()),
        Command::Dependencies { target, depth, relations, format } => {
            commands::spec::relations(&target, "dependencies", depth, &relations, format.as_deref())
        }
        Command::Dependents { target, depth, relations, format } => dependents(&target, depth, &relations, format.as_deref()),
        Command::Context { targets, detail, depth, no_dependents, no_implementation, source, changes, known, max_bytes } => {
            commands::spec::tool(
                "piton_context",
                serde_json::json!({
                    "targets": targets, "detail": detail, "depth": depth, "dependents": !no_dependents,
                    "implementation": !no_implementation, "source": source, "changes": changes,
                    "known": known, "max_bytes": max_bytes
                }),
                Some("markdown"),
            )
        }
        Command::Diff { from, to, baseline, no_impact, detail, format } => {
            commands::spec::diff(from.as_deref(), to.as_deref(), baseline, !no_impact, detail, format.as_deref())
        }
        // piton: Baseline.description
        // The top-level spellings run the same functions as the commands of
        // `piton baseline`.
        Command::Status(args) | Command::Baseline(BaselineCommand::Status(args)) => baseline_status(args),
        Command::Outstanding(args) | Command::Baseline(BaselineCommand::Outstanding(args)) => baseline_outstanding(args),
        Command::Acknowledge(args) | Command::Baseline(BaselineCommand::Acknowledge(args)) => baseline_acknowledge(args),
        Command::Baseline(BaselineCommand::Init { include, exclude, acknowledge_all }) => {
            commands::spec::baseline_init(&include, &exclude, acknowledge_all)
        }
        Command::Associations { target, file, landmarks, format } => {
            let args = serde_json::json!({"target": target, "file": file, "landmarks": landmarks});
            commands::spec::tool("piton_associations", args, format.as_deref())
        }
        Command::Source(SourceArgs { action, limit }) => {
            let (action, arguments) = match action {
                SourceCommand::Outline { file } => ("outline", vec![file]),
                SourceCommand::Symbol { file, name } => ("symbol", vec![file, name]),
                SourceCommand::Find { name } => ("find", vec![name]),
                SourceCommand::Refs { name } => ("refs", vec![name]),
                SourceCommand::Tests { name } => ("tests", vec![name]),
                SourceCommand::Search { text } => ("search", vec![text]),
            };
            commands::spec::source(action, &arguments, limit)
        }
        Command::Mcp { allow_writes } => commands::spec::mcp(allow_writes),
        Command::Guidance(GuidanceCommand::Status) => {
            let root = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
            match piton_chat_core::preview::status(&root) {
                Ok(out) => {
                    print!("{out}");
                    0
                }
                Err(error) => {
                    eprintln!("error: {error}");
                    1
                }
            }
        }
        Command::Guidance(GuidanceCommand::Preview { task, role, text, assisted }) => {
            let root = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
            match piton_chat_core::guidance::Role::parse(&role) {
                None => {
                    report::fail(format!("unknown role `{role}`; --role is author, implementer or reviewer"));
                    EXIT_ERRORS
                }
                Some(role) => match piton_chat_core::preview::run(&root, &task, &piton_chat_core::preview::Options { role, text, assisted }) {
                    Ok(out) => {
                        print!("{out}");
                        0
                    }
                    Err(error) => {
                        eprintln!("error: {error}");
                        1
                    }
                },
            }
        }
        Command::Chat { prompt, model, mode, resume, force, ephemeral, demo, approve, json, sessions, show, profile, profiles, dump_request, outstanding, build, report, spec_only } => {
            let root = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
            let code = piton_chat::cli::main(piton_chat::cli::Args {
                root,
                prompt,
                model,
                mode,
                resume,
                force,
                ephemeral,
                demo,
                approve,
                json,
                sessions,
                show,
                profile,
                profiles,
                dump_request,
                outstanding,
                build,
                report,
                spec_only: spec_only.map(|v| v == "on"),
            });
            code.clamp(0, 255) as u8
        }
        Command::Tether { source, rename, list, reinstall } => {
            if list {
                commands::tether::list()
            } else if let Some(packages) = &reinstall.reinstall {
                commands::update::run(packages, reinstall.force, reinstall.diff)
            } else {
                commands::tether::run(source.as_deref(), rename.as_deref())
            }
        }
        Command::Untether {
            package,
            rename,
            no_rewrite,
        } => commands::untether::run(&package, rename.as_deref(), no_rewrite),
        // piton: Tether.namedArguments
        // `piton update` is `piton tether --reinstall`, kept for compatibility.
        Command::Update {
            packages,
            force,
            diff,
        } => commands::update::run(&packages, force, diff),
    };
    // Problems always print last, after all other output of the command.
    report::flush();
    // The user accepted an update before a check. The check examined the
    // project as it was. Now the CLI applies the update.
    if let Some(findings) = deferred {
        if !inspection::apply(&project, &findings) {
            report::flush();
            return ExitCode::from(EXIT_ERRORS);
        }
        report::done("updated the project after the check; run the check again to examine the update");
        report::flush();
    }
    ExitCode::from(code)
}
