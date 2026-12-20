# ps2-chat

Chat simples e criptografado (E2EE) para **PlayStation 2** + **Navegador Web**.

- **Login sem senha armazenada no servidor:** PS2 e navegador derivam uma chave **Ed25519** localmente a partir de `(nome, senha, MAC)` e assinam um desafio aleatório por sessão. O banco SQLite guarda só a chave pública.
- **Mensagens E2EE (`ChaCha20-Poly1305`):** cifradas ponta-a-ponta com `Chave E2E` (padrão `rustedps2`) e AAD ligado ao **MAC**. O servidor armazena apenas `(nonce, tag, ciphertext)`.
- **Cofre no Memory Card (`PS2CHAT`):** salva automaticamente `Nome`, `IP`, `Porta`, `Sala` e `Chave` cifrados com chave derivada do **MAC** do PS2 (a senha não vai para o disco).

## Servidor (PC)

```bash
python3 examples/ps2-chat/server/server.py --port 7777 --web-port 8080
```

Usa apenas biblioteca padrão do Python 3.
- **PS2 (TCP):** porta `7777`
- **Navegador (HTTP):** `http://127.0.0.1:8080` ou `http://<IP-DO-PC>:8080`

## Cliente PS2 / PCSX2

```bash
rps2 build examples/ps2-chat
```

- **Setup (4 campos):** `↑/↓` escolhe (`Nome`, `Senha`, `IP`, `Porta`), `X` edita, `L1` mostra/oculta senha, `Select` salva perfil no MC, `Start` conecta.
- **Chat:** `X` escreve, `R2` manda `"Oi! Tudo bem?"`, `L1/R1` rola histórico, `Select` desconecta.
- **Comandos no chat:** `/sala #nome` troca de sala, `/chave nova_chave` troca a chave E2EE.
