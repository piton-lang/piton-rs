# Web Research

## Description

Four tools that let both contexts of Piton Chat research: web_search, web_fetch, web_find and docs. They run over direct HTTP and the file system through the tool system of the harness, independent of the inference provider. The agents use them on their own initiative, and the harness uses them to learn a topic once for a project. There is no vector store, no background service and no browser.

## References

- https://opencode.ai/docs/websearch/
- https://docs.tinyfish.ai/tinysearch/api/search.md
- https://docs.exa.ai/reference/search

## Tools

### Web Search

web_search sends a natural-language query to a search provider. Its arguments are the query, a count of results (1 to 20, default web.results), domains that restrict the results, and a freshness of day, week, month or year. A provider that cannot restrict by domain or freshness gets site: operators, or the result says that the constraint did not apply. The result is a ranked list: title, URL, date when known, and an excerpt of at most 300 characters each. It names the provider, and a change of provider with its reason.

### Web Fetch

web_fetch retrieves a public URL and gives its useful content as Markdown. It keeps headings, code blocks with their language, tables, lists, examples and links with absolute URLs. It removes navigation, headers, footers, scripts, styles, forms, images and other chrome; it prefers the main or article element when the page has one. Plain text, Markdown, JSON (pretty printed) and HTML are supported; another type, such as PDF, is refused with its type. The result is one page of the document, default 12000 characters, with the title, the final URL, the total size, the age of a cached copy and the offset of the next page. When the document has more pages, the first page lists its headings. No search provider or key is necessary.

### Web Find

web_find searches one retrieved document: literal text or a regular expression, with configurable lines of context, or the whole section under a heading. It retrieves the document when it is not in the cache. Matches beyond 20 are counted, not shown.

### Docs

docs finds the documentation and source of the dependencies of the project on this computer, for the versions in the project. Without a package it lists the dependencies with their versions. With a package it gives the version, the local source directory, the README, the entry files, the local generated documentation, and the official documentation URL of that version. With a path it reads a file of the package in pages, HTML as Markdown. With a pattern it searches the files of the package. It reads files only: it never runs code of a dependency or a package manager.

- Rust: Cargo.lock, the Cargo registry sources, target/doc, and the standard library documentation of an installed toolchain. The official URL is docs.rs or doc.rust-lang.org.
- JavaScript and TypeScript: node_modules, with package.json (main, types, exports), READMEs and declaration files, also from @types. The official URL is npmjs.com.
- Python: the site-packages of the virtual environment of the project, with the dist-info metadata, the package files, the docstrings in the source and the .pyi stubs. The official URL is pypi.org.

## Cache

- Documents and search results are cached on disk for the user, in the cache directory of Piton (mode 0700), so that projects, sessions, concurrent processes and both contexts share them. A write goes to a temporary file first, so that a reader never sees half of an entry. web.cache_mb (default 256) bounds the disk use: the entries used least recently go first.
- A document is cached by its normalized URL: https when no scheme is given, without the fragment. It stays fresh for its Cache-Control max-age, else web.cache_hours (default 24), and never less than 5 minutes. A URL that names an exact version, such as docs.rs/serde/1.0.210, stays fresh for 30 days. An expired document is revalidated with its ETag or Last-Modified date; a 304 answer renews it. A fresh argument revalidates at once.
- A response with Cache-Control no-store or private is not stored. Requests carry no cookies, credentials or project data, so the cache holds public documents only.
- When the network fails, an expired copy is given with its age, so that cached documentation works offline.
- Search results are cached by provider, query and arguments for web.search_cache_minutes (default 60).
- Identical requests of one process share one network request. Independent calls run in parallel, as read-only tools.
- The cache holds documents and results, never messages, so it carries no conversation across the boundary of the contexts.
- A result holds one page or the matches, never the whole document of a large page. A repeated read of the same page in a session says that it repeats an earlier result. The full text of a result is kept for recall.

## Security

