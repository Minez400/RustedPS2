#!/usr/bin/env python3
"""Servidor de chat zero-storage + E2EE para PS2 e Navegador (somente stdlib Python 3).

- Porta TCP (padrao 7777): clientes PS2 (`ps2-chat.elf`)
- Porta HTTP (padrao 8080): interface Web ao vivo (`http://localhost:8080`)
  com login Ed25519 e cifragem ChaCha20-Poly1305 direto no navegador.
"""

import argparse
import hashlib
import hmac
import http.server
import json
import os
import re
import socketserver
import sqlite3
import threading
import time
import urllib.parse

from commands import CommandRegistry
from web_ui import HTML_PAGE

HISTORY = 30
WEB_SESSION_TTL = 20.0
NAME_RE = re.compile(r"^[A-Za-z0-9_.-]{1,15}$")
ROOM_RE = re.compile(r"^#[A-Za-z0-9_-]{1,14}$")
HEX_RE = re.compile(r"^[0-9a-fA-F]+$")

# ---------- RFC 8032 Ed25519 puro em Python stdlib ----------

_P = (1 << 255) - 19
_L = (1 << 252) + 27742317777372353535851937790883648493
_D = (-121665 * pow(121666, -1, _P)) % _P
_D2 = (2 * _D) % _P
_SQRT_M1 = pow(2, (_P - 1) // 4, _P)
_BX = 15112221349535400772501151409588531511454012693041857206046113283949847762202
_BY = (4 * pow(5, -1, _P)) % _P
_B_PT = (_BX, _BY, 1, (_BX * _BY) % _P)
_ID_PT = (0, 1, 1, 0)


def _ed_add(p1, p2):
    x1, y1, z1, t1 = p1
    x2, y2, z2, t2 = p2
    a = ((y1 - x1) * (y2 - x2)) % _P
    b = ((y1 + x1) * (y2 + x2)) % _P
    c = (t1 * _D2 * t2) % _P
    d = (2 * z1 * z2) % _P
    e = (b - a) % _P
    f = (d - c) % _P
    g = (d + c) % _P
    h = (b + a) % _P
    return ((e * f) % _P, (g * h) % _P, (f * g) % _P, (e * h) % _P)


def _ed_mul(scalar, pt):
    acc = _ID_PT
    base = pt
    while scalar > 0:
        if scalar & 1:
            acc = _ed_add(acc, base)
        base = _ed_add(base, base)
        scalar >>= 1
    return acc


def _ed_decompress(raw):
    if len(raw) != 32:
        return None
    sign = raw[31] >> 7
    y = int.from_bytes(raw, "little") & ((1 << 255) - 1)
    if y >= _P:
        return None
    y2 = (y * y) % _P
    u = (y2 - 1) % _P
    v = (_D * y2 + 1) % _P
    v3 = pow(v, 3, _P)
    v7 = (v3 * v3 * v) % _P
    x = (u * v3 * pow((u * v7) % _P, (_P - 5) // 8, _P)) % _P
    vx2 = (v * x * x) % _P
    if vx2 != u:
        if vx2 != (-u) % _P:
            return None
        x = (x * _SQRT_M1) % _P
        if (v * x * x) % _P != u:
            return None
    if x == 0 and sign == 1:
        return None
    if (x & 1) != sign:
        x = _P - x
    return (x, y, 1, (x * y) % _P)


def _ed_compress(pt):
    x, y, z, _ = pt
    zi = pow(z, -1, _P)
    xn = (x * zi) % _P
    yn = (y * zi) % _P
    out = bytearray(yn.to_bytes(32, "little"))
    out[31] |= (xn & 1) << 7
    return bytes(out)


def ed25519_verify(pk, msg, sig):
    if len(pk) != 32 or len(sig) != 64:
        return False
    r_bytes = sig[:32]
    s = int.from_bytes(sig[32:], "little")
    if s >= _L:
        return False
    a_pt = _ed_decompress(pk)
    r_pt = _ed_decompress(r_bytes)
    if a_pt is None or r_pt is None:
        return False
    k = int.from_bytes(hashlib.sha512(r_bytes + pk + msg).digest(), "little") % _L
    lhs = _ed_compress(_ed_mul(s, _B_PT))
    rhs = _ed_compress(_ed_add(r_pt, _ed_mul(k, a_pt)))
    return hmac.compare_digest(lhs, rhs)


# ---------- Banco SQLite e estado compartilhado ----------

clients = {}       # tcp_handler -> (name, room, mac_hex, invisible)
web_sessions = {}  # token -> {"name": str, "room": str, "mac": str, "seen": float}
web_challenges = {}  # challenge_hex -> (name, mac_hex, expires_at)
state_lock = threading.Lock()
db_lock = threading.Lock()
db = None
cmd_registry = CommandRegistry(os.path.join(os.path.dirname(os.path.abspath(__file__)), "commands.json"))


def init_db(path):
    conn = sqlite3.connect(path, check_same_thread=False)
    cols = [r[1] for r in conn.execute("PRAGMA table_info(messages)").fetchall()]
    if cols and "ct_hex" not in cols:
        conn.execute("ALTER TABLE messages RENAME TO messages_v1_legacy")
    conn.execute(
        "CREATE TABLE IF NOT EXISTS users("
        "name TEXT PRIMARY KEY, pubkey_hex TEXT NOT NULL, last_mac TEXT NOT NULL, created_at INTEGER NOT NULL)"
    )
    conn.execute(
        "CREATE TABLE IF NOT EXISTS messages("
        "id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, room TEXT NOT NULL, "
        "user TEXT NOT NULL, mac TEXT NOT NULL, nonce_hex TEXT NOT NULL, "
        "tag_hex TEXT NOT NULL, ct_hex TEXT NOT NULL)"
    )
    conn.execute("CREATE INDEX IF NOT EXISTS idx_messages_room_id ON messages(room, id)")
    conn.commit()
    return conn


def is_hex(s, n_bytes):
    return len(s) == n_bytes * 2 and bool(HEX_RE.match(s))


def normalize_room(raw):
    r = "".join(c if 32 <= ord(c) < 127 else "?" for c in (raw or "#geral")).strip()[:15]
    if not r:
        r = "#geral"
    if not r.startswith("#"):
        r = "#" + r
    return r if ROOM_RE.match(r) else "#geral"


def verify_and_login_user(name, mac_hex, nonce_bytes, pk_hex, sig_hex):
    if not NAME_RE.match(name):
        return False, "Nome invalido (use A-Z, 0-9, _ . -)"
    if not is_hex(mac_hex, 6):
        return False, "MAC invalido"
    if not is_hex(pk_hex, 32) or not is_hex(sig_hex, 64):
        return False, "Assinatura malformada"
    msg = (
        b"ps2-chat-login:"
        + name.encode("ascii")
        + b"\t"
        + bytes.fromhex(mac_hex)
        + nonce_bytes
    )
    if not ed25519_verify(bytes.fromhex(pk_hex), msg, bytes.fromhex(sig_hex)):
        return False, "Falha na assinatura Ed25519"

    with db_lock:
        row = db.execute("SELECT pubkey_hex FROM users WHERE name = ?", (name,)).fetchone()
        if row is None:
            db.execute(
                "INSERT INTO users(name, pubkey_hex, last_mac, created_at) VALUES (?,?,?,?)",
                (name, pk_hex, mac_hex, int(time.time())),
            )
            db.commit()
            return True, "Conta criada (Ed25519; senha nao guardada)"
        if not hmac.compare_digest(row[0].lower(), pk_hex):
            return False, "Senha ou MAC nao confere para este usuario"
        db.execute("UPDATE users SET last_mac = ? WHERE name = ?", (mac_hex, name))
        db.commit()
        return True, "Autenticado por desafio Ed25519"


def send_tcp(handler, line):
    try:
        handler.wfile.write((line + "\n").encode("utf-8", "replace"))
        handler.wfile.flush()
    except OSError:
        pass


def online_names_in_room(room):
    now = time.time()
    with state_lock:
        expired = [t for t, s in web_sessions.items() if now - s["seen"] > WEB_SESSION_TTL]
        for t in expired:
            web_sessions.pop(t, None)
        names = {n for _, (n, r, _, inv) in clients.items() if r == room and not inv}
        names |= {s["name"] for s in web_sessions.values() if s["room"] == room}
        targets = [h for h, (_, r, _, _) in clients.items() if r == room]
    return sorted(names), targets


def broadcast_room(room, line):
    with state_lock:
        targets = [h for h, (_, r, _, _) in clients.items() if r == room]
    for h in targets:
        send_tcp(h, line)


def broadcast_online(room):
    names, targets = online_names_in_room(room)
    payload = "ONLINE\t" + ",".join(names)
    for h in targets:
        send_tcp(h, payload)


def store_and_broadcast_msg(room, user, mac_hex, nonce_hex, tag_hex, ct_hex):
    if (
        not is_hex(nonce_hex, 12)
        or not is_hex(tag_hex, 16)
        or len(ct_hex) == 0
        or len(ct_hex) > 256
        or len(ct_hex) % 2 != 0
        or not HEX_RE.match(ct_hex)
    ):
        return False, "Pacote E2EE invalido"
    with db_lock:
        db.execute(
            "INSERT INTO messages(ts, room, user, mac, nonce_hex, tag_hex, ct_hex) VALUES (?,?,?,?,?,?,?)",
            (int(time.time()), room, user, mac_hex, nonce_hex, tag_hex, ct_hex),
        )
        db.commit()
    broadcast_room(room, f"M\t{user}\t{mac_hex}\t{nonce_hex}\t{tag_hex}\t{ct_hex}")
    return True, None


def send_room_history(handler, room):
    with db_lock:
        rows = db.execute(
            "SELECT user, mac, nonce_hex, tag_hex, ct_hex FROM messages "
            "WHERE room = ? ORDER BY id DESC LIMIT ?",
            (room, HISTORY),
        ).fetchall()
    for user, mac, nonce_hex, tag_hex, ct_hex in reversed(rows):
        send_tcp(handler, f"M\t{user}\t{mac}\t{nonce_hex}\t{tag_hex}\t{ct_hex}")


# ---------- Servidor TCP (PS2) ----------

class TcpHandler(socketserver.StreamRequestHandler):
    def handle(self):
        name = None
        room = "#geral"
        mac_hex = ""
        pending = None

        try:
            for raw in self.rfile:
                line = raw.decode("utf-8", "replace").rstrip("\r\n")
                parts = line.split("\t")
                cmd = parts[0]

                if cmd == "PING":
                    send_tcp(self, "PONG")
                    continue

                if name is None:
                    if cmd == "HELLO" and len(parts) >= 4:
                        cand_name = parts[1].strip()
                        cand_mac = parts[2].strip().lower()
                        cand_room = normalize_room(parts[3])
                        if not NAME_RE.match(cand_name):
                            send_tcp(self, "ERR\tNome invalido (use A-Z, 0-9, _ . -)")
                            return
                        if not is_hex(cand_mac, 6):
                            send_tcp(self, "ERR\tMAC invalido")
                            return
                        nonce = os.urandom(24)
                        pending = (cand_name, cand_mac, cand_room, nonce)
                        send_tcp(self, "CHALLENGE\t" + nonce.hex())
                    elif cmd == "AUTH" and pending is not None and len(parts) >= 3:
                        cand_name, cand_mac, cand_room, nonce = pending
                        ok, info = verify_and_login_user(
                            cand_name, cand_mac, nonce, parts[1].strip().lower(), parts[2].strip().lower()
                        )
                        if not ok:
                            send_tcp(self, f"ERR\t{info}")
                            return
                        name, mac_hex, room = cand_name, cand_mac, cand_room
                        invisible = False
                        pending = None
                        with state_lock:
                            clients[self] = (name, room, mac_hex, invisible)
                        exit_cmd = cmd_registry.primary_exit_command()
                        send_tcp(self, f"OK\t{info}")
                        send_tcp(self, f"S\tSala {room} | {exit_cmd} p/ sair | /help")
                        send_room_history(self, room)
                        broadcast_room(room, f"S\t{name} entrou")
                        broadcast_online(room)
                        print(f"[PS2 +] {name} mac={mac_hex} room={room} ip={self.client_address[0]}", flush=True)
                    else:
                        send_tcp(self, "ERR\tAutenticacao obrigatoria")
                        return
                    continue

                if cmd == "MSG" and len(parts) >= 4:
                    ok, err = store_and_broadcast_msg(
                        room, name, mac_hex,
                        parts[1].strip().lower(), parts[2].strip().lower(), parts[3].strip().lower(),
                    )
                    if not ok:
                        send_tcp(self, f"ERR\t{err}")
                elif cmd == "INVIS" and len(parts) >= 2:
                    new_inv = parts[1].strip() in ("1", "true", "on")
                    if new_inv != invisible:
                        invisible = new_inv
                        with state_lock:
                            clients[self] = (name, room, mac_hex, invisible)
                        send_tcp(self, f"INVIS\t{1 if invisible else 0}")
                        send_tcp(self, "S\tModo invisivel: " + ("ON" if invisible else "OFF"))
                        broadcast_online(room)
                elif cmd == "CMD" and len(parts) >= 2:
                    names, _ = online_names_in_room(room)
                    res = cmd_registry.dispatch(parts[1], name, room, len(names))
                    if not res:
                        continue
                    act = res.get("action")
                    if act == "exit":
                        send_tcp(self, "BYE\t" + res.get("message", "Voce saiu do chat."))
                        return
                    if act == "toggle_invisible":
                        invisible = not invisible
                        with state_lock:
                            clients[self] = (name, room, mac_hex, invisible)
                        send_tcp(self, f"INVIS\t{1 if invisible else 0}")
                        send_tcp(self, "S\tModo invisivel: " + ("ON" if invisible else "OFF"))
                        broadcast_online(room)
                    elif act == "clear":
                        send_tcp(self, "CLEAR")
                    elif act == "reply":
                        txt = res.get("text", "")
                        if res.get("broadcast"):
                            broadcast_room(room, f"S\t{txt}")
                        else:
                            send_tcp(self, f"S\t{txt}")
                elif cmd == "JOIN" and len(parts) >= 2:
                    new_room = normalize_room(parts[1])
                    if new_room == room:
                        continue
                    old_room = room
                    room = new_room
                    with state_lock:
                        clients[self] = (name, room, mac_hex, invisible)
                    if not invisible:
                        broadcast_room(old_room, f"S\t{name} saiu para {room}")
                    broadcast_online(old_room)
                    send_tcp(self, f"S\tSala {room}")
                    send_room_history(self, room)
                    if not invisible:
                        broadcast_room(room, f"S\t{name} entrou")
                    broadcast_online(room)
        except OSError:
            pass
        finally:
            with state_lock:
                removed = clients.pop(self, None)
            if removed:
                rname, rroom, _, rinv = removed
                if not rinv:
                    broadcast_room(rroom, f"S\t{rname} saiu")
                broadcast_online(rroom)
                print(f"[PS2 -] {rname}", flush=True)


class TcpServer(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True


# ---------- Servidor HTTP (Navegador) ----------

class WebHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        pass

    def _send_json(self, code, obj):
        body = json.dumps(obj).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _read_json(self):
        n = int(self.headers.get("Content-Length", "0"))
        if n <= 0 or n > 16384:
            return None
        try:
            return json.loads(self.rfile.read(n).decode("utf-8"))
        except Exception:
            return None

    def do_GET(self):
        parsed = urllib.parse.urlparse(self.path)
        if parsed.path == "/":
            body = HTML_PAGE.encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return

        if parsed.path == "/api/state":
            qs = urllib.parse.parse_qs(parsed.query)
            room = normalize_room((qs.get("room") or ["#geral"])[0])
            try:
                since = int((qs.get("since") or ["0"])[0])
            except ValueError:
                since = 0
            tok = (qs.get("token") or [""])[0]
            if tok:
                with state_lock:
                    if tok in web_sessions:
                        web_sessions[tok]["seen"] = time.time()
                        web_sessions[tok]["room"] = room

            online, _ = online_names_in_room(room)
            with db_lock:
                if since <= 0:
                    rows = db.execute(
                        "SELECT id, ts, user, mac, nonce_hex, tag_hex, ct_hex FROM messages "
                        "WHERE room = ? ORDER BY id DESC LIMIT ?",
                        (room, HISTORY),
                    ).fetchall()
                    rows.reverse()
                else:
                    rows = db.execute(
                        "SELECT id, ts, user, mac, nonce_hex, tag_hex, ct_hex FROM messages "
                        "WHERE room = ? AND id > ? ORDER BY id ASC LIMIT ?",
                        (room, since, HISTORY),
                    ).fetchall()
            msgs = [
                {
                    "id": r[0], "ts": r[1], "user": r[2], "mac": r[3],
                    "nonce_hex": r[4], "tag_hex": r[5], "ct_hex": r[6],
                }
                for r in rows
            ]
            self._send_json(200, {"room": room, "online": online, "messages": msgs})
            return

        self.send_error(404)

    def do_POST(self):
        data = self._read_json()
        if data is None:
            self._send_json(400, {"ok": False, "error": "JSON invalido"})
            return

        if self.path == "/api/challenge":
            name = str(data.get("name", "")).strip()
            mac = str(data.get("mac", "")).strip().lower()
            if not NAME_RE.match(name) or not is_hex(mac, 6):
                self._send_json(400, {"ok": False, "error": "Nome ou MAC invalido"})
                return
            nonce = os.urandom(24).hex()
            now = time.time()
            with state_lock:
                stale = [k for k, (_, _, exp) in web_challenges.items() if exp < now]
                for k in stale:
                    web_challenges.pop(k, None)
                web_challenges[nonce] = (name, mac, now + 30.0)
            self._send_json(200, {"challenge_hex": nonce})
            return

        if self.path == "/api/login":
            ch_hex = str(data.get("challenge_hex", "")).strip().lower()
            name = str(data.get("name", "")).strip()
            mac = str(data.get("mac", "")).strip().lower()
            room = normalize_room(data.get("room"))
            pk_hex = str(data.get("pk_hex", "")).strip().lower()
            sig_hex = str(data.get("sig_hex", "")).strip().lower()
            with state_lock:
                entry = web_challenges.pop(ch_hex, None)
            if not entry or entry[0] != name or entry[1] != mac or entry[2] < time.time():
                self._send_json(400, {"ok": False, "error": "Desafio expirado"})
                return
            ok, info = verify_and_login_user(name, mac, bytes.fromhex(ch_hex), pk_hex, sig_hex)
            if not ok:
                self._send_json(403, {"ok": False, "error": info})
                return
            token = os.urandom(24).hex()
            with state_lock:
                web_sessions[token] = {"name": name, "room": room, "mac": mac, "seen": time.time()}
            broadcast_room(room, f"S\t{name} entrou pelo navegador")
            broadcast_online(room)
            print(f"[WEB +] {name} room={room}", flush=True)
            self._send_json(200, {"ok": True, "token": token, "info": info})
            return

        if self.path == "/api/send":
            tok = str(data.get("token", ""))
            with state_lock:
                sess = web_sessions.get(tok)
                if sess:
                    sess["seen"] = time.time()
            if not sess:
                self._send_json(401, {"ok": False, "error": "Sessao expirada"})
                return
            room = normalize_room(data.get("room") or sess["room"])
            ok, err = store_and_broadcast_msg(
                room,
                sess["name"],
                sess["mac"],
                str(data.get("nonce_hex", "")).strip().lower(),
                str(data.get("tag_hex", "")).strip().lower(),
                str(data.get("ct_hex", "")).strip().lower(),
            )
            if not ok:
                self._send_json(400, {"ok": False, "error": err})
                return
            self._send_json(200, {"ok": True})
            return

        if self.path == "/api/logout":
            tok = str(data.get("token", ""))
            with state_lock:
                sess = web_sessions.pop(tok, None)
            if sess:
                broadcast_room(sess["room"], f"S\t{sess['name']} saiu")
                broadcast_online(sess["room"])
            self._send_json(200, {"ok": True})
            return

        self.send_error(404)


def main():
    global db
    ap = argparse.ArgumentParser()
    ap.add_argument("--host", default="0.0.0.0")
    ap.add_argument("--port", type=int, default=7777)
    ap.add_argument("--web-port", type=int, default=8080)
    ap.add_argument("--db", default="chat.db")
    args = ap.parse_args()
    db = init_db(args.db)

    if args.web_port > 0:
        httpd = http.server.ThreadingHTTPServer((args.host, args.web_port), WebHandler)
        httpd.daemon_threads = True
        threading.Thread(target=httpd.serve_forever, daemon=True).start()
        print(f"ps2-chat Web UI em http://{args.host}:{args.web_port}", flush=True)

    print(f"ps2-chat TCP (PS2) em {args.host}:{args.port} (banco: {args.db})", flush=True)
    with TcpServer((args.host, args.port), TcpHandler) as srv:
        srv.serve_forever()


if __name__ == "__main__":
    main()
