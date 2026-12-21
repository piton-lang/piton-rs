//! The slash commands and the keys of the interface, as data. The
//! interface shows them, and the knowledge tree describes them.

/// The commands of the palette and of `/`: name, arguments and help.
const COMMANDS: &[(&str, &str, &str)] = &[
    ("/help", "", "keys and commands"),
    ("/model", "[name]", "choose the model"),
    ("/models", "", "add, find, edit and remove models"),
    ("/providers", "", "add providers, enter keys, test connections"),
    ("/web", "[mode|provider|endpoint|key|results|test|clear]", "web research: search provider, key, permissions, cache"),
    ("/judge", "[test|off|key remove]", "the decision model that checks your requests and imports"),
    ("/profile", "[name]", "choose the harness profile"),
    ("/reasoning", "[off|low|medium|high|xhigh|max|default]", "reasoning of the model"),
    ("/mode", "[read-only|ask|auto|full]", "access mode; Shift-Tab switches ask, auto and read-only"),
    ("/settings", "", "the settings, by category"),
    ("/usage", "", "tokens, cache, requests, time and cost"),
    ("/context", "", "what the context holds and how full it is"),
    ("/prompt", "[author|implementer|reviewer]", "the assembled system prompt of a role, by part"),
    ("/guidance", "[why <name>]", "the guidance library and the selection of each role; why tells why an entry is in a request or not"),
    ("/inspector", "[context|library]", "the Guidance view: what each request loaded and why (Alt-G)"),
    ("/brief", "[clear]", "the execution brief of this request"),
    ("/report", "", "end the work now: no more edits or commands, only the report"),
    ("/budget", "[dollars|off]", "the cost budget of the session; also during a turn"),
    ("/review", "[off|auto|always|explicit|adversarial|next [mode]]", "the independent review: mode, rounds and results"),
    ("/roles", "[author|implementer|reviewer <model>|default]", "the model of each role"),
    ("/tools", "", "the tool definitions that the model gets"),
    ("/request", "", "the last request, as the provider got it"),
    ("/permissions", "", "the permission policy and the grants"),
    ("/changes", "", "files changed in this session, and before it"),
    ("/diff", "", "git diff of the working tree"),
    ("/undo", "[edit]", "revert the last request that changed files, or with edit only its last edit"),
    ("/build", "[<note>|spec|done]", "send the specification to a coding agent, or compile it, or record the implementation as complete"),
    ("/test", "[list|write|failed|fix|results|stop|<name>]", "run the tests of the specification, list, add and edit them, or correct failures"),
    ("/compact", "", "compact the context now"),
    ("/renew", "", "renew the working context before the next request"),
    ("/continue", "", "ask the model to continue after a stop"),
    ("/outstanding", "[drop <name>]", "the implementation obligations that wait, and their attempts"),
    ("/spec", "[browse|changes|check|unused|format|compare|<name>]", "the specification: browse it, its changes, errors and unused parts, format it, compare it with the code, or one declaration"),
    ("/before-writing", "[auto|no-research|off]", "what happens with a request before the specification is written"),
    ("/spec-only", "[on|off]", "only write the specification; nothing is implemented"),
    ("/import", "[progress|pause|resume|cancel]", "bring an existing project into the specification"),
    ("/sessions", "", "resume, rename and delete sessions (Ctrl-R)"),
    ("/rename", "<title>", "give this session a title"),
    ("/new", "", "start a new session"),
    ("/clear", "", "clear the conversation of this session"),
    ("/reload", "", "read the configuration again and continue the session"),
    ("/config", "", "edit the user configuration in $EDITOR"),
    ("/status", "", "model, provider, session and last request"),
    ("/copy", "[code]", "copy the selection or the last answer, or its last code block"),
    ("/search", "[text]", "search the conversation (Ctrl-F)"),
    ("/mouse", "", "give the mouse to the terminal, or take it back"),
    ("/suspend", "", "give the shell back until fg"),
    ("/quit", "", "quit"),
];

