# ps2-chat

Minimal end-to-end encrypted (E2EE) chat for **PlayStation 2** + **Web Browser**.

- **Passwordless server storage:** Both the PS2 and web client derive an **Ed25519** keypair locally from `(username, password, MAC)` and sign a random per-session challenge. The SQLite database stores only the public key.
- **E2EE messages (`ChaCha20-Poly1305`):** Encrypted end-to-end with the shared `E2E Key` (default `rustedps2`) and AAD bound to the **MAC**. The server stores only `(nonce, tag, ciphertext)`.
- **Memory Card vault (`PS2CHAT`):** Automatically saves `Name`, `IP`, `Port`, `Room`, and `Key` encrypted with a key derived from the PS2 **MAC** (the password is never written to disk).

## Server (PC)

```bash
python3 examples/ps2-chat/server/server.py --port 7777 --web-port 8080
```

Uses only the Python 3 standard library.
- **PS2 (TCP):** port `7777`
- **Web Browser (HTTP):** `http://127.0.0.1:8080` or `http://<PC-IP>:8080`

## PS2 / PCSX2 Client

```bash
rps2 build examples/ps2-chat --release
```

- **Setup screen:** `↑/↓` selects field (`Name`, `Password`, `IP`, `Port`), `X` edits, `L1` toggles password visibility, `Select` saves profile to Memory Card, `Start` connects.
- **Chat screen:** `X` opens the bottom-docked 4-layer OSK, right/left analog stick smoothly scrolls history, `Select` opens settings (Mute / Invisible).
- **Server commands (configurable in `server/commands.json`):** `/sala #name` switches room, `/chave new_key` rotates the E2EE key, `/exit` disconnects.
