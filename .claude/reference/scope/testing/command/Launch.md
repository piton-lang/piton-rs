# Test Launch

## Claude

claude -p <request> --append-system-prompt-file <fluency file> --allowedTools Read,Grep,Glob --disallowedTools Edit,Write,NotebookEdit,Bash --output-format stream-json --verbose

## Codex

codex exec --sandbox read-only --skip-git-repo-check -c developer_instructions=<short prompt as a TOML string> <request>

## Opencode

opencode run --standalone <request>, with OPENCODE_CONFIG_CONTENT naming the fluency file as instructions and denying edit and bash

## Muse

muse exec -c run.developer_prompt=<short prompt as a JSON string> <request>, inside Muse's own sandbox

## Copilot

copilot -p <short prompt and request> -s --allow-all-tools --deny-tool=write --deny-tool=shell, where a denial wins, and --available-tools with only its tools that read, which leaves out MCP tools

## Grok

grok -p <request> --rules <short prompt> --tools read_file,grep,list_dir --deny MCPTool

## Pi

pi -p --append-system-prompt <fluency file> --tools read,grep,find,ls --no-mcp <request>

## Droid

droid exec --append-system-prompt-file <fluency file> --only-tools Read,Grep,Glob,LS <request>

## Qwen

qwen <request> --append-system-prompt <short prompt> --exclude-tools with its tools that edit, write and run, and --allowed-mcp-server-names with an empty name, which allows no server

## Kilo

kilo run <request>, with KILO_CONFIG_CONTENT as OpenCode gets its configuration

## Model

With a model, each tool also gets its model option before the request, as `piton agent` gives it.
