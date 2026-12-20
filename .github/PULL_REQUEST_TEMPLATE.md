## Summary

Briefly describe what changed and why.

## Checklist (`CONSTRAINTS.md`)

- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes with 0 warnings.
- [ ] `cargo test --workspace` passes 100%.
- [ ] New files follow modular architecture (< 400 lines) with no `todo!()` / `unimplemented!()`.
- [ ] If runtime crates or examples changed: `rps2 verify` (or `rps2 build --release` + `ps2-elf-check`) passes with 0 `f64` symbols.
- [ ] Documentation and relative links (`docs/`) updated if applicable.

## Verification

Specify where this was tested (host, PCSX2, or real PS2 Fat/Slim).
