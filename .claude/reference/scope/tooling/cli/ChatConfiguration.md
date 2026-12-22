# Chat Configuration

## Description

The files that configure Piton Chat, and the profiles of its harness.

## Files

The user configuration is `~/.config/piton/chat.toml`, or the file that PITON_CHAT_CONFIG names. It defines providers, models, prices, limits, permissions, appearance and profiles. It never holds a key. Its `[credentials]` table records only where the key of each provider is

### Kept

`keyring` or `file`.

A project can add `.piton/chat.toml`. It can name a configured model or profile, add instructions, deny reads and name the checks of the project ([ExecutionReliability.checks](./ChatExecution.md#checks)). It cannot add or change a provider, an endpoint, a credential variable or a credential store, and it cannot permit more than the user mode. An unknown key in it is an error. Thus a project can never send a key to another endpoint.
The settings view writes the user file. It keeps the comments and the order of the file, checks the result before it writes, and writes through a staging file. A file that is not valid gives a diagnostic, and the session keeps its settings.

## Profiles

A profile is a set of harness choices: the prompt parts, the tool wording, the features of the harness, reasoning, sampling, limits and mode. A profile can inherit from another profile. A prompt part can come from a file. A file that is not there is an error, never a silent fallback.
The built-in profiles are default, reference, minimal and explicit. reference keeps the earlier prompt and tool wording, with the new features off (spec_first too), so a user can compare the two. A profile can replace the description of a tool or a parameter. It cannot change what a tool can do or what the permissions permit.
A profile can also choose the guidance of [InstructionLibrary](./ChatGuidance.md#instruction-library).
Each session writes a manifest: the profile, the model, the inference settings, the prompt parts and their sources, the fingerprint of the guidance library and the selected guidance of each context, and a hash of the tool definitions. The manifest never holds a credential.
