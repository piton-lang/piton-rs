# Chat Providers

## Description

The model providers of Piton Chat, their keys and their models.

## Protocols

Piton Chat talks to the API of each provider directly, with one of three protocols. The Anthropic Messages API serves Anthropic, and Claude on Amazon Bedrock and on Microsoft Foundry. The OpenAI Responses API serves OpenAI and xAI, because the chat API of OpenAI refuses tools together with a reasoning effort. The OpenAI chat API serves DeepSeek, OpenRouter, Gemini, Moonshot, Z.ai, MiniMax, Mistral, Groq, Cerebras, Qwen, and local or custom servers. Each provider streams. A transient failure is tried again as [ExecutionReliability](./ChatExecution.md#execution-reliability) says.

## Start

No credential is necessary to start. When the user chose no model and the credential of the default model is not set, the session starts with a model whose credential is set, and a note says so. When no credential is set, the session still starts. Each request then fails with a message that names /providers and the variable to set, and the user can choose another model.

## Inference

- The harness sends only the settings that the provider and the model accept. It drops a setting that the model cannot take, with a warning.
- Reasoning goes back only to the protocol that it came from, and only as [ContextRenewal.protocols](./ChatContext.md#protocols) says. A change to another provider removes what only the earlier provider can read, also in a resumed session.
- The Responses API gets store off, so the provider keeps no conversation.
- limits.max_cost stops a session at a budget. A model with no price has an unknown cost, so the budget cannot apply to it, and the harness says so.

## Credentials

A key comes from one of four places, in this order: a key for this session only, the system keyring, the credential file, and the environment variable of the provider. Anthropic also takes ANTHROPIC_AUTH_TOKEN as a bearer token.
A key is bound to the endpoint that it was stored for. A key for this session stays in memory and goes with nothing that the session writes. A key never goes to a program as an argument. The keyring is a choice only where the system has one that answers.
The credential file is opt-in. It is `credentials.toml` next to the user configuration, with mode 0600, and it holds the endpoint and the key of each provider. Before the first key goes into it, a confirmation says that it is plain text: any program of the user can read it, and a backup can copy it.
A key that goes into the keyring or the file replaces the other copies of the provider. When an old copy cannot be removed, the new key is still kept, and a warning names the problem.
A change of the endpoint of a provider removes its stored key. A stored key is redacted from tool output like a variable. A key never goes into a session, the manifest, a request log, the environment of a command or a diagnostic. A view shows only its last four characters.

## Management

/providers lists each provider with its protocol, its endpoint, where its key comes from (masked), and the result of the last connection

### Test

connected with a count of models, failed with the reason, ready,

or no key. a adds a provider, k enters a key, x removes the stored key, t tests the connection, m opens /models and d removes a provider. A built-in provider can be reset but not removed.
A new provider starts from a preset: each provider that the protocols name, a local server such as Ollama, LM Studio, llama.cpp or vLLM, or a custom server. The endpoint of Claude on Bedrock names the region, and that of Claude on Foundry names the resource, so the form asks to check it. Its form has the name, the protocol, the endpoint, whether it needs a key, a key variable and extra headers. A key must not go over plain http to another computer, and a header must not hold a key. The key form has a masked field and a choice of the store. Paste into it removes white space and line breaks, and never saves the form.
A connection test lists the models of the provider. Claude on Foundry has no such list, so the test sends a request without a model, which cannot run: a refused key fails the test, and a refused request passes it. The result says that the model id is a deployment name. Of the list of Bedrock, only the Claude models are offered. A test runs in the background with a progress view. Esc closes the view; the result still goes to /providers. A refused key, an endpoint that is not found and a server that does not answer each give a clear message.
/models lists the models by provider. a adds a model, f finds the models of the provider, s sets the default model of new sessions, p sets the model of a user profile, and d removes a model or resets a built-in one. Enter opens the form of a model: name, provider, id, context window, maximum output, reasoning efforts and default effort, whether reasoning can be off, temperature, top p, the four prices, a description and extra request fields as JSON. A value that the list of the provider does not give stays empty, and the model records it as unknown. Piton Chat never invents it. A found model that is configured already is marked, and a find never changes its settings.
The /model picker shows the models without a key with a mark, and actions for /models and /providers. A model without a key opens the key form of its provider, tests it, and then switches.
When the default model has no key at the start of an interactive session, a setup opens: a provider, its key, a test, and a model that becomes the default. Esc skips it. A working configuration never sees it, and --demo never does.
Each change goes to the user file through the settings writer, and the configuration loads again without a restart. While a turn runs, the agent keeps its configuration, and the change applies when the turn ends. A reload keeps the session, the model and the conversation.
