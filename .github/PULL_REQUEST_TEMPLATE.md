## Resumo

Descreva de forma objetiva o que foi alterado e o motivo.

## Checklist (`CONSTRAINTS.md`)

- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passou com 0 avisos.
- [ ] `cargo test --workspace` passou 100%.
- [ ] Novos arquivos seguem arquitetura modular (sem monolitos > 400 linhas) e sem `todo!()` / `unimplemented!()`.
- [ ] Se alterou código runtime/exemplos MIPS: `rps2 verify` (ou `rps2 build --release` + `ps2-elf-check`) passou com 0 símbolos `f64`.
- [ ] Documentação e links relativos (`docs/`) atualizados, se aplicável.

## Testes realizados

Informe se foi testado em host, PCSX2 ou console real (Fat/Slim).
