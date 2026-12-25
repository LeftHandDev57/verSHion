# vershion-figures-wasm

verSHion's figure generators as a WebAssembly module, for pages that are not the verSHion app (bookSHelf's in-page figure
editor is the first). No egui, no window: list the figures, read a figure's controls, draw its SVG.

```js
import init, { list_figures, param_schema, render_svg, render_raw, version } from './vershion_figures_wasm.js';
await init();
JSON.parse(list_figures());                         // [{id, subject, title, blurb}, …]
JSON.parse(param_schema('volume-reading'));         // {version, id, title, blurb, params: [{key, label, hint, kind, default}, …]}
render_svg('volume-reading', '{"size":"25 mL","reading":24.3}');   // standalone SVG, with role/title/desc
render_raw('volume-reading', '{}');                 // the generator's own SVG, as the desktop app draws it
```

`params_json` holds only the values that differ from the figure's opening state (what a share link carries). A failure is a
thrown string. The shape of `param_schema` is documented in `crates/figures/src/figures/schema.rs` and versioned.

## Build

```sh
export PATH="$HOME/.cargo/bin:$PATH"          # rustup's cargo; wasm32-unknown-unknown target installed
cd crates/figures-wasm
cargo build --release --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir out target/wasm32-unknown-unknown/release/vershion_figures_wasm.wasm
```

`wasm-bindgen-cli` must match the lockfile's `wasm-bindgen` pin (`=0.2.128`): `cargo install wasm-bindgen-cli --version 0.2.128`.
A release build is about 3 minutes on an idle machine (the fat-LTO profile is slow under load: 70 minutes at load 60) and
the result is about 12 MB (5 MB gzipped), with the six faces the figures measure labels with compiled in. `wasm-opt` is not
used.

## Tests

`cargo test` runs the API natively (unit tests of a cdylib crate run on the host). The figure code itself is tested in `crates/figures`
(`cargo test --lib`), including that every figure has a schema and that `{}` means the opening state.

Byte-identity with the desktop app is checked by dumping every figure natively (`examples/dump_svgs.rs` in the app crate)
and comparing with `render_raw(id, '{}')` from this module under Node: 213 of 213 were identical on 2026-12-19.
