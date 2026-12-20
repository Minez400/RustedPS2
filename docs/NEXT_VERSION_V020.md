# RustedPS2 — Plano para a Próxima Versão (`v0.2.0`)

> Levantamento técnico gerado a partir da auditoria real do código da versão **`v0.1.0`** (`913164b`).
> Complementa o plano vivo de arquitetura em [ROADMAP_RUSTEDPS2.md](ROADMAP_RUSTEDPS2.md) e respeita os limites de [CONSTRAINTS.md](../CONSTRAINTS.md).

---

## 1. Resumo da Baseline (`v0.1.0`)

- **Workspace:** 17 crates + 7 drivers IOP (`iop/rps2-*`) + 13 exemplos MIPS (`37/37` `Cargo.toml` com licença `MIT OR Apache-2.0`).
- **Qualidade atual:** `clippy -D warnings` (0 avisos), `cargo test --workspace` (0 falhas; 1 teste de rede live com `#[ignore]` em `crates/ps2-tls/tests/live_https_interop.rs`), `0` marcadores `TODO`/`FIXME`/`HACK` em `crates/` e `iop/`, `0` links Markdown quebrados.
- **Pontos de atenção reais encontrados na auditoria:**
  - **20 arquivos `.rs` acima de 520 linhas** (maior: `sig_verify.rs` com 861 linhas).
  - **49 `#[allow(...)]`** em `crates/` e `iop/` (maiores concentrações em `draw.rs` [6] e `world_renderer_pass.rs` [5]).
  - **1 string PT-BR restante no código da CLI:** `crates/ps2-cli/src/proxy_yt_search.rs:296` (`Duracao:`).
  - **Duplicação de UI/fonte nos exemplos:** `.ps2font` copiada em 3 exemplos (`ps2-browser`, `ps2-chat`, `ps2-media-player`) e teclados virtuais (`Osk`) separados.
  - **GitHub Actions bloqueado por billing da conta**, impedindo CI automático e builds macOS (`aarch64`/`x86_64`) na nuvem.

---

## 2. Prioridades da `v0.2.0`

### P0 — Ergonomia do SDK & Reuso (alto impacto para quem usa o RustedPS2)

| # | Recurso | Motivo / Evidência no código | Critério de pronto |
|---|---|---|---|
| 1 | **Fonte PT-BR embutida opcional (`#[ps2::main(font = "ptbr")]` / `set_default_font`)** | Hoje `browser_ui.ps2font`, `chat_ui.ps2font` e `ui.ps2font` são cópias de `11.392 bytes` espalhadas em 3 exemplos. | App novo exibe minúsculas e acentos (`áéíóúçãõ`) sem copiar `.ps2font` manualmente. |
| 2 | **Promover `Osk` (teclado virtual 4 camadas dockado embaixo) para `ps2::ui`** | `examples/ps2-chat/src/osk.rs` já está pronto com `abc`/`ABC`/`SYM`/`ÁÉÇ`, mas isolado em um exemplo. | `ps2::ui::Osk` reutilizado tanto por `ps2-chat` quanto por `ps2-browser`. |
| 3 | **Widgets DRY & `IniFile` genérico em `ps2::config`** | Helpers como `draw_panel`, `draw_progress_bar`, `draw_scrollbar`, `fmt_time_mmss` e parsing `.ini` ainda são reescritos por exemplo. | API enxuta em `ps2::ui` e `ps2::config` (compartilhando o parser com `boot_ini.rs`). |
| 4 | **Streaming externo de `.rpak` (`Assets::mount`) e texturas `PSMT8` em runtime** | Hoje só há `mount_embedded_rpak` e upload direto `RGBA`/`RGB5551`; jogos grandes precisam carregar `.rpak` de `host:`/`cdrom0:`/`mass:`. | `Assets::mount("host:data.rpak")` e `create_psmt8_texture` / `update_psmt8_texture` expostos em `ps2::prelude`. |
| 5 | **Fechar pipeline completo de áudio `.ads` e vídeo `.ps2vid`** | `ps2-media-player` corrigido em `advance_frame()`, mas falta validar `.wav` + `.ads` + `.ps2vid` em reprodução longa e expor `rps2 cook-audio --ads` de forma documentada. | Teste ponta-a-ponta no PCSX2 (áudio + vídeo + seek + pause) sem engasgos e sem `padman: DMA Busy`. |

### P0 — Segurança de Rede (`ps2-tls` / `ps2-net`) & Hardware Real

