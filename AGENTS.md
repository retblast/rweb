# rweb engineering guide

`rweb` is a native Wayland web browser built with Rust, GPUI, Meniscus, and the
Ladybird LibWeb engine.

<!-- rsuite-agent-layers:start -->
## Agent knowledge layers

This guide is one layer of the R-suite instructions. Load the layers in this
order. A later layer adds local rules and overrides an earlier layer only where
it says so.

1. **Shared R-suite guide** — `retblast/meniscus` `AGENTS.md` on `main`. It
   applies to Meniscus and every R-suite application.
2. **Shared topic notes** — `retblast/meniscus` `agents/*.md` on `main`. Read
   `agents/README.md` for the index, then load the notes for the current task.
3. **Repository guide** — `AGENTS.md` in the current repository. It holds entry
   points, local rules, and overrides.
4. **Repository topic notes** — `agents/*.md` in the current repository. Read
   `agents/README.md` for the index, then load the notes for the current task.
5. **Project documents** — `PLAN.md`, `STATUS.md`, `docs/`, and ADRs remain
   canonical for their subjects.

Read shared layers from the `main` branch of `retblast/meniscus`. Use a sibling
checkout at `../meniscus` when it is on `main`. Otherwise read the file from
GitHub `main`:
`https://raw.githubusercontent.com/retblast/meniscus/main/AGENTS.md` and
`https://raw.githubusercontent.com/retblast/meniscus/main/agents/<name>.md`.
Do not use a feature-branch copy or a vendored copy, and do not copy shared
text into another repository.

Shared files can change during a session when `main` moves. Re-read a shared
file when the task touches its topic. Reloading mid-session is safe and
expected.

To add knowledge, put a Markdown file in `agents/` and list it in
`agents/README.md`. Keep the guidance agnostic to the coding tool and model.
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
