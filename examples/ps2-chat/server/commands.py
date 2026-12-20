"""Configurable chat command registry with hot-reload from `commands.json` (stdlib only)."""

import json
import os
import random
import re
import time

RANDOM_RE = re.compile(r"\{random:(\d+)-(\d+)\}")

DEFAULT_CONFIG = {
    "exit_commands": ["/exit", "/sair", "/quit"],
    "exit_message": "Voce saiu do chat.",
    "invisible_commands": ["/invisivel", "/ghost"],
    "clear_commands": ["/clear", "/limpar"],
    "help_commands": ["/help", "/ajuda"],
    "custom_commands": {},
}


class CommandRegistry:
    def __init__(self, path):
        self.path = path
        self._mtime = -1.0
        self.cfg = dict(DEFAULT_CONFIG)
        self.reload_if_changed()

    def reload_if_changed(self):
        try:
            st = os.stat(self.path)
        except OSError:
            return
        if st.st_mtime == self._mtime:
            return
        try:
            with open(self.path, "r", encoding="utf-8") as f:
                data = json.load(f)
            if isinstance(data, dict):
                merged = dict(DEFAULT_CONFIG)
                merged.update(data)
                self.cfg = merged
                self._mtime = st.st_mtime
        except (OSError, ValueError):
            pass

    def primary_exit_command(self):
        self.reload_if_changed()
        cmds = self.cfg.get("exit_commands") or ["/exit"]
        return str(cmds[0])

    def _expand(self, template, user, room, online_count, args):
        now = time.strftime("%H:%M:%S")
        out = (
            str(template)
            .replace("{user}", user)
            .replace("{room}", room)
            .replace("{online}", str(online_count))
            .replace("{time}", now)
            .replace("{args}", args)
        )

        def repl_rand(m):
            lo, hi = int(m.group(1)), int(m.group(2))
            if lo > hi:
                lo, hi = hi, lo
            return str(random.randint(lo, hi))

        return RANDOM_RE.sub(repl_rand, out)

    def dispatch(self, raw_text, user, room, online_count):
        self.reload_if_changed()
        text = raw_text.strip()
        if not text.startswith("/"):
            return None
        parts = text.split(" ", 1)
        cmd = parts[0].lower()
        args = parts[1].strip() if len(parts) > 1 else ""

        exit_cmds = {c.lower() for c in self.cfg.get("exit_commands", [])}
        if cmd in exit_cmds:
            msg = self._expand(
                self.cfg.get("exit_message", "Voce saiu do chat."),
                user,
                room,
                online_count,
                args,
            )
            return {"action": "exit", "message": msg}

        invis_cmds = {c.lower() for c in self.cfg.get("invisible_commands", [])}
        if cmd in invis_cmds:
            return {"action": "toggle_invisible"}

        clear_cmds = {c.lower() for c in self.cfg.get("clear_commands", [])}
        if cmd in clear_cmds:
            return {"action": "clear"}

        help_cmds = {c.lower() for c in self.cfg.get("help_commands", [])}
        if cmd in help_cmds:
            custom = self.cfg.get("custom_commands", {})
            names = [self.primary_exit_command(), "/sala #x", "/chave x", "/invisivel", "/clear"]
            for k in sorted(custom.keys()):
                names.append(k)
            return {
                "action": "reply",
                "text": "Comandos: " + " ".join(names),
                "broadcast": False,
            }

        custom = self.cfg.get("custom_commands", {})
        for k, entry in custom.items():
            if k.lower() == cmd and isinstance(entry, dict):
                reply = self._expand(
                    entry.get("reply", ""),
                    user,
                    room,
                    online_count,
                    args,
                )
                if not reply:
                    return {"action": "reply", "text": f"Uso: {k}", "broadcast": False}
                return {
                    "action": "reply",
                    "text": reply,
                    "broadcast": bool(entry.get("broadcast", False)),
                }

        return {
            "action": "reply",
            "text": f"Comando desconhecido: {cmd} (use /help)",
            "broadcast": False,
        }
