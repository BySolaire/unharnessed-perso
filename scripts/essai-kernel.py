"""Fait exécuter de vraies cellules Python au moteur installé, sans compte ni réseau.

Usage : python essai-kernel.py <unharnessed.exe>, avec le Python préparé par l'app.
Le CLI est lancé comme le fait l'app ; son modèle factice demande les cellules.
"""
import json
import os
import queue
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

CELLS = [
    ("print('cellule', 40 + 2)", "cellule 42"),
    ("import numpy, pandas, scipy.linalg\nprint('calcul', int(numpy.eye(3).sum()))", "calcul 3"),
    ("import goal, attach_image\nprint('modules', goal.__name__, attach_image.__name__)", "modules goal attach_image"),
    ("r = await bash('echo bonjour; exit 3')\nprint('commande', r.exit_code, r.output.strip())", "commande 3 bonjour"),
]
if os.environ.get("ESSAI_SANS_CALCUL"):  # Wine n'a pas tout ce que numpy demande.
    del CELLS[1]

cli = Path(sys.argv[1])
own = Path.home() / ".unharnessed" / "perso"
space = tempfile.mkdtemp(prefix="uh-essai-kernel-")
answers = [
    {"content": [{"type": "toolCall", "name": "ipython", "arguments": {"code": code}}]} for code, _ in CELLS
]
env = dict(os.environ)
env["UNHARNESSED_FAUX_SCRIPT"] = json.dumps({"responses": [*answers, {"content": [{"type": "text", "text": "fini"}]}]})
env["UNHARNESSED_CODING_AGENT_DIR"] = space
env["UNHARNESSED_KERNEL_VENV"] = str(own / "kernel-venv")
env["PYTHONPYCACHEPREFIX"] = str(own / "pycache")
env["PATH"] = os.pathsep.join([env.get("PATH", ""), str(cli.parent.parent / "uv")])
agent = subprocess.Popen(
    [str(cli), "--mode", "acp", "--session-dir", str(Path(space) / "sessions")],
    cwd=space, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
)
packets: "queue.Queue[dict | None]" = queue.Queue()
said: list[str] = []


def read() -> None:
    for line in agent.stdout:
        if line.strip():
            packets.put(json.loads(line))
    packets.put(None)


threading.Thread(target=read, daemon=True).start()
threading.Thread(target=lambda: said.extend(l.decode(errors="replace") for l in agent.stderr), daemon=True).start()
results: list[tuple[str, str]] = []


def call(number: int, method: str, params: dict) -> dict:
    line = json.dumps({"jsonrpc": "2.0", "id": number, "method": method, "params": params})
    agent.stdin.write(line.encode() + b"\n")
    agent.stdin.flush()
    while True:
        packet = packets.get(timeout=240)
        if packet is None:
            raise RuntimeError(f"le CLI s'est arrêté, code {agent.wait()}")
        if packet.get("id") == number and "method" not in packet:
            if "error" in packet:
                raise RuntimeError(f"{method} : {packet['error']}")
            return packet["result"]
        update = (packet.get("params") or {}).get("update") or {}
        if update.get("status") in ("completed", "failed"):
            blocks = update.get("content") or []
            text = "".join((block.get("content") or {}).get("text", "") for block in blocks)
            results.append((update["status"], text.strip()))


failed = False
try:
    call(1, "initialize", {"protocolVersion": 1, "clientCapabilities": {}})
    session = call(2, "session/new", {"cwd": space, "mcpServers": []})["sessionId"]
    call(3, "session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": "essai"}]})
except (RuntimeError, OSError, queue.Empty) as error:
    failed = True
    print(f"ÉCHEC  {type(error).__name__} {error}")
for i, (_, wanted) in enumerate(CELLS):
    status, text = results[i] if i < len(results) else ("absent", "")
    good = status == "completed" and wanted in " ".join(text.split())
    failed |= not good
    print(f"{'OK    ' if good else 'ÉCHEC '} {wanted}" + ("" if good else f" ({status}) : {text[-1500:]}"))
agent.stdin.close()
try:
    agent.wait(30)
except subprocess.TimeoutExpired:
    agent.kill()
if failed:
    print("".join(said)[-3000:])
sys.exit(failed)
