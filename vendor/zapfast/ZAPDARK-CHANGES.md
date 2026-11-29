# ZapFast inside ZapDark

This folder is ZapFast 0.21.3 (https://github.com/crmne/zapfast), MIT licence (see `LICENSE`).
ZapDark builds it automatically as its native WhatsApp engine (see `build.rs` in ZapDark) and
ships it next to the ZapDark program. Documentation and screenshots were left out.

The only change: `Cargo.toml` uses `../opusic-sys`, a copy of opusic-sys 0.7.5 (MIT/BSD, Opus
under BSD-3) whose build script compiles Opus with CMake when CMake is available and links the
system's Opus library otherwise. Opus's optional neural-network model data, unused here, was removed.