| # | Recurso | Motivo / Evidência no código | Critério de pronto |
|---|---|---|---|
| 6 | **Validação temporal X.509 (`notBefore`/`notAfter`) via RTC real** | `crates/ps2-tls/src/x509.rs` já extrai `not_before_unix` e `not_after_unix`, mas falta confrontar com `ps2_io::rtc` (com fallback seguro se a bateria CMOS do PS2 estiver descarregada). | Rejeita certificados expirados quando o relógio do PS2 é válido; documenta o modo tolerante quando CMOS está zerada. |
| 7 | **Deadline global HTTP + `Content-Encoding: deflate` + `304`/`204`** | Evita travamento em servidores lentos (*slowloris*) e cobre respostas modernas comuns. | Testes unitários cobrindo timeout global, `deflate` e respostas sem corpo. |
| 8 | **Testes explícitos de `HelloRetryRequest` e `KeyUpdate` bidirecional** | Garante robustez completa do TLS 1.3 (`crates/ps2-tls/tests/rfc_vectors.rs`). | Vetores novos passando em `cargo test -p ps2-tls`. |
| 9 | **Validação em console real (PS2 Fat e Slim)** | Até aqui o foco principal foi PCSX2; confirmar boot logo, Memory Card (`.ico`), `rps2-smap.irx` + `ps2-tls`, `rps2-ata.irx`, `rps2-usb.irx` e `rps2-audio.irx`. | Checklist de hardware real preenchido com resultados por modelo. |

### P1 — Modularização (Zero Monolitos) & Limpeza de `#[allow]`

Top 10 maiores arquivos de produção atuais (`> 580 linhas`) para fatiar progressivamente sem mudar APIs públicas:

| Arquivo | Linhas | Sugestão de divisão |
|---|---:|---|
| `crates/ps2-tls/src/sig_verify.rs` | 861 | Separar `ed25519_verify.rs` e `ecdsa_p256_verify.rs` |
| `crates/ps2-io/src/deflate.rs` | 846 | Separar tabelas Huffman (`deflate_huff.rs`) do loop de decodificação |
| `crates/ps2-engine/src/world_renderer_pass.rs` | 788 | Separar culling/sort da emissão de pacotes GIF/VU1 |
| `examples/cube-clicker/src/game.rs` | 762 | Separar economia/loja (`shop.rs`) e renderização (`render.rs`) |
| `crates/ps2-engine/src/texture.rs` | 703 | Separar gerenciador VRAM do upload/swizzle (`texture_upload.rs`) |
| `crates/ps2/src/draw.rs` | 654 | Separar `Sprite` builder (`sprite_builder.rs`) e primitivas 2D |
| `crates/ps2-tls/src/handshake.rs` | 640 | Separar mensagens (`handshake_msgs.rs`) da máquina de estados |
| `crates/ps2/src/mc_slot.rs` | 623 | Separar framing CRC32 (`mc_framing.rs`) das operações de I/O |
| `crates/ps2-irx/src/pack.rs` | 595 | Separar validação de relocations da serialização `.irx` |
| `iop/rps2-usb/src/ohci_hw.rs` | 585 | Separar init de root hub dos helpers de TD/ED |

- **Redução de `#[allow(...)]`:** atacar os 49 avisos silenciados começando por `crates/ps2/src/draw.rs` (6) e `crates/ps2-engine/src/world_renderer_pass.rs` (5).

### P1 — CLI, Compliance Legal & Internacionalização

- **`THIRD_PARTY_NOTICES.md`:** incluir o texto integral da licença **AFL-2.0** exigido para redistribuição dos módulos `.irx` do `ps2dev/ps2sdk` em `toolchains/irx/`.
- **`rps2 doctor`:** validar também o target `mipsel-sony-ps2-iop`, `llvm-objdump`/`llvm-readelf` e disponibilidade do `ffmpeg` (usado por `rps2 cook-video`).
- **i18n restante:** ajustar `crates/ps2-cli/src/proxy_yt_search.rs:296` (`Duracao:` → `Duration:`) e iniciar tradução gradual de `docs/` para inglês (`docs/en/` ou padrão em inglês + `docs/pt-br/`).
- **CI & Releases multiplataforma:** resolver o billing do GitHub Actions para ativar `ci.yml` e publicar automaticamente os 4 pacotes de `release.yml` (**Windows x86_64**, **Linux x86_64**, **macOS Apple Silicon**, **macOS Intel**).

---

## 3. Critério de Conclusão da `v0.2.0`

- [ ] `cargo clippy --workspace --all-targets -- -D warnings` → **0 avisos**
- [ ] `cargo test --workspace` → **100% passando**
- [ ] `rps2 verify` (todos os 13 exemplos MIPS + `ps2-elf-check`) → **0 símbolos `f64`**
- [ ] Top 5 maiores arquivos abaixo de **400 linhas**
- [ ] `THIRD_PARTY_NOTICES.md` publicado na raiz
- [ ] `ps2-media-player` validado com `.wav`, `.ads` e `.ps2vid` em áudio contínuo
- [ ] GitHub Release `v0.2.0` com pacotes Windows + Linux + macOS e `SHA256SUMS.txt`
