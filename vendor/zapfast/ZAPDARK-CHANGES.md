# ZapFast inside ZapDark

This folder is ZapFast 0.21.3 (https://github.com/crmne/zapfast), MIT licence (see `LICENSE`).
ZapDark builds it automatically as its native WhatsApp engine (see `build.rs` in ZapDark) and
ships it next to the ZapDark program. Left out because ZapDark never builds them: documentation, screenshots, the demo screens
(`src/demo`, `assets/demo`, only compiled with the `demo` feature or for tests), examples, tests
(and the `macos_menu` test entry in `Cargo.toml`), and packaging files other than `packaging/macos`,
`packaging/windows` and `packaging/icons`, which the code includes.

The only change: `Cargo.toml` uses `../opusic-sys`, a copy of opusic-sys 0.7.5 (MIT/BSD, Opus
under BSD-3) whose build script compiles Opus with CMake when CMake is available and links the
system's Opus library otherwise. Opus's optional neural-network model data, unused here, was removed.
