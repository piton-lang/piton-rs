# Guidance packages: source map

Maintainers' catalog of what supports each concrete judgment in the guidance
packages in this directory. The chat harness loads only `*/lib/*.pi`; it never
reads this file, so nothing here reaches an inference request. Do not move it
under a `lib/` directory.

## Classes

Every row carries one class. Keep them apart when you edit a package: a
`.pi` entry should not present a lower class as a higher one.

- **standard**: normative text (W3C WCAG/WGSL/Trace Context, IETF RFCs,
  WHATWG/ECMA, Unicode, POSIX, IEC). Requirements; cite the clause.
- **framework**: documented behaviour of a library, language or tool (Cargo
  book, rustc/std docs, tokio, egui, ratatui, React, Python, Go, PostgreSQL,
  SQLite, Playwright...). True for the stated version; may change.
- **platform**: guidance or convention of a platform or ecosystem (Apple HIG,
  Microsoft Windows guidelines, GNOME/Wayland, terminal conventions such as
  NO_COLOR, web.dev thresholds). Advisory, platform-specific.
- **editorial**: our own engineering preference. No external authority; it is
  defended by the reasoning in the entry. Do not cite a source for it.

Rows are named `file.pi: Entry`. "Version" gives the release the text assumes
and how to re-check it. Packages that are wholly editorial list only their
non-editorial exceptions.

## Updating

- When an entry changes a claim, change its row in the same commit. A new
  concrete claim (API name, number, criterion, version) needs a row.
