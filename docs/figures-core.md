# The figures crates

The figure generators no longer live in the app crate. They are two small crates under `crates/`, so a web page that is
not the verSHion app (bookSHelf's in-page figure editor is the first) can run them as WebAssembly with no egui.

| crate | what it is |
|---|---|
| `crates/figures` (`vershion-figures`) | everything under `figures/` (the registry, params, generators, tests), `fonts`, `layout` (the print-size rule the biology figures use), `model::FigureSpec`, `env_var`. No egui. |
| `crates/figures-wasm` (`vershion-figures-wasm`) | a thin `cdylib`: `list_figures`, `param_schema`, `render_svg`, `render_raw`, `version`. See its README. |
| `vershion` (the app, repo root) | re-exports the old paths (`vershion::figures`, `vershion::fonts`, `crate::model::FigureSpec`, `crate::layout::picture_size_pt`), so nothing that used them changed. |

Figure code moved with `git mv`, so `git log --follow` still finds its history. Old docs and handoffs that say `src/figures/...`
mean `crates/figures/src/figures/...`.

## Running the tests

```sh
cd crates/figures && cargo test --lib              # 3,600+ figure tests (not a workspace member: run it from here)
cd crates/figures && cargo test --profile figtest --lib --features slow-tests    # the slow sweeps and timed renders
cd crates/figures-wasm && cargo test               # the wasm API, natively
cargo test --lib                                   # the app (the Figures tab and everything else)
```

Run the core tests **without** `XDG_DATA_HOME` pointed somewhere empty: the ogive test needs the system Noto Sans.

## Fonts and the wasm build

Label widths come from the real faces, so the SVG a page draws is byte-identical to the desktop's only if the same faces are
there. Six faces decide geometry (Liberation Sans and Serif, Noto Sans; regular and bold). The `embed-measure-faces`
feature compiles them in; `vershion-figures-wasm` turns it on, the app's own web build leaves it off (it fetches them, and sits
near Cloudflare's 25 MiB file limit).

Byte-identity check (done 2026-12-19: 213 of 213 figures, native before and after the move, and wasm against native): dump every
figure natively with `examples/dump_svgs.rs`, then compare with `render_raw(id, '{}')` from the wasm under Node.

## Gotchas that cost time

- `serde_json` needs `float_roundtrip` in `vershion-figures`. The app got it from another crate; standalone, `7.48` read back as
  `7.4799999999999995` and two golden tests failed. The wasm crate sets it too (a test guards it).
- Keep `vershion-figures-wasm` `crate-type = ["cdylib"]`. Adding `"rlib"` made the release wasm 1.7 MB bigger (14.6 MB, not
  12.96 MB) with identical code. `cargo test` still runs a cdylib's unit tests.
- A release wasm build is about 3 minutes on an idle machine and about 70 under heavy load (fat LTO).
- `param_schema` JSON is a contract (`figures/schema.rs`, versioned): bookSHelf's editor builds its controls from it.

## Two app tests that fail at `62265c89` too

`figure_agent::strict_and_docs_tests::prefill_and_geo_friendly_off_keep_the_whole_transcript_byte_identical` (a pinned digest)
and `figuresui::tests::make_editable_ui_tests::make_editable_with_ai_warns_runs_in_the_background_and_uses_or_discards` (the
button needs the AI route set up) fail identically before and after the extraction, on the box it was done on.
