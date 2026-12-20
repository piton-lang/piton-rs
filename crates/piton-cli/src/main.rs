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

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};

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
    /// versions. This is not `piton update`. That command updates packages
    #[arg(long)]
    update: bool,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Build the project with the configuration in piton.config.pi
    Build {
        /// Path to a piton.config.pi file
        config: Option<PathBuf>,
        /// Report the files that the build will write. Do not write them
        #[arg(long)]
        dry_run: bool,
    },

    /// Check specific files or the project and report errors
    Check {
        /// Optional file, directory, or glob. The default is the project.
        /// When there is no piton.config.pi, the default is all .pi files
        /// below the current directory
        paths: Vec<PathBuf>,
    },

    /// Compile Piton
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

    /// Apply the canonical format
    Format {
        /// File or glob. The default is the project. `-` reads the source from
        /// stdin and writes the formatted text to stdout
        path: Option<String>,
        /// Only check the files and report problems. Do not write
        #[arg(long)]
        check: bool,
    },

    /// Count lines of Piton source for specific files or the project
    Loc {
        /// Optional file, directory, or glob. The default is the project
        paths: Vec<PathBuf>,
    },

    /// Run the Piton language server
    Lsp {
        /// Use stdin and stdout. This is the only transport. Thus this flag
        /// changes nothing. Many language clients of editors send it. Thus
        /// the server accepts it.
        #[arg(long, hide = true)]
        stdio: bool,
    },

    /// Analyze which parts of the specbase are reachable.
    ///
    /// Reports the reachable parts, the unreachable parts, the depth of each
    /// reachable anchor, and the path to it.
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
        /// Print only the unreachable parts, as one JSON object for a program
        #[arg(long)]
        json: bool,
    },

    /// List the plugins of the project, their commands, and their permissions
    Plugins,

    /// Remove a package from the project
    Remove {
        /// Name of the package to remove
        package: String,
    },

    /// Print the part of the specification that one anchor or property uses.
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

    /// Show one declaration or property of the specification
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

    /// List the declarations of the project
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

    /// Search the specification by name and prose
    Search {
        query: String,
        #[arg(long, default_value_t = 20)]
        limit: usize,
        /// Output form: text, markdown or json
        #[arg(long)]
        format: Option<String>,
    },

    /// Show the declarations that refer to, embed, read or extend a target
    References {
        target: String,
        /// Output form: text, markdown or json
        #[arg(long)]
        format: Option<String>,
    },

    /// Show what a declaration depends on, transitively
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

    /// Show what depends on a declaration, transitively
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

    /// Compile focused Markdown context for a task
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

    /// Show structural specification changes and their impact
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

    /// Summarize outstanding work against the implementation baseline
    Status {
        /// Output form: text, markdown or json
        #[arg(long)]
        format: Option<String>,
    },

    /// List outstanding work with fingerprints, or the changes of targets
    Outstanding {
        targets: Vec<String>,
        /// Output form: text, markdown or json
        #[arg(long)]
        format: Option<String>,
    },

    /// Record that declarations are implemented in their current form
    ///
    /// An acknowledgement is a report, not a proof. A target is a name, a
    /// key, or a key prefix that ends in `/`.
    Acknowledge {
        targets: Vec<String>,
        /// The fingerprint that you saw. The acknowledgement is refused if
        /// the declaration changed since then
        #[arg(long)]
        expect: Option<String>,
        /// Acknowledge all outstanding work
        #[arg(long)]
        all: bool,
    },

    /// Manage the optional implementation baseline
    #[command(subcommand)]
    Baseline(BaselineCommand),

    /// Inspect the knowledge selection of Piton Chat
    #[command(subcommand)]
    Guidance(GuidanceCommand),

    /// Show implementation associations
    ///
    /// With a target, the files that it names. With --file, the
    /// declarations that name a file. Without either, all associations and
    /// their problems.
    Associations {
        target: Option<String>,
        #[arg(long)]
        file: Option<String>,
        /// Output form: text, markdown or json
        #[arg(long)]
        format: Option<String>,
    },

    /// Navigate source code: outline, symbol, find, refs, tests, search
    ///
    /// This works in any directory, also without a Piton project.
    Source {
        /// outline <file> | symbol <file> <name> | find <name> | refs <name>
        /// | tests <name> | search <text>
        action: String,
        arguments: Vec<String>,
        #[arg(long, default_value_t = 100)]
        limit: usize,
    },

    /// Serve the Piton tools to an agent over MCP (stdio)
    Mcp {
        /// Also offer the tool that acknowledges work in the baseline
        #[arg(long = "allow-writes")]
        allow_writes: bool,
    },

    /// Start Piton Chat, a coding agent in the terminal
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

    /// Clone and "un-git" repositories into the tethers directory
    ///
    /// Without a source, installs all the dependencies in piton.config.pi.
    /// With a source, adds it to piton.config.pi and installs it.
    Tether {
        /// Optional URL (or path) of the git repository
        source: Option<String>,
        /// Install it with this name, not the name that it publishes
        #[arg(long = "as")]
        rename: Option<String>,
        /// List the guidance packages that this Piton bundles, and change nothing
        #[arg(long, conflicts_with_all = ["source", "rename"])]
        list: bool,
    },

    /// Move an installed package into the source root, and change its imports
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

    /// Update packages from the dependencies in piton.config.pi
    Update {
        /// Packages to update. When there are no names, update all packages
        packages: Vec<String>,
        /// Replace packages with edits after their installation. This discards
        /// the edits
        #[arg(long)]
        force: bool,
        /// Show a diff of each file that an update changes
        #[arg(long)]
        diff: bool,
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
    /// Start a baseline in .piton/baseline.json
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
}

