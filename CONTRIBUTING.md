# Contributing to RustedPS2

Thank you for helping improve **RustedPS2**! Before opening a Pull Request, please review our engineering quality contract in [CONSTRAINTS.md](CONSTRAINTS.md).

## Development Environment

- Rust `stable` (for the CLI, host tests, and offline tools) + `nightly` with `rust-src` (for MIPS `mipsel-sony-ps2-llvm` and IOP `mipsel-sony-ps2-iop` builds).
- `ffmpeg` (optional, only required for `rps2 cook-video`).
- PCSX2 v2.x or real PlayStation 2 hardware (Fat/Slim) for runtime verification.

Install the CLI and check your environment:

```powershell
cargo install --path crates/ps2-cli --force
rps2 doctor
```

## Required Standards

1. **Zero warnings:** `cargo clippy --workspace --all-targets -- -D warnings` must pass cleanly.
2. **Tests:** `cargo test --workspace` must pass 100%.
3. **MIPS builds:** When modifying runtime crates or examples, run `rps2 verify` (or `rps2 build examples/<name> --release`) to ensure zero `f64` symbols and proper R5900 legalization via `ps2-elf-check`.
4. **Modular architecture:** Keep new files concise (under ~350–400 lines) with no `todo!()` / `unimplemented!()`.
5. **PS2 hardware budget:** Never allocate large buffers (> 8 KB) on `main()`'s stack, and keep runtime crates `#![no_std]` with zero external dependencies.
6. **Documentation:** Update the corresponding page under [docs/api/](docs/api/README.md) whenever public APIs change.

## Pull Request Workflow

1. Branch from `main`: `git checkout -b feat/my-feature` or `fix/my-bug`.
2. Use Conventional Commits (`feat:`, `fix:`, `docs:`, `refactor:`, `perf:`).
3. Fill out the Pull Request template and specify where you tested (host, PCSX2, or real PS2).

## License

By submitting a contribution, you agree that it will be licensed under the same dual license as the project (**MIT OR Apache-2.0**).