/// The commands that only serve an implementation.
// piton: SpecificationOnlyMode.availability
pub const IMPLEMENTATION_COMMANDS: &[&str] = &["/spec-only", "/report", "/review", "/brief", "/outstanding"];

/// Whether a slash command is available in this version.
pub fn available(name: &str) -> bool {
    crate::workflow::IMPLEMENTATION || !IMPLEMENTATION_COMMANDS.contains(&name)
}

/// The slash commands that are available.
pub fn commands() -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str)> {
    COMMANDS.iter().filter(|(name, _, _)| available(name))
}

/// The keys of the interface by task. Each one works in the interface now.
// piton: Workstation.keys
pub const KEYS: &[(&str, &[(&str, &str)])] = &[
    (
        "Function keys",
        &[
            ("F2", "these keys; F1 too"),
            ("F3, F4", "browse the specification; its changes since the last commit"),
            ("F5, Ctrl-F5", "build the specification; build the implementation"),
            ("F6", "spec writing on or off"),
            ("F7, Ctrl-F7, F8", "run the tests; add a test; the results"),
            ("F10", "the menu: arrows move, Enter runs, the marked letter runs an item, Esc closes"),
        ],
    ),
    (
        "Menus and views (Alt opens)",
        &[
            ("Alt-N, Alt-P, Alt-E, Alt-S", "the Session, Project, Edit and Spec menus"),
            ("Alt-I, Alt-T, Alt-O, Alt-H", "the Implementation, Test, Options and Help menus"),
            ("Alt-G, Alt-C", "Guidance: what the last request loaded, and why; the changes"),
            ("Alt-A, Alt-U", "the activity; the usage"),
            ("Alt-X", "all commands"),
            ("Tab in a view", "change the tab"),
        ],
    ),
    (
        "Actions (Ctrl does)",
        &[
            ("Ctrl-N, Ctrl-R", "a new session; resume a session"),
            ("Ctrl-Shift-I", "import a project"),
            ("Ctrl-comma", "settings"),
            ("Ctrl-Q", "quit"),
            ("Del in a list", "delete or remove the selected item; it asks first"),
            ("Ctrl-E in Resume", "rename the session"),
        ],
    ),
    (
        "Write and send",
        &[
            ("Enter", "send; while the agent works, it waits for the next step"),
            ("Shift-Enter, Ctrl-Enter", "new line; a backslash at the end too"),
            ("Up, Down", "move in the text, or browse earlier messages"),
            ("Up in an empty composer", "take back the last waiting message"),
            ("Tab", "complete a command, or a file or declaration after @"),
            ("Ctrl-Z, Ctrl-Y", "undo and redo"),
            ("Shift-arrows, Ctrl-A", "select; select all"),
            ("Ctrl-C, Ctrl-X, Ctrl-V", "copy, cut and paste"),
            ("Ctrl-Left, Ctrl-Right", "move by words"),
            ("Ctrl-Backspace, Ctrl-Del", "delete the word before or after"),
        ],
    ),
    (
        "Control the agent",
        &[
            ("Esc", "close the innermost menu, view or search; else interrupt the agent"),
            ("Ctrl-C", "without a selection: interrupt; else clear the composer; else quit on a second press"),
            ("Shift-Tab", "switch the access mode: ask, auto, read-only"),
            ("y, s, p", "in a question: allow once, for the session, always for this command"),
            ("a, f f", "in a question: switch to auto; press f twice for full access"),
            ("n, Esc", "in a question: deny"),
        ],
    ),
    (
        "Read the conversation",
        &[
            ("PageUp, PageDown", "scroll; Ctrl-Home and Ctrl-End go to the top and the bottom"),
            ("Ctrl-F", "search; Enter and Shift-Enter move between matches"),
            ("Ctrl-Up, Ctrl-Down", "select a message or a call: Enter expands, y copies, c copies code"),
            ("Ctrl-O", "expand or collapse all output, diffs and reasoning"),
            ("Ctrl-L", "draw the screen again"),
            ("Mouse", "the wheel scrolls, a drag selects and copies"),
        ],
    ),
];
