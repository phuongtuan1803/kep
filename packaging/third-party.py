#!/usr/bin/env python3
"""Prints the licence texts of every Rust library built into Kep. Fails when one has none."""
import json, os, subprocess, sys

run = lambda *a: subprocess.run(['cargo', *a], capture_output=True, text=True, check=True).stdout
tree = run('tree', '--locked', '-p', 'kep', '-e', 'normal', '--prefix', 'none', '-f', '{p}')
used = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
packages = json.loads(run('metadata', '--format-version', '1', '--locked'))['packages']
print('Libraries built into Kep, with their licences.')
for p in sorted(packages, key=lambda p: p['name']):
    if not p['source'] or (p['name'], 'v' + p['version']) not in used: continue
    folder = os.path.dirname(p['manifest_path'])
    texts = [n for n in sorted(os.listdir(folder)) if n.upper().startswith(('LICEN', 'COPY', 'NOTICE', 'UNLICENSE')) and os.path.isfile(f'{folder}/{n}')]
    if not texts: sys.exit(f"no licence text: {p['name']}")
    print(f"\n{'=' * 78}\n{p['name']} {p['version']}: {p['license']}\n{p['repository'] or ''}")
    for n in texts: print(f"\n--- {n}\n{open(f'{folder}/{n}', encoding='utf-8', errors='replace').read().strip()}")
