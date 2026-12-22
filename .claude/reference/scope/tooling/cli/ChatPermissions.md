# Chat Permissions

## Description

What the agent of Piton Chat can do without a question, and how the user answers one. Each tool, also each Piton tool, goes through the same check.

## Modes

The modes are read-only, ask, auto and full. auto is the default. Auto asks only when an action can do lasting harm outside the work.

- read-only permits reading and searching.
- ask also permits edits in the project, and asks before a command and before each other action.
- auto permits edits in the project, reads outside it, commands that the rule check does not find risky, and acknowledgements.
- full permits all actions without a question.

## Sensitive

In each mode except full, a sensitive file, such as a key, a .env file or the user configuration, asks, and an edit outside the project asks. A path is judged by the file that its links lead to. In ask mode a read outside the project and a compound command ask, and a session grant never covers a compound command. The name edit stays as a name of ask.

## Answers

The question has these answers. y permits once. s permits the same kind of action for the session. p permits it always, and saves a rule in the user configuration: a command prefix in permissions.allow_commands, the folder of a path outside the project in permissions.allow_paths, a site in permissions.allow_sites, or acknowledge or web-search in permissions.allow_actions. A sensitive file gets no saved rule. n denies. a switches the session to auto mode and f to full mode, at once and for the rest of the session. The waiting action is then decided again under the new mode: it runs when the new mode permits it, and else the question comes back with the reason. A choice of a mode is not offered when it would not change the decision. An answer with the current mode counts as a denial. A grant for a path outside the project covers its folder. A grant for a generic program, such as python, node, bash or a package runner, covers only the exact command, so one grant does not permit each script.

## Groups

Command groups permit a kind of command without a question: inspect, build, test and serve. build, test and serve run the code of the project, and the harness says so. It never calls them safe. A group never covers an absolute path, a parent path or a path that deny_read covers.

## Rule Check

In auto mode a rule check reads each command. The check splits a command at pipes, `&&`, `;` and `&`, keeps quoted text together, and checks each part and each output redirection. A command substitution, a subshell or a here document is unknown, because the check cannot see its result.
A part is safe when it reads, builds, tests or formats, runs project code (a script in the project, a package script), changes files in the project, commits, removes named files, or removes build output such as target or node_modules. A request to a local address is safe. A part is risky when it pushes, discards changes (reset --hard, clean, checkout of paths), deletes a branch or a stash, publishes, installs outside the project, changes the system (sudo, a package manager, systemctl), connects to another computer, sends data with curl or wget, pipes into a shell, reads a credential variable, shows the environment, removes the project or a parent, or names a sensitive path. A part is unknown when it names a path outside the project or a path that the shell expands, changes to a directory that it cannot see, installs packages into the project, downloads, stops processes, removes directories recursively, runs inline code, or uses a program that the check does not know. The highest class of the parts is the class of the command.

## Auto

A safe command runs. A risky command asks, and the question gives the reason. An unknown command runs too. Where bubblewrap works, it runs in a confinement: the file system is read-only apart from the project and the temporary directory, and the network stays. Where bubblewrap does not work, it goes first to the reviewer model that permissions.auto_reviewer names, when there is one. The reviewer gets the last request of the user, the command and the reason, and answers ALLOW or ASK. It can only allow an unknown command, never a risky one. A failure, a timeout of 45 seconds or an unclear answer asks. The reviewer request counts in the usage and the cost of the session. The transcript and the session log show each unknown command that ran, and whether it ran confined. A configured prefix, an allowed group and a grant still permit a command with one part in auto mode. A denial tells the model why auto mode asked.

## Choice

Each directory remembers the last mode that the user chose in it, and a new or a resumed session of the interface starts with that mode. The mode argument wins over it for one session and is not remembered. A non-interactive run does not use the memory. The memory is data of the user outside the project, so no project can set it.
Shift-Tab switches ask, auto and read-only. Full needs /mode full, so one key never turns off all the questions. A project can lower the

### Mode

read-only, then ask, then auto, then full.

## Unattended

A non-interactive run cannot ask. An action that would ask is refused; the refusal tells the model that no user can answer, and to finish what it can and report what needs approval. The end of the run lists the refused actions.

## Environment

Commands run as the user. Outside the confinement of auto mode they are not sandboxed, and Piton Chat never says that they are. The environment of a command does not hold the configured credentials. Output that holds a credential value is redacted before the model sees it.
