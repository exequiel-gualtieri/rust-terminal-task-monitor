# Website

`public/` is the whole site, with no build step: English in the root and Spanish in `es/`.

The panel on the page is the program's own `src/tui.rs` compiled to WebAssembly, with the made-up processes from `examples/simulation`. If you change the drawing, rebuild it from the repository root:

```powershell
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown --manifest-path web/Cargo.toml
Copy-Item web/target/wasm32-unknown-unknown/release/taskmon_web.wasm web/public/taskmon.wasm
```

To view it locally, use any static server, for example `python -m http.server -d web/public`.

The fonts are Doto, Atkinson Hyperlegible Next and JetBrains Mono. Their licenses are in `public/fonts/LICENSES.txt`.
