## Summary

Briefly describe what changed and why.

## Checklist

- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes with 0 warnings.
- [ ] `cargo test --workspace` passes 100%.
- [ ] New files stay modular and free of `todo!()` / `unimplemented!()`.
- [ ] If runtime crates or examples changed: `rps2 verify` (or `rps2 build --release` + `ps2-elf-check`) passes with 0 `f64` symbols.
- [ ] Documentation (`docs/`) updated if applicable.

## Verification

Specify where this was tested (host, PCSX2, or real PS2 Fat/Slim).
