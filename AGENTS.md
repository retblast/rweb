# rweb engineering guide

`rweb` is a native Wayland web browser built with Rust, GPUI, Meniscus, and the
Ladybird LibWeb engine.

<!-- rsuite-agent-layers:start -->
## Agent knowledge layers

**Mandatory Turn-1 read (before your first reply, plan, or edit):** In any
R-suite repository, read these files from `retblast/meniscus` `main` (use
`../meniscus` when it is on `main`; otherwise fetch from raw GitHub `main`):

1. `AGENTS.md` (shared R-suite guide) and `agents/README.md` (topic index).
2. `agents/design-principles.md`, `agents/project-goals.md`, and
   `agents/empirical-research.md`.
3. The role and topic notes from `agents/README.md` that match the current task.

Do not answer, triage, plan, or edit until you have read those files. If a
shared file is unreachable, report the exact failure and stop rather than
guessing rules from memory. Re-read a shared file mid-session when `main` moves
or the task changes topic.

Layer order (a later layer adds local rules and overrides an earlier layer only
where it says so): (1) shared `retblast/meniscus` `AGENTS.md`, (2) shared
`agents/*.md`, (3) this repo's `AGENTS.md`, (4) this repo's `agents/*.md`,
(5) `PLAN.md`, `STATUS.md`, `docs/`, and ADRs.

Source URLs when `../meniscus` is absent or not on `main`:
`https://raw.githubusercontent.com/retblast/meniscus/main/AGENTS.md` and
`https://raw.githubusercontent.com/retblast/meniscus/main/agents/<name>.md`.
Do not use a feature-branch or vendored copy, and do not copy shared text into
another repository. To add shared knowledge, add a flat `agents/*.md` file and
list it in `agents/README.md`. Keep guidance tool- and model-agnostic.
<!-- rsuite-agent-layers:end -->

## Entry points

| Task | Entry point | Evidence |
| --- | --- | --- |
| Ladybird C++ bridge | `build.rs`, `src/backend/` | Compiled shim and engine tests |
| Browser state and tabs | `src/ui/browser_view.rs`, `src/ui/tabs.rs` | Unit tests for navigation, tabs, history, bookmarks |
| Meniscus chrome and UI | `src/ui/`, `docs/mocks/rweb.html` | HTML mock reference and GPUI compile/smoke checks |
| Theme and blur | `src/theme.rs`, `src/blur.rs` | Appearance fallback and blur capability wiring |
| Persistence | `src/store.rs` | Round-trip JSON tests |
| Nix environment | `flake.nix`, `.envrc` | `nix flake check` and `direnv exec . cargo test` |

## Local architecture rules

- Run Cargo inside the direnv/Nix dev shell (`direnv exec . cargo ...` or
  `nix develop --command cargo ...`).
- Ladybird runs out-of-process through `liblagom-webview` (`WebView::Application`
  and `WebView::HeadlessWebView`) with CPU-memory frame presentation
  (`set_presents_from_cpu_memory(true)`).
- Never block the GPUI UI thread on Ladybird IPC, process spawning, or disk I/O.
  The Ladybird `Core::EventLoop` runs on a dedicated named thread.
- Use Meniscus primitives (`pebble` / `button::icon_button`, `controls::field`,
  `widget::status`, `level::Well`, `toast::toast_card`, `compositor::configure_window`)
  instead of custom chrome buttons or surfaces.
- Keep `main.rs` and every `mod.rs` limited to module wiring and `fn main`.
- Return typed `crate::Result<T>` / `crate::Error` with user-readable `Display`.
- Avoid `unwrap()` and `expect()`, including in tests.
