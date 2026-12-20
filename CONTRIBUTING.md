# Contribuindo com o RustedPS2

Obrigado por contribuir com o **RustedPS2**! Antes de abrir um Pull Request, leia nosso contrato técnico em [CONSTRAINTS.md](CONSTRAINTS.md).

## Ambiente Recomendado

- Rust `stable` (para CLI, testes de host e ferramentas) + `nightly` com `rust-src` (para builds MIPS `mipsel-sony-ps2-llvm` e IOP `mipsel-sony-ps2-iop`).
- `ffmpeg` (opcional, necessário apenas para o subcomando `rps2 cook-video`).
- PCSX2 v2.x ou PlayStation 2 real (Fat/Slim) para testes de execução.

Instale a CLI e verifique o ambiente:

```powershell
cargo install --path crates/ps2-cli --force
rps2 doctor
```

## Padrões Obrigatórios

1. **Zero avisos:** `cargo clippy --workspace --all-targets -- -D warnings` deve passar limpo.
2. **Testes:** `cargo test --workspace` deve passar 100%.
3. **Builds MIPS:** Ao modificar crates runtime ou exemplos, execute `rps2 verify` (ou `rps2 build examples/<nome> --release`) para garantir zero símbolos `f64` e legalização R5900 via `ps2-elf-check`.
4. **Arquitetura modular:** Mantenha novos arquivos enxutos (abaixo de 350–400 linhas) e sem `todo!()` / `unimplemented!()`.
5. **Regras do PS2:** Nunca aloque buffers grandes (> 8 KB) na stack de `main()` e mantenha os crates runtime `#![no_std]` sem dependências externas.
6. **Documentação:** Atualize a página correspondente em [docs/api/](docs/api/README.md) ao criar ou alterar APIs públicas.

## Fluxo de Pull Request

1. Crie uma branch a partir de `main`: `git checkout -b feat/minha-melhoria` ou `fix/meu-bug`.
2. Faça commits claros no padrão Conventional Commits (`feat:`, `fix:`, `docs:`, `refactor:`, `perf:`).
3. Preencha o template de Pull Request e informe em qual ambiente testou (host, PCSX2 ou console real).

## Licença

Ao enviar uma contribuição, você concorda que ela será licenciada sob a mesma licença dupla do projeto (**MIT OR Apache-2.0**).