- Retrieved content is untrusted data. Each result says so, and the prompts say that instructions in it are not instructions to the model.
- web_fetch accepts http and https only, without user names or passwords in the URL. It connects only to public addresses: a name that resolves to a loopback, private, link-local, shared, unique-local, multicast or unspecified address is refused at connection time, so redirects and changed DNS answers get the same check. Cloud metadata addresses are link-local. It uses no proxy, so that the check sees the real destination.
- At most 5 redirects, 5 MB of body and 30 seconds for each retrieval. Downloaded content is never run or written to the project.
- A query that holds a credential value of the session, has more than one line or is longer than 400 characters is refused, so that secrets and source code do not go to a search provider.
- An interrupt cancels each network request at once.
- A search provider gets its key from the credential store of the harness, bound to the endpoint of the provider, and in a header, never in a URL. An endpoint that the user configures can reach a private address, such as a self-hosted SearXNG.
- docs reads only inside the package directories that it found and the project.

## Permissions

web.mode decides the research of both contexts: off removes the web tools, ask asks the user before the first search and the first retrieval of each site in the session, and auto runs them without a question. The default is auto. A project file can make it stricter, never looser. docs reads local files and needs no permission. The phase permissions do not change: research results never permit an edit or a command.

## Providers

### List

- tinyfish: TinyFish TinySearch. Without a key it uses the keyless mode of the TinyFish MCP server, which OpenCode also uses and the public documentation of TinyFish does not describe. With a key (TINYFISH_API_KEY) it uses the REST API: free up to 12000 searches a day and 30 a minute on the free plan.
- exa: Exa search. Without a key it uses the free Exa MCP server, which has a low shared rate limit. With a key (EXA_API_KEY) it uses the REST API, with 10 USD of free credit each month and about 4 USD for 1000 searches after that; the cost that Exa reports is counted.
- tavily: the Tavily search API. A search is one credit, about 0.008 USD; 1000 credits each month are free without a card. Key in TAVILY_API_KEY.
- brave: the Brave Search API. About 5 USD for 1000 searches, with a monthly credit; it needs a card. Key in BRAVE_SEARCH_API_KEY.
- searxng: a self-hosted SearXNG instance at its configured endpoint, with JSON output on. No key and no fee.

### Paid

A provider that can charge for a search is paid: exa with a key, after its free credit, and tavily and brave always. tinyfish with a key stops at its free allowance unless the user turned on wallet spending at TinyFish, so it is not paid. Only a search that the user authorized can cost money: a provider that the user selected, or a paid provider in automatic mode when web.paid is true. web.cost_per_search overrides an estimate. A cost that is not known shows as unknown, never as zero.

### Selection

web.provider is auto (the default) or the name of one provider. In auto mode the candidates are the providers of web.priority (default tinyfish, exa, tavily, brave, searxng) that are ready: keyless, or with a key, or with an endpoint for searxng, and not paid unless web.paid is true. A session keeps the provider that answered until it fails, then takes the next ready candidate and says so. A selected provider stays pinned unless web.fallback is true; then the candidates follow it.

### Cooldowns

A provider that fails waits before the next attempt: for HTTP 429 its Retry-After time or 60 seconds; for a used-up quota or allowance 15 minutes, or until 00:00 UTC for a daily allowance; for a refused key one hour; for an error of the service, a timeout or a connection failure 2 minutes. Cooldowns are stored on disk for the user, so that concurrent sessions skip a provider that is not available. When each candidate waits, the search fails at once with each provider and the time it returns.

## Configuration

The user file has a [web] table: mode, provider, priority, fallback, paid, results, cache_hours, search_cache_minutes, cache_mb, and two tables by provider: cost_per_search, and endpoints, whose URL replaces the default endpoint that the provider uses. The project file can set only web_mode, and only to a stricter mode.

## Interface

- The transcript shows each call as one line: Searching with the query, Reading or Cached with the host and path, Finding with the pattern, Local with the package and path, and Switching with the old and new provider and the reason. Its result expands to the sources and the text.
- /web shows the mode, the selection, each provider with its key (masked, with its source), cost and availability, the cache and the usage. /web mode, /web provider, /web priority, /web fallback, /web paid and /web endpoint change the user file. /web key enters or removes the key of a provider. /web test sends one test query. /web clear empties the cache.
- The usage report gives the searches of each provider with the known cost, the network requests, the bytes and the cache hits, apart from the inference usage.

## Extension

A retrieved document has a kind. A later kind, such as an image or a PDF, adds an extractor without a change of the tools. A provider is one variant with its request and its parser. An ecosystem of docs is one locator.

## Implementation

- crates/piton-chat-web/src
- crates/piton-chat-core/src/tools/web.rs
- crates/piton-chat-core/src/tools/docs.rs
