#!/usr/bin/env python3
"""Prépare un faux dépôt local pour essayer les mises à jour, avec une clé d'essai.
   essai-maj.py <dossier> <version> <fichier> <système> <bon|fausse-cle|falsifie>"""
import hashlib, json, pathlib, shutil, subprocess, sys

root, version, file, system, kind = sys.argv[1:]
root, file = pathlib.Path(root), pathlib.Path(file)
place = root / f"v{version}"
shutil.rmtree(place, ignore_errors=True)
place.mkdir(parents=True)
data = file.read_bytes()
manifest = {
    "version": version,
    "notes": ["Mises à jour intégrées", "Essai"],
    "files": {system: {"name": file.name, "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}},
}
body = place / "update.json"
body.write_text(json.dumps(manifest, ensure_ascii=False), encoding="utf-8")
key = root / ("autre.key" if kind == "fausse-cle" else "essai.key")
subprocess.run(["cargo", "run", "-q", "--example", "signer", "--", "signer", str(key), str(body)], check=True)
if kind == "falsifie":
    middle = len(data) // 2
    data = data[:middle] + bytes([data[middle] ^ 1]) + data[middle + 1 :]
(place / file.name).write_bytes(data)
assets = [{"name": n} for n in ("update.json", "update.json.sig", file.name)]
releases = [{"tag_name": f"v{version}", "draft": False, "prerelease": True, "assets": assets}]
(root / "releases.json").write_text(json.dumps(releases))
print(f"{kind} : {version}, {len(data)} octets")