fn main() -> ExitCode {
    // Plugins add commands from their declarations. Thus, before it parses,
    // the CLI loads the built-in commands and the commands of all plugins of
    // the project.
    piton_plugin::bundled::register();
    piton_chat::set_version(VERSION);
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
        Command::Check { paths } => commands::check::run(&paths),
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
            json,
        } => commands::reach::run(&targets, !no_unreachable, !no_paths, include_tethers, json),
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
        Command::References { target, format } => commands::spec::relations(&target, "dependents", 1, &[], format.as_deref()),
        Command::Dependencies { target, depth, relations, format } => {
            commands::spec::relations(&target, "dependencies", depth, &relations, format.as_deref())
        }
        Command::Dependents { target, depth, relations, format } => {
            commands::spec::relations(&target, "dependents", depth, &relations, format.as_deref())
        }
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
        Command::Status { format } => commands::spec::status(&[], false, format.as_deref()),
        Command::Outstanding { targets, format } => commands::spec::status(&targets, true, format.as_deref()),
        Command::Acknowledge { targets, expect, all } => commands::spec::acknowledge(&targets, expect.as_deref(), all),
        Command::Baseline(BaselineCommand::Init { include, exclude, acknowledge_all }) => {
            commands::spec::baseline_init(&include, &exclude, acknowledge_all)
        }
        Command::Associations { target, file, format } => {
            commands::spec::tool("piton_associations", serde_json::json!({"target": target, "file": file}), format.as_deref())
        }
        Command::Source { action, arguments, limit } => commands::spec::source(&action, &arguments, limit),
        Command::Mcp { allow_writes } => commands::spec::mcp(allow_writes),
        Command::Guidance(GuidanceCommand::Status) => {
            let root = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
            match piton_chat::preview::status(&root) {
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
            match piton_chat::guidance::Role::parse(&role) {
                None => {
                    eprintln!("error: --role is author, implementer or reviewer");
                    2
                }
                Some(role) => match piton_chat::preview::run(&root, &task, &piton_chat::preview::Options { role, text, assisted }) {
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
        Command::Tether { source, rename, list } => {
            if list {
                commands::tether::list()
            } else {
                commands::tether::run(source.as_deref(), rename.as_deref())
            }
        }
        Command::Untether {
            package,
            rename,
            no_rewrite,
        } => commands::untether::run(&package, rename.as_deref(), no_rewrite),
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
