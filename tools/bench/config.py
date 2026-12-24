"""Paths and the configuration both servers load."""
import os
import pathlib
import re

INSTALL = os.environ.get("SL_INSTALL", "/opt/sl-original")
RUST = os.environ.get("SL_RUST", "/opt/rust-sl/sl-server-v1.0.0-x86_64-unknown-linux-gnu/sl-server")
CONFIG = pathlib.Path.home() / ".config/SCP Secret Laboratory/config/7777"

# Everything else keeps the value of the template in ConfigTemplates.
OVERRIDES = {
    "max_players": "120",
    "server_tickrate": "60",
    "map_seed": "1",
    "online_mode": "false",
    "idle_mode_enabled": "false",
    "afk_time": "0",
    "disable_decontamination": "true",
    "dms_enabled": "false",
    "spawn_protect_enabled": "false",
    "forward_ports": "false",
}


def write():
    text = (pathlib.Path(INSTALL) / "ConfigTemplates/config_gameplay.template.txt").read_text("utf-8-sig")
    for key, value in OVERRIDES.items():
        text, count = re.subn(rf"(?m)^{key}:.*$", f"{key}: {value}", text)
        assert count == 1, key
    CONFIG.mkdir(parents=True, exist_ok=True)
    (CONFIG / "config_gameplay.txt").write_text(text, "utf-8")