- Version-sensitive rows (marked **VS**) are re-checked when the project's
  lock file moves past the stated version: read the changelog, then the docs
  for the locked version (`cargo doc --open -p CRATE`, docs.rs/CRATE/VERSION,
  the framework's versioned docs).
- "To verify" items lack a confirmed source; "Suspect" items appear wrong for
  the current release. Resolve them by editing the `.pi` file (spec first),
  then delete the line here.
- Last full pass: 2026-12-17 (egui 0.38.1, eframe 0.38.1, tokio 1.54,
  ratatui 0.30.2, wgpu 31.0.1 checked on docs.rs that day).

---

## cli

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| cli.pi: CliTools | clap 3 `#[clap]` attribute vs clap 4 `#[command]`/`#[arg]` | framework | clap CHANGELOG 4.0.0; docs.rs/clap `_derive` | **VS** clap 4; re-check on clap 5 |
| cli.pi: CliTools | deprecate a flag rather than change its meaning | editorial | | |
| cli.pi: CliOutput | grep model: 0 match, 1 none, 2 error | standard | POSIX `grep` EXIT STATUS (pubs.opengroup.org/onlinepubs/9799919799/utilities/grep.html); POSIX says >1 for error | |
| cli.pi: CliOutput | parsers exit 2 on usage error | framework | clap `Error::exit`; Python `argparse` (`ArgumentParser.error`) | |
| cli.pi: CliOutput | `std::io::IsTerminal`, `isatty()`, `process.stdout.isTTY` | framework | doc.rust-lang.org/std/io/trait.IsTerminal.html; docs.python.org io; nodejs.org/api/tty.html | **VS** Rust >= 1.70 |
| cli.pi: CliOutput | colour off for non-tty, non-empty NO_COLOR, TERM=dumb | platform | no-color.org; TERM=dumb terminfo convention | |
| cli.pi: CliOutput | data on stdout, diagnostics/progress on stderr | editorial | (POSIX defines the streams, not this split) | |
| cli.pi: CliInterrupts | killed by signal => 128+n, 130 for SIGINT | framework | GNU Bash manual "Exit Status"; POSIX only requires >128 | |
| cli.pi: CliInterrupts | SIGKILL cannot be handled | standard | POSIX `signal.h` / `sigaction` | |
| cli.pi: CliInterrupts | Node drops default exit once a SIGINT listener exists | framework | nodejs.org/api/process.html#signal-events | |
| cli.pi: CliInterrupts | Python raises KeyboardInterrupt in main thread; Go `signal.NotifyContext` | framework | docs.python.org/3/library/signal.html; pkg.go.dev/os/signal#NotifyContext | Go >= 1.16 |
| cli.pi: CliInterrupts | Rust ignores SIGPIPE, so `println!` panics on closed pipe | framework | rust-lang/rust issue 62569; unstable book `on-broken-pipe` | **VS** re-check if `-Zon-broken-pipe` stabilises |
| files.pi: AtomicFileWrites | temp file in same dir, `sync_all`, rename over target | standard + framework | POSIX `rename()` atomic replace; docs.rs/tempfile `NamedTempFile::persist` (same filesystem) | |
| files.pi: AtomicFileWrites | `Path::parent` of a bare name is empty | framework | doc.rust-lang.org/std/path/struct.Path.html#method.parent | |
| files.pi: DirtyWorkingTree | `git restore`/`reset --hard`/`clean` discard; reflog keeps reset commits | framework | git-scm.com/docs/git-reset, git-clean, git-reflog | |
| files.pi: DirtyWorkingTree | refuse or warn before overwriting user changes | editorial | | |

## Added on 2026-12-20

Judgments without a row here are editorial, or general knowledge that nobody
checked against a source. This applies to most of the canvas, bevy and ai
entries.

| Entry | Judgment | Class | Source | Note |
|---|---|---|---|---|
| egui: EguiTheme, EguiDrawnSurfaces | style and font calls, `Visuals` and `WidgetVisuals` fields, `gradient_rect`, `with_blur_width`, `Shadow::as_shape`, `StrokeKind` | framework | source of egui and epaint 0.36.2 and 0.37.0 | |
| desktop: PackagingAndSigning | SmartScreen reputation; an EV certificate gives no instant trust since 2024 | platform | learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options | |
| desktop: PackagingAndSigning | package forms of cargo-packager | framework | github.com/crabnebula-dev/cargo-packager README | |
| typescript: NodeRunsTypeScript | type stripping by default since 23.6, stable since 24.12; tsconfig ignored; extensions mandatory; `.tsx` unsupported | framework | nodejs.org/docs/latest-v24.x/api/typescript.html | |
| typescript: ViteAndVitest | `VITE_` values are in the client bundle and are strings | framework | vite.dev/guide/env-and-mode | |
| svelte: SvelteRunes | no `$effect` to synchronize state; only synchronous reads are followed | framework | svelte.dev/docs/svelte/$effect | |
| svelte: SvelteKitBoundaries | no shared state on the server; pure load; server-only modules | framework | svelte.dev/docs/kit/state-management, svelte.dev/docs/kit/server-only-modules | |
| tauri: TauriCommands | capabilities active by default; boundaries by window label; channels for streams | framework | v2.tauri.app/security/capabilities, v2.tauri.app/develop/calling-rust | |

| graphics, games: entries with `sources` | the judgments of the real-time entries | editorial | the brief "Real-time rendering and game development" of 2026-12-20; each entry lists its own sources | a source supports its subject; nobody checked each sentence against it |

## computational-geometry

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| RobustPredicates | adaptive exact orientation/incircle predicates | standard (literature) | Shewchuk 1997, "Adaptive Precision Floating-Point Arithmetic and Fast Robust Geometric Predicates", cs.cmu.edu/~quake/robust.html | |
| RobustPredicates | `robust` crate | framework | docs.rs/robust | |
| ComputationalGeometry | plain float sign wrong near zero | standard | IEEE 754 rounding | |
| RobustPredicates / DegenerateCases | decide topology once; tolerances only for output; degenerate test sets | editorial | (consistent with CGAL's exact-predicates design, cgal.org) | |

## databases

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| concurrency.pi: ConcurrentUpdates | Read Committed is PostgreSQL's default and allows lost update | framework | postgresql.org/docs/current/transaction-iso.html | |
| ConcurrentUpdates | conditional UPDATE re-checks WHERE on newest row version after wait | framework | transaction-iso.html §13.2.1 | |
| ConcurrentUpdates | deadlock SQLSTATE 40P01; serialization failure 40001 | framework | postgresql.org/docs/current/errcodes-appendix.html | |
| ConcurrentUpdates | Read Uncommitted runs as Read Committed | framework | transaction-iso.html (table 13.1 note) | |
| ConcurrentUpdates | retry whole transaction on 40001 | framework | transaction-iso.html §13.2.3; §13.4 | |
| ConcurrentUpdates | SQLite one writer; serializable; SQLITE_BUSY | framework | sqlite.org/isolation.html; sqlite.org/rescode.html#busy | |
| ConcurrentUpdates | deferred BEGIN; SQLITE_BUSY_SNAPSHOT in WAL ignores busy timeout; use BEGIN IMMEDIATE | framework | sqlite.org/lang_transaction.html; rescode.html#busy_snapshot | |
| ConcurrentUpdates | SQLite has no SELECT ... FOR UPDATE | framework | sqlite.org/lang_select.html (absent) | |
| ConcurrentUpdates | version column for cross-request decisions | editorial | (optimistic concurrency, common practice) | |
| integrity.pi: ConstraintsAndTransactions | INSERT ... ON CONFLICT in both engines | framework | postgresql.org/docs/current/sql-insert.html (PG >= 9.5); sqlite.org/lang_upsert.html | **VS** SQLite >= 3.24.0 |
| ConstraintsAndTransactions | SQLite FKs only with per-connection `PRAGMA foreign_keys = ON` | framework | sqlite.org/foreignkeys.html §2 | |
| ConstraintsAndTransactions | type affinity vs STRICT tables | framework | sqlite.org/datatype3.html; sqlite.org/stricttables.html | **VS** STRICT needs SQLite >= 3.37.0 |
| ConstraintsAndTransactions | long transaction blocks SQLite writers, holds PG row locks, delays vacuum | framework | sqlite.org/lockingv3.html; postgresql.org/docs/current/routine-vacuuming.html | |
| migrations.pi: MigrationOrder | most PG ALTER TABLE forms take ACCESS EXCLUSIVE | framework | postgresql.org/docs/current/sql-altertable.html; explicit-locking.html | lock level varies per subcommand and PG version |
| MigrationOrder | ADD COLUMN with volatile default rewrites; non-volatile does not | framework | sql-altertable.html Notes | **VS** non-volatile fast path since PG 11 |
| MigrationOrder | CREATE INDEX CONCURRENTLY: no transaction block; failure leaves INVALID index | framework | postgresql.org/docs/current/sql-createindex.html#SQL-CREATEINDEX-CONCURRENTLY | |
| MigrationOrder | SQLite ALTER TABLE limited; drop column in newer versions; 12-step rebuild | framework | sqlite.org/lang_altertable.html | **VS** DROP COLUMN SQLite >= 3.35.0 |
| MigrationOrder | expand/contract order; down step loses data | editorial | | |
| plans.pi: QueryPlans | EXPLAIN estimates; EXPLAIN ANALYZE executes (wrap writes in BEGIN/ROLLBACK) | framework | postgresql.org/docs/current/sql-explain.html | |
| QueryPlans | SQLite EXPLAIN QUERY PLAN; USING INDEX; USE TEMP B-TREE; ANALYZE / PRAGMA optimize | framework | sqlite.org/eqp.html; sqlite.org/pragma.html#pragma_optimize | output wording changes between releases |
| shapes.pi: QueryShapes | SQLite bound-parameter limit | framework | sqlite.org/limits.html#max_variable_number | **VS** 999 before 3.32.0, 32766 after |
| QueryShapes | each SQLite commit syncs to disk; batch inserts | framework | sqlite.org/faq.html#q19 | |
| QueryShapes | row-value comparison for keyset pagination | framework | sqlite.org/rowvalue.html; PG row constructor comparison | **VS** SQLite >= 3.15.0 (stated in text) |
| QueryShapes | SQLAlchemy `selectinload` | framework | docs.sqlalchemy.org/en/20/orm/queryguide/relationships.html | SQLAlchemy 2.x |
| QueryShapes | keyset over offset; count queries with 1 and 10 parents | editorial | | |

## desktop

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| WindowConventions | Command on macOS, Control on Windows/Linux | platform | Apple HIG "Keyboards"; Microsoft "Keyboard accelerators" (learn.microsoft.com/windows/apps/design/input/keyboard-accelerators) | |
| WindowConventions | macOS app menu holds About, Settings, Quit; one global menu bar | platform | Apple HIG "The menu bar" (developer.apple.com/design/human-interface-guidelines/the-menu-bar) | "Settings" naming since macOS 13 |
| WindowConventions | Windows/Linux per-window menus, Exit in File | platform | Microsoft Windows app design (menus); GNOME HIG (developer.gnome.org/hig) | GNOME HIG now prefers primary menu over menubar |
| WindowConventions | Redo Shift+Cmd+Z; Windows Ctrl+Y, often Shift+Ctrl+Z | platform | support.apple.com/en-us/102650 (Mac shortcuts); Microsoft keyboard shortcuts | |
| WindowConventions | system keys (app switch, hide, Alt+F4) unavailable to apps | platform | Apple HIG Keyboards; Microsoft keyboard guidelines | |
| WindowConventions | last window close quits on Windows/Linux; macOS doc apps keep running | platform | Apple HIG "Quitting"/AppKit `applicationShouldTerminateAfterLastWindowClosed` | |
| WindowConventions | Wayland apps cannot set their own window position | standard | xdg-shell protocol (wayland.app/protocols/xdg-shell) | |
| WindowConventions | unsaved-work check on every close route; logical units for geometry | editorial | | |
| PixelsAndScale | fractional scales (1.25, 1.5) need physical-pixel rounding for hairlines | platform | Microsoft "High DPI desktop application development"; Wayland `wp-fractional-scale-v1` | |
| PixelsAndScale | check at 100/125-150/200 % | editorial | | |
| UiThreadWork | toolkit state only on the UI thread | framework | each toolkit's docs (GTK, Qt, winit, AppKit main-thread rule) | |
| CustomControlAccess | Rust toolkits expose a11y through AccessKit, sometimes behind a feature | framework | accesskit.dev; egui `accesskit` feature (docs.rs/egui) | **VS** check feature flag per toolkit version |
| CustomControlAccess | Accessibility Inspector (macOS), Accessibility Insights (Windows), Accerciser (Linux) | platform | developer.apple.com (Xcode tools); accessibilityinsights.io; gitlab.gnome.org/GNOME/accerciser | |

## egui

All egui rows checked against docs.rs egui/eframe 0.38.1 and the egui CHANGELOG
(github.com/emilk/egui/blob/main/CHANGELOG.md). Re-check with
`cargo doc --open -p egui` for the locked version.

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| Egui | read the egui version in Cargo.lock first | editorial | | |
| EguiIds | `push_id`, `id_salt`, `ComboBox::from_id_salt`; older `id_source` | framework | CHANGELOG 0.29.0 ("id_source is now called id_salt") | **VS** egui >= 0.29 |
| EguiIds | `Options::warn_on_id_clash` (on in debug builds) | framework | docs.rs/egui/0.38.1/egui/struct.Options.html | **VS** 0.38 |
| EguiIds | `Ui::id` deprecated for `Ui::scope_id` | framework | CHANGELOG 0.37.0 (rename); docs.rs Ui (deprecated) | **VS** egui >= 0.37 |
| EguiIds | eframe `App::ui` replaces `update` | framework | CHANGELOG 0.34.0 (update deprecated); docs.rs eframe 0.38.1 `App` (only `ui` required) | **VS** eframe >= 0.34; `update` gone in 0.38 |
| EguiInputOwnership | `Context::egui_wants_keyboard_input` (older `wants_keyboard_input`) | framework | docs.rs/egui/0.38.1 Context | **VS** 0.38; rename version: To verify |
| EguiInputOwnership | `consume_shortcut`, `lost_focus` + Enter, `drag_started/delta/stopped`, `zoom_delta` | framework | docs.rs/egui InputState, Response | |
| EguiInputOwnership | `drag_delta` is the movement since the previous frame; `total_drag_delta` exists from 0.36, `press_origin` before | framework | egui src/response.rs (doc comment of `drag_delta`, `total_drag_delta`), src/input_state/mod.rs | read in 0.29.1, 0.31.1, 0.36.2, 0.38.1 |
| EguiInputOwnership | `Options::zoom_with_keyboard` default true (Cmd +/-/0) | framework | docs.rs/egui/0.38.1 Options | **VS** 0.38 (web backend sets false) |
| EguiPaintAndText | `allocate_painter`, `allocate_exact_size`, `painter_at` | framework | docs.rs/egui Ui | |
| EguiPaintAndText | `Shape::Noop` slot + `Painter::set` for background behind content | framework | docs.rs/egui Painter::add/set | |
| EguiPaintAndText | `Context::layer_painter` with higher LayerId | framework | docs.rs/egui Context | |
| EguiPaintAndText | `layout_no_wrap`/`layout`/`galley`; layout memoized | framework | docs.rs/egui Painter; egui `Fonts` galley cache | |
| EguiPaintAndText | `Label::wrap`, `Label::truncate` (full text on hover) | framework | docs.rs/egui Label | **VS** |
| EguiPaintAndText | `Painter::round_to_pixel_center` | framework | docs.rs/egui/0.38.1 Painter | **VS** |
| EguiPaintAndText | default fonts lack many scripts | framework | docs.rs/egui FontDefinitions | |
| EguiRepaintAndIdle | reactive repaint; `request_repaint`, `request_repaint_after`, `request_repaint_of`; `animate_bool` requests repaints | framework | docs.rs/egui Context | |
| EguiRepaintAndIdle | repaint every frame burns a core; wake from worker thread | editorial | | |
| EguiFrameCost | `ScrollArea::show_rows`; egui_extras `TableBuilder` | framework | docs.rs/egui ScrollArea; docs.rs/egui_extras | |
| EguiFrameCost | cache formatted row text by revision key | editorial | | |

## engineering

Wholly **editorial**: change.pi, design.pi, evidence.pi, runtime.pi,
worked.pi (CleanChange, TraceTheOperation, FailureDiagnosis, ChangeKinds,
PreparatoryRefactoring, EveryPathOfAFeature, KnowledgeBoundaries,
AuthoritativeState, CacheDesign, ExplicitLifecycles, DistinctValues,
AccidentalSimilarity, NamesAndComments, InterfaceEvolution, BuildOrAdopt,
DurableContext, PerformanceInvestigation, DataMovement, DiscriminatingTests,
EvidenceLimits, ReviewFindings, ReadingFailingChecks, ErrorBoundaries,
ResourceOwnership, BoundedConcurrency, ParallelWork, StaleResults, the four
Worked* entries). Several echo published practice (preparatory refactoring
and "make the change easy" from Fowler, *Refactoring* 2nd ed.; semantic
versioning at semver.org for InterfaceEvolution) but no entry depends on an
external authority. Keep them free of version-sensitive API claims; those
belong in the language packages.

## go

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| go.pi: Go | per-iteration loop variables only when go.mod declares go >= 1.22 | framework | go.dev/doc/go1.22#language; go.dev/blog/loopvar-preview | **VS** go 1.22 |
| Go | gofmt, go vet, go test | framework | pkg.go.dev/cmd/gofmt, cmd/vet | |
| concurrency.pi: GoConcurrency | producer goroutine stops on `ctx.Done()`; `defer cancel()` | framework | pkg.go.dev/context; go.dev/blog/pipelines | |
| GoConcurrency | `context.WithoutCancel` | framework | pkg.go.dev/context#WithoutCancel | **VS** Go >= 1.21 |
| GoConcurrency | errgroup `WithContext`, `SetLimit` | framework | pkg.go.dev/golang.org/x/sync/errgroup | **VS** SetLimit in x/sync 2022+ |
| GoConcurrency | `sync.WaitGroup.Go` | framework | go.dev/doc/go1.25#sync | **VS** Go >= 1.25 |
| GoConcurrency | `go test -race` | framework | go.dev/doc/articles/race_detector | |
| GoConcurrency | every goroutine has an owner that can stop it | editorial | | |
| errors.pi: GoErrorsAndInterfaces | `%w`, `errors.Is`/`As`; sentinels io.EOF, sql.ErrNoRows, fs.ErrNotExist | framework | pkg.go.dev/errors; go.dev/blog/go1.13-errors | Go >= 1.13 |
| GoErrorsAndInterfaces | `errors.Join` and several `%w` in one format | framework | go.dev/doc/go1.20#errors | **VS** Go >= 1.20 |
| GoErrorsAndInterfaces | typed nil pointer in an error interface is non-nil | framework | go.dev/doc/faq#nil_error | |
| GoErrorsAndInterfaces | log or return, not both | editorial | | |

## graphics

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| Graphics | sRGB storage, blending/lighting in linear space | standard | IEC 61966-2-1 (sRGB transfer function) | |
| Graphics | no per-frame allocation/resource creation; frame budget | editorial | | |
| GraphicsVerification / VisualReview | observe rendered output; state test is not visual evidence; capture discovery, not mandatory | editorial | | |
| materials.pi: BackdropMaterial | chain of backdrop, blur, displacement, tint, highlights, foreground; blur before displaced sampling; reduced-resolution separable or down/up-sample blur | editorial | | |
| materials.pi: MaterialEvidence | a moving high-contrast pattern separates tint, static texture, blur and displacement; limits of frames | editorial | | |

## historical-interfaces

The styles describe past systems in our own words. The package holds no image
and no text of the source. Each style was checked against a sample of the
screenshots, not against all of them. A font name that a screenshot cannot
confirm comes from general knowledge.

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| every entry in styles/ | layout, frames, controls and icons of the named system | platform | screenshots at guidebookgallery.org, read in December 2026 | the release that the entry names |
| every entry in styles/ | hex values in palette | platform | pixels of the same screenshots | defaults of that release; many systems let the user change them |
| HistoricalStyle | identify, adapt and author rules | editorial | | |

## interface

Most of this package is editorial design judgment. Rows list the claims with
an outside source; unlisted entries in direction.pi, critiques.pi,
verification.pi and the remaining practices are **editorial**.

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| access.pi: AccessibilityBasics | WCAG criteria are requirements; APG and platform guides advisory | standard | w3.org/TR/WCAG22 (conformance); w3.org/WAI/ARIA/apg ("not normative") | WCAG 2.2 (2023) |
| AccessibilityBasics | names, not colour alone, large text/zoom, reduced motion | standard | WCAG 2.2 4.1.2, 1.4.1, 1.4.4, 2.3.3 (AAA) | |
| access.pi: ModalFocus | focus trapped in modal, returned on close | platform | APG Dialog (Modal) pattern | advisory |
| access.pi: FocusAfterRemoval | focus to the continuing control when the opener is gone | platform | APG Dialog (Modal) pattern, focus on close | advisory |
| access.pi: FocusEvidence | what a focus query, a keyboard run and a screenshot each show | editorial | | |
| visual.pi: TypographySystem | 45-75 characters per line | editorial | typographic convention (Bringhurst, *The Elements of Typographic Style* §2.1.2) | |
| visual.pi: NumbersAndAlignment | `font-variant-numeric: tabular-nums` needs font `tnum` | standard | w3.org/TR/css-fonts-4 (font-variant-numeric); OpenType `tnum` feature | |
| NumbersAndAlignment | `Intl.NumberFormat` | standard | ECMA-402 | |
| visual.pi: ColorRoles | colour not the only cue | standard | WCAG 2.2 SC 1.4.1 Use of Color (A) | |
| visual.pi: ContrastInContext | 4.5:1 normal, 3:1 large text; ratios not rounded | standard | WCAG 2.2 SC 1.4.3 (AA) and "Understanding 1.4.3" | |
| ContrastInContext | 3:1 for UI components and focus indicators | standard | WCAG 2.2 SC 1.4.11 Non-text Contrast (AA) | |
| ContrastInContext | native/terminal UIs follow platform guidance | platform | Apple HIG Color/Accessibility; Microsoft Fluent contrast | |
| states.pi: MotionDesign | respect reduced-motion setting; frame-rate independent | standard + platform | Media Queries 5 `prefers-reduced-motion`; Apple HIG Motion; WCAG 2.3.3 (AAA) | |
| states.pi: Localization | placeholders, word order; platform locale library | framework | ECMA-402 `Intl`; ICU MessageFormat (unicode-org.github.io/icu) | |
| interaction.pi: CommandsAndMenus | Cmd on macOS, Ctrl elsewhere; mnemonics Alt+letter on Windows/Linux | platform | Apple HIG Keyboards; Microsoft "Access keys" | |
| interaction.pi: KeyboardFocus | Space toggles, Shift/Ctrl+arrows extend selection | platform | APG Listbox / Grid keyboard interaction | advisory |
| interaction.pi: TextInputAndShortcuts | toolkit text-input features vary by version | framework | the toolkit's docs | **VS** |
| interaction.pi: Editable* / StableRowIdentity / SearchAndFilters / ReadingPosition / Forms* | | editorial | | |
| states.pi: AsyncFeedback / DestructiveActions / StateCatalogue / ResponsiveLayout | | editorial | | |
| verification.pi: all | capture states, intermediate frames | editorial | | |

## networking

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| retries.pi: RetryDecisions | GET, HEAD, OPTIONS, PUT, DELETE idempotent; clients SHOULD NOT auto-retry non-idempotent requests without knowing it is safe | standard | RFC 9110 §9.2.2 (also lists TRACE) | |
| RetryDecisions | honour `Retry-After` | standard | RFC 9110 §10.2.3 | |
| RetryDecisions | 429 Too Many Requests; 503 | standard | RFC 6585 §4; RFC 9110 §15.6.4 | |
| RetryDecisions | idempotency key per logical operation | platform | IETF draft-ietf-httpapi-idempotency-key-header (Internet-Draft, not normative); Stripe API docs | draft status: re-check |
| RetryDecisions | exponential backoff with full jitter, capped | editorial | (cf. AWS Architecture Blog "Exponential Backoff And Jitter") | |
| RetryDecisions | retry in one layer; unknown outcome after timeout on a write | editorial | | |
| contracts.pi: HttpContracts | 4xx client error, except 408/429; 5xx says nothing certain about a write | standard | RFC 9110 §15.5, §15.5.9 (408), §15.6 | |
| HttpContracts | problem details `type`/`detail` | standard | RFC 9457 (obsoletes RFC 7807) | |
| HttpContracts | offset pagination shifts; prefer cursor/keyset | editorial | | |

## observability

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| SlowStepDiagnosis | W3C `traceparent` header for correlation | standard | w3.org/TR/trace-context (W3C Recommendation) | Level 1; Level 2 in progress |
| SlowStepDiagnosis | `tracing` span does not follow `tokio::spawn`; use `Instrument` | framework | docs.rs/tracing `Instrument`; tracing "in asynchronous code" section | **VS** tracing 0.1 |
| SlowStepDiagnosis | p99 of a few dozen samples is noise; averages hide the tail | editorial | | |
| PrivateTelemetry | no credentials or personal data in telemetry | editorial | (cf. OWASP Logging Cheat Sheet) | |
| PartialMetrics | zero denominator undefined; show coverage | editorial | | |

## piton

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| piton.pi: PitonEngineering, DeclarationBoundaries | spec first; one declaration per concept | editorial | this repo's CLAUDE.md "Specification First" | |
| piton.pi: MovedDeclarations | `piton diff` reports a move as removed + added | framework | spec/scope/tooling/cli/Diff.pi | changes with this repo |
| piton.pi: SpecLandmarks | `piton: Name` comments link code to declarations | framework | spec/instructions/Specification.pi; spec/scope/tooling/cli/Query.pi | changes with this repo |
| piton.pi | `piton check`, `piton query` | framework | spec/scope/tooling/cli/Check.pi, Query.pi | changes with this repo |
| work.pi: CompileTimeSpecData | `piton compile` feeding build scripts | framework | spec/scope/tooling/cli/Compile.pi, spec/scope/tooling/cargo/ | changes with this repo |
| work.pi: BehaviourOrDefect, OperationConstraints | | editorial | | |

Re-check against the specification with `piton query NAME` when those
declarations change; the specification is the authority, not this table.

## python

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| asyncio.pi: PythonAsyncio | `asyncio.to_thread` for blocking calls | framework | docs.python.org/3/library/asyncio-task.html#asyncio.to_thread | **VS** Python >= 3.9 |
| PythonAsyncio | `asyncio.TaskGroup` cancels siblings and waits | framework | docs.python.org/3/library/asyncio-task.html#task-groups | **VS** Python >= 3.11 |
| PythonAsyncio | `asyncio.timeout` (else `wait_for`) | framework | docs.python.org/3/library/asyncio-task.html#timeouts | **VS** Python >= 3.11 |
| PythonAsyncio | `except*` | standard | PEP 654 | **VS** Python >= 3.11 |
| PythonAsyncio | `httpx.AsyncClient` | framework | python-httpx.org/async | |
| pitfalls.pi: PythonPitfalls | defaults evaluated once at `def` | framework | docs.python.org/3/reference/compound_stmts.html#function-definitions | |
| PythonPitfalls | dataclass list default raises; use `default_factory` | framework | docs.python.org/3/library/dataclasses.html#mutable-default-values | 3.11 widened the check to any unhashable default |
| PythonPitfalls | late-binding closures in loops | framework | docs.python.org/3/faq/programming.html (lambdas in a loop) | |
| PythonPitfalls | resources closed by `with`, GC closes late; ResourceWarning | framework | docs.python.org/3/library/exceptions.html#ResourceWarning | |
| PythonPitfalls | `importlib.metadata.version`, `__file__` to find the installed copy | framework | docs.python.org/3/library/importlib.metadata.html | Python >= 3.8 |
| python.pi: Python | read interpreter and installed versions first | editorial | | |

## react

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| react.pi: React | `useOptimistic`, `useActionState` need React 19 | framework | react.dev/reference/react/useOptimistic, useActionState; react.dev/blog/2024/12/05/react-19 | **VS** React 19 |
| React | `useEffectEvent` stable in 19.2 | framework | react.dev/reference/react/useEffectEvent; react.dev/blog/2025/10/01/react-19-2 | **VS** React 19.2 |
| effects.pi: EffectsAndSync | effects only to sync with external systems | framework | react.dev/learn/you-might-not-need-an-effect | |
| EffectsAndSync | stale closure; updater form `setCount(c => c + 1)` | framework | react.dev/reference/react/useState#updating-state-based-on-the-previous-state | |
| EffectsAndSync | StrictMode double-invokes effects in dev | framework | react.dev/reference/react/StrictMode | |
| effects.pi: ReactStaleResponses | ignore flag / AbortController in effect cleanup | framework | react.dev/learn/synchronizing-with-effects#fetching-data | |
| ReactStaleResponses | TanStack Query passes AbortSignal; v5 `placeholderData: keepPreviousData` | framework | tanstack.com/query/v5/docs/framework/react/guides/migrating-to-v5; .../guides/query-cancellation | **VS** TanStack Query 5 |
| optimistic.pi: OptimisticUpdates | `useOptimistic` setter inside `startTransition`/Action, else warning | framework | react.dev/reference/react/useOptimistic | **VS** React 19 |
| OptimisticUpdates | `If-Match` precondition | standard | RFC 9110 §13.1.1 | |
| OptimisticUpdates | Zustand 5: selector returning new object needs `useShallow` | framework | zustand.docs.pmnd.rs/migrations/migrating-to-v5 | **VS** Zustand 5 |
| OptimisticUpdates | Redux warns when selector returns new reference | framework | react-redux.js.org/api/hooks (development mode checks) | **VS** react-redux >= 8.1 |
| OptimisticUpdates | roll back only the failed item; profile before memo | editorial | | |
| state.pi: DerivedState | derive during render, not via effect | framework | react.dev/learn/you-might-not-need-an-effect | |
| DerivedState | React Compiler memoizes automatically | framework | react.dev/learn/react-compiler | **VS** Compiler 1.0 (2025) |
| DerivedState | `act()` and Testing Library flush effects | framework | react.dev/reference/react/act; testing-library.com | |
| state.pi: ComponentStateOwnership | state kept by tree position and key; random key remounts | framework | react.dev/learn/preserving-and-resetting-state | |

## rust

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| build.pi: RustBuild | measure the build kind before tuning; never `cargo clean` to diagnose | editorial | | |
| build.pi: BuildAnatomy | phases: resolution, build scripts, proc macros, front end, codegen, link, tests | framework | rustc-dev-guide.rust-lang.org (overview); Cargo book "Build Scripts" | |
| BuildAnatomy | each `tests/*.rs` is its own crate and binary | framework | doc.rust-lang.org/cargo/reference/cargo-targets.html#integration-tests | |
| BuildAnatomy | doc-test grouping depends on edition and toolchain | framework | Rust 2024 edition guide "Combined doctests" | **VS** edition 2024 |
| build.pi: CargoInvestigation | `cargo tree -d` lists duplicate versions | framework | doc.rust-lang.org/cargo/commands/cargo-tree.html | |
| CargoInvestigation | `cargo build -v` prints Fresh/Dirty with a reason | framework | Cargo source `fingerprint::dirty_reason` | **VS** version that added Dirty: To verify |
| CargoInvestigation | -Z flags need nightly | framework | doc.rust-lang.org/cargo/reference/unstable.html | |
| build.pi: CargoTimings | `--timings` writes target/cargo-timings/cargo-timing.html | framework | doc.rust-lang.org/cargo/reference/timings.html | **VS** stable since Cargo 1.60; output path may move |
| build.pi: RebuildCauses | `CARGO_LOG=<fingerprint module>=info`, path from the Cargo FAQ | framework | doc.rust-lang.org/cargo/faq.html#why-is-cargo-rebuilding-my-code | **VS** module moved to `cargo::compiler::fingerprint` on nightly (was `cargo::core::compiler::fingerprint`) |
| RebuildCauses | rustflags/env changes cause rebuilds; duplicates do not | framework | Cargo FAQ; Cargo book "Environment variables" | |
| build.pi: TargetDirectory | incremental data per profile; `CARGO_TARGET_DIR`, `build.target-dir` | framework | doc.rust-lang.org/cargo/reference/config.html#buildtarget-dir; build-cache.html | |
| build.pi: CompileCost | generics monomorphize per type; inner non-generic fn pattern as in `fs::read` | framework | std source `fs::read`; rustc-dev-guide "Monomorphization" | |
| CompileCost | split crates only when the split cuts rebuild work | editorial | | |
| build.pi: BuildScripts | `rerun-if-changed`/`rerun-if-env-changed`; no line => rerun on any package file | framework | doc.rust-lang.org/cargo/reference/build-scripts.html#rerun-if-changed | |
| BuildScripts | `cargo::` prefix needs Rust 1.77; older MSRV uses `cargo:` | framework | build-scripts.html#outputs-of-the-build-script; Rust 1.77 release notes | **VS** Rust 1.77 |
| BuildScripts | write generated files to `OUT_DIR` only | framework | build-scripts.html#outputs-of-the-build-script | |
| build.pi: SpecDataInBuild | `piton compile --dependencies` in build.rs | framework | spec/scope/tooling/cargo/; spec/scope/tooling/cli/Compile.pi | changes with this repo |
| idioms.pi: BorrowDiagnosis | E0499, E0502, E0505 meanings | framework | doc.rust-lang.org/error_codes/E0499.html (and E0502, E0505) | |
| BorrowDiagnosis | `split_at_mut`, `get_disjoint_mut` | framework | doc.rust-lang.org/std/primitive.slice.html#method.get_disjoint_mut | **VS** Rust >= 1.86 |
| BorrowDiagnosis | `mem::take`, `Option::take`, `Vec::retain_mut` | framework | std docs | `retain_mut` Rust >= 1.61 |
| idioms.pi: RustTypesForInvariants, OwnershipChoices | enum states over flag combos; newtypes where confusion is real | editorial | | |
| idioms.pi: RustApiDesign | `as_`/`to_`/`into_` conversion naming | platform | Rust API Guidelines C-CONV (rust-lang.github.io/api-guidelines/naming.html) | |
| idioms.pi: RustErrors | `io::Error` lacks the path; add context | framework | std::io::Error docs; docs.rs/anyhow `Context` | |
| RustErrors | an error either displays its cause or returns it from `source()`, not both | platform | Rust API Guidelines C-GOOD-ERR; std::error::Error docs | |
| RustErrors | don't expose `anyhow::Error` from a library | editorial | (anyhow README advice) | |
| idioms.pi: RustCratesAndFeatures | honour `rust-version` and `rust-toolchain`; compare "since" with MSRV | framework | doc.rust-lang.org/cargo/reference/rust-version.html; rust-lang.github.io/rustup/overrides.html | |
| idioms.pi: UnsafeChanges | `// SAFETY:` comments, measure before unsafe | editorial | (cf. clippy `undocumented_unsafe_blocks`) | |
| performance.pi: RustHotPaths | `Vec::with_capacity`; `fmt::Write` into String cannot fail; `chars().nth` is O(n) | framework | std docs | |
| performance.pi: RustSharedData | `Arc::make_mut` copy-on-write; `sync_channel` bounded; `thread::scope` | framework | std docs | `thread::scope` Rust >= 1.63 |
| RustSharedData | spawned thread stack smaller than main's; `Box::new([0; N])` may build on stack, `vec!` does not | framework | doc.rust-lang.org/std/thread/#stack-size (2 MiB default) | |
| performance.pi: RustMeasurement | no timing from debug builds; `Instant`; `std::hint::black_box` | framework | std docs | `black_box` Rust >= 1.66 |
| review.pi: RustChecks | rustfmt on one file needs `--edition` | framework | github.com/rust-lang/rustfmt (README) | |
| RustChecks | `#[expect(lint)]` | framework | doc.rust-lang.org/reference/attributes/diagnostics.html#the-expect-attribute | **VS** Rust >= 1.81 |
| RustChecks | don't run `cargo update` or raise rust-version | editorial | | |
| rust.pi: Rust | follow the crate's edition, lints and error style | editorial | | |

## security

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| Security | server enforces authorization; deny on failure | standard | OWASP ASVS 5.0 (owasp.org/www-project-application-security-verification-standard), access-control chapter; OWASP Top 10 A01 | ASVS 5.0 (2025): chapter numbering changed from 4.0.3 |
| Security | established libraries for crypto, password hashing, tokens; check algorithms/expiry | standard | OWASP ASVS 5.0 cryptography and token chapters; RFC 8725 (JWT BCP) | |
| boundaries.pi: TrustBoundaries | bind SQL parameters; argument vector, not shell string | platform | OWASP SQL Injection Prevention and OS Command Injection Defense cheat sheets (cheatsheetseries.owasp.org) | |
| boundaries.pi: UntrustedContent | fetched pages, repo files, tool output are data, not instructions | platform | OWASP Top 10 for LLM Applications 2025, LLM01 Prompt Injection | |
| boundaries.pi: PolicyVsProse | enforce policy in tools and permissions, not prompt text | editorial | | |
| boundaries.pi: SecretsAndRedaction | drop Authorization, Cookie, Set-Cookie, Proxy-Authorization | standard | RFC 9110 §11.6.2, §11.7.2; RFC 6265 | |
| SecretsAndRedaction | allowlist fields; strip URL userinfo and secret query values | platform | OWASP Logging Cheat Sheet | |
| SecretsAndRedaction | rotate after exposure; history rewrite is not enough | platform | OWASP Secrets Management Cheat Sheet | |
| SecretsAndRedaction | redacting `Debug` impl for secret types | editorial | | |

## terminal

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| TerminalLayout / CritiqueTerminalSession | design for 80 columns, test 80x24 and 120x40 | editorial | (80x24 is the VT100 default) | |
| TerminalLayout | `Constraint::Length`, `Constraint::Fill` | framework | docs.rs/ratatui layout::Constraint | **VS** `Fill` since ratatui 0.26 |
| CritiqueTerminalSession | cargo test prints no percentage | framework | libtest output (doc.rust-lang.org/cargo/commands/cargo-test.html) | |
| TerminalInputRouting | Alt+letter and Esc+letter can be the same bytes | standard | ECMA-48 / xterm ctlseqs (invisible-island.net/xterm/ctlseqs) | |
| TerminalInputRouting | kitty keyboard protocol removes ambiguity where supported | platform | sw.kovidgoyal.net/kitty/keyboard-protocol | |
| TerminalStreaming | `Viewport::Inline`, `Terminal::insert_before` | framework | docs.rs/ratatui/0.30.2 (Viewport, Terminal) | **VS** ratatui 0.30 |
| TerminalLifecycle | `ratatui::run` wraps init/restore (and panic hook) around a closure | framework | docs.rs/ratatui/0.30.2 (crate root) | **VS** added in 0.30 |
| TerminalLifecycle | restore what you enabled (mouse, bracketed paste, keyboard flags, cursor) in a panic hook that chains | framework | docs.rs/crossterm; std::panic::set_hook / take_hook | |
| TerminalLifecycle | `std::process::exit` skips destructors | framework | doc.rust-lang.org/std/process/fn.exit.html | |
| TerminalLifecycle | raw mode: Ctrl+C/Ctrl+Z arrive as keys, no SIGINT/SIGTSTP | standard | POSIX General Terminal Interface (ISIG), Base Definitions ch. 11 | |
| TerminalLifecycle | SIGTERM/SIGHUP via signal-hook or `tokio::signal` | framework | docs.rs/signal-hook; docs.rs/tokio signal | |
| TerminalLifecycle | Ctrl+Z: restore, then SIGTSTP; re-enter on SIGCONT; Windows has no job control | standard | POSIX job control (SIGTSTP/SIGCONT) | |
| TerminalText | width via unicode-width, graphemes via unicode-segmentation; emoji/VS16/ambiguous widths vary | standard | UAX #11 East Asian Width; UAX #29; UTS #51 | terminal behaviour varies |
| TerminalColor | NO_COLOR set and non-empty => no colour | platform | no-color.org | |
| TerminalColor | COLORTERM=truecolor/24bit suggests 24-bit | platform | github.com/termstandard/colors (de facto) | |
| TerminalColor | 16 ANSI colours follow the theme; `Color::Reset` keeps default bg | framework | ECMA-48 SGR; docs.rs/ratatui style::Color | |
| TerminalVerification | `TestBackend` with `Terminal::new` | framework | docs.rs/ratatui backend::TestBackend | |

## tokio

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| tokio.pi: AsyncRust | check the installed tokio version's docs | editorial | | |
| tokio.pi: BlockingWork | blocking calls stall the worker; `spawn_blocking`; each `tokio::fs` call is a blocking-pool hop | framework | docs.rs/tokio task::spawn_blocking; tokio::fs module docs | |
| tokio.pi: BoundedQueues | bounded mpsc `send().await` back-pressure; `Sender::capacity` | framework | docs.rs/tokio sync::mpsc | |
| lifecycle.pi: TaskOwnership | cancel token, bounded wait, abort; abort stops only at next await; no effect on spawn_blocking | framework | docs.rs/tokio JoinHandle::abort; docs.rs/tokio-util CancellationToken | |
| TaskOwnership | dropping a handle does not stop the task/thread/child/server request | framework | docs.rs/tokio JoinHandle ("detached on drop") | |
| lifecycle.pi: LocksAcrossAwait | std Mutex for short sections; tokio Mutex only across await; std guard is !Send | framework | docs.rs/tokio sync::Mutex ("Which kind of mutex should you use?") | |
| lifecycle.pi: CancellationSafety | recv, accept, read, read_buf safe; read_exact, read_to_end, read_to_string, write_all not; lock/acquire lose queue place | framework | docs.rs/tokio macro.select ("Cancellation safety") | **VS** checked tokio 1.54 |
| CancellationSafety | create future before loop and `tokio::pin!` | framework | docs.rs/tokio macro.select (resuming an async operation) | |
| examples.pi: WorkedCancelSubprocess | `kill_on_drop` default false; reaping best-effort | framework | docs.rs/tokio process::Command::kill_on_drop | **VS** checked 1.54 |
| WorkedCancelSubprocess | `Child::kill().await` = kill then wait | framework | docs.rs/tokio process::Child::kill | |
| WorkedCancelSubprocess | `Command::process_group(0)` (Unix); job object on Windows | framework | docs.rs/tokio process::Command::process_group; learn.microsoft.com Job Objects | **VS** tokio >= 1.26 |
| examples.pi: WorkedUiFreeze, StaleWorkerResults | generation counter; repaint after send | editorial | | |

## typescript

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| types.pi: UnknownAtBoundaries | types erased; `JSON.parse`/`response.json()` untyped | framework | typescriptlang.org/docs/handbook | |
| UnknownAtBoundaries | `strict` enables `useUnknownInCatchVariables` | framework | typescriptlang.org/tsconfig#useUnknownInCatchVariables | **VS** TS >= 4.4 |
| types.pi: UnionsAndNarrowing | `strictNullChecks`; `?.`, `??` vs `||` | standard | ECMA-262 (ES2020 optional chaining, nullish coalescing) | |
| UnionsAndNarrowing | inferred type predicates so `filter(x => x !== undefined)` narrows | framework | TypeScript 5.5 release notes | **VS** TS >= 5.5 |
| UnionsAndNarrowing | exhaustive switch with `never` | framework | TS handbook "Narrowing" (exhaustiveness checking) | |
| promises.pi: PromiseOwnership | `Promise.all` vs `allSettled` | standard | ECMA-262 (ES2020 allSettled) | |
| PromiseOwnership | abort rejects with "AbortError"; `AbortSignal.timeout` gives "TimeoutError"; `AbortSignal.any` | standard | dom.spec.whatwg.org#interface-AbortSignal; fetch.spec.whatwg.org | **VS** runtime support: Node >= 20.3 for `any`, check browser targets |
| PromiseOwnership | unhandled rejection crashes Node | framework | nodejs.org/api/cli.html#--unhandled-rejectionsmode | **VS** default `throw` since Node 15 |
| typescript.pi: TypeScript | follow tsconfig and module system | editorial | | |

## web

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| semantics.pi: WebAccessibility | WCAG 2.2 A/AA/AAA criteria are requirements; APG is advice | standard | w3.org/TR/WCAG22; w3.org/WAI/ARIA/apg | WCAG 2.2 |
| WebAccessibility | native elements before ARIA; ARIA changes semantics only | standard | w3.org/TR/using-aria (first rule); W3C ARIA in HTML | |
| WebAccessibility | `aria-hidden` on focusable content misleads | standard | WAI-ARIA 1.2 `aria-hidden` | |
| WebAccessibility | `aria-describedby`, `aria-invalid`; live region present before text | framework | WAI-ARIA 1.2; MDN "ARIA live regions" (AT behaviour) | |
| WebAccessibility | 2.4.11 Focus Not Obscured, 2.5.7 Dragging, 2.5.8 Target Size 24x24 CSS px, 3.3.7 Redundant Entry, 3.3.8 Accessible Authentication | standard | WCAG 2.2 (all AA except 3.3.7 at A) | new in 2.2 |
| WebAccessibility | reflow at 320 CSS px; text to 200% | standard | WCAG 2.2 SC 1.4.10, 1.4.4 | |
| WebAccessibility | `:focus-visible` | standard | w3.org/TR/selectors-4 | |
| WebAccessibility | axe as smoke test only | editorial | | |
| semantics.pi: SemanticHtml | use the project's component library | editorial | | |
| layout.pi: IntrinsicLayout | flex items' automatic min size; `1fr` = `minmax(auto,1fr)`; `min-width: 0` / `minmax(0,1fr)` | standard | w3.org/TR/css-flexbox-1 §4.5; w3.org/TR/css-grid-1 (flexible lengths) | |
| IntrinsicLayout | `100vh` includes area behind browser bars; `dvh`/`svh` | standard | w3.org/TR/css-values-4 (viewport-percentage lengths) | |
| IntrinsicLayout | title tooltip not reachable by keyboard/touch | framework | HTML spec `title` attribute note | |
| IntrinsicLayout | measure prose with ch/rem; container queries | editorial | | |
| layout.pi: StackingAndScrolling | opacity<1, transform, filter, isolation create stacking contexts | standard | CSS 2.1 Appendix E; MDN "Stacking context" | |
| StackingAndScrolling | `showModal()` and `popover` render in the top layer | standard | html.spec.whatwg.org (top layer, popover) | |
| StackingAndScrolling | CSS anchor positioning is newer | standard | w3.org/TR/css-anchor-position-1 | **VS** browser support |
| StackingAndScrolling | sticky within nearest scroll container and parent box | standard | w3.org/TR/css-position-3 | |
| loading.pi: LoadingAndLayoutShift | `width`/`height` attributes reserve aspect ratio | standard | HTML spec + CSS `aspect-ratio` mapping | |
| LoadingAndLayoutShift | CLS, LCP; web-vitals `onCLS`/`onLCP` | platform | web.dev/articles/cls; github.com/GoogleChrome/web-vitals | **VS** web-vitals 4+ API names |
| loading.pi: InputResponsiveness | INP good <= 200 ms at p75; `onINP` with attribution | platform | web.dev/articles/inp | **VS** thresholds may change |
| InputResponsiveness | `scheduler.yield()` where supported, else `setTimeout` | framework | developer.mozilla.org/docs/Web/API/Scheduler/yield | **VS** browser support |
| visualtest.pi: WebVisualTesting | `toHaveScreenshot` disables CSS animations, hides caret, waits for two equal captures; `mask`, `stylePath` | framework | playwright.dev/docs/api/class-pageassertions (toHaveScreenshot); playwright.dev/docs/test-snapshots | **VS** `stylePath` Playwright >= 1.41 |
| WebVisualTesting | `document.fonts.ready` | standard | w3.org/TR/css-font-loading-3 | |
| WebVisualTesting | baselines per OS/browser/headless mode | framework | playwright.dev/docs/test-snapshots | |
| web.pi: WebUi | narrow window, zoom 200% checks | editorial | | |

## wgpu

| Entry | Claim | Class | Source | Version |
|---|---|---|---|---|
| Wgpu | create pipelines/layouts/samplers once; `queue.write_buffer` | framework | docs.rs/wgpu Queue::write_buffer | |
| Wgpu | WGSL `vec3<f32>` aligned to 16 bytes | standard | w3.org/TR/WGSL "Alignment and Size" | |
| Wgpu | `bytemuck` with `repr(C)` and explicit padding | framework | docs.rs/bytemuck (Pod) | |
| Wgpu | results of `get_current_texture`: outdated → reconfigure, lost → new surface or device; read the locked version | framework | docs.rs/wgpu/31.0.1 `CurrentSurfaceTexture` | **VS** |
| Wgpu | validation layer; uncaptured error names the call | framework | docs.rs/wgpu Device::on_uncaptured_error; InstanceFlags::VALIDATION | |
| Wgpu | sRGB surface format applies transfer function; shader writes linear | standard | WebGPU spec (w3.org/TR/webgpu) texture formats `-srgb`; IEC 61966-2-1 | |
| integration.pi: EguiWgpuRendering | `wgpu_render_state` of the eframe creation context; pipelines in `callback_resources` of the renderer | framework | eframe src/epi.rs (`CreationContext::wgpu_render_state`); egui-wgpu src/lib.rs (`RenderState::renderer`), src/renderer.rs (`Renderer::callback_resources`) | read in egui-wgpu and eframe 0.31.1 and 0.38.1 |
| integration.pi: EguiWgpuRendering | `Callback::new_paint_callback(rect, impl CallbackTrait)`; `prepare` before the render pass with the encoder; `paint` into egui's render pass | framework | egui-wgpu src/renderer.rs (`CallbackTrait::prepare`, `finish_prepare`, `paint`) | 0.31.1 and 0.38.1 |
| integration.pi: EguiWgpuRendering | paint information in physical pixels: viewport, clip rect, `pixels_per_point`, `screen_size_px` | framework | epaint src/shapes/paint_callback.rs (`PaintCallbackInfo::viewport_in_pixels`, `clip_rect_in_pixels`) | 0.31.1 |

---

## To verify

- egui: the release that renamed `Context::wants_keyboard_input` to
  `egui_wants_keyboard_input` (present in 0.38.1; not in the CHANGELOG
  portion read).
- egui: `Label::truncate` shows the full text on hover in 0.38 (docs.rs Label).
- rust/build.pi: the Cargo release that added the "Dirty ... reason" line to
  `cargo build -v`; whether `cargo report rebuilds` (seen in Cargo source) is
  stable and worth naming.
- rust/build.pi: current path of the timings report (`target/cargo-timings/`).
- tokio: release that added `Command::process_group` (believed 1.26).
- networking: status of the Idempotency-Key Internet-Draft.
- security: ASVS 5.0 chapter names for access control, cryptography and
  tokens before citing numbers.
- web: web-vitals major version whose `onINP` attribution fields the text
  assumes.

## Suspect

- None open. The wgpu surface-error claim was rephrased version-neutrally on 2026-12-17 after this pass.
