import sys, re, os
from pathlib import Path
sys.path.insert(0, r"c:\Users\x3\Desktop\Projects\custom-optics-vi\tools")
import ttpf, rhash

wp_path = Path(r"D:\Games\Grand Theft Auto VI\game\data\ttdb\weapons\ttdb_weapons.ttpf")
ui_path = Path(r"D:\Games\Grand Theft Auto VI\game\data\ttdb\ui\ttdb_ui.ttpf")

def load_keys(p):
    d = ttpf.read_pool_directory(p)
    print(f"{p.name}: type={type(d)}")
    if isinstance(d, tuple):
        for i, x in enumerate(d):
            print(f"  [{i}] {type(x)} len={len(x) if hasattr(x,'__len__') else repr(x)[:80]}")
        entries = d[0] if hasattr(d[0], '__len__') and len(d[0]) > 10 else d[1]
    else:
        entries = d
    if isinstance(entries, dict):
        return entries
    if entries and hasattr(entries[0], 'key'):
        return {e.key: e for e in entries}
    if entries and isinstance(entries[0], tuple):
        return {e[0]: e for e in entries}
    return {}

wp_map = load_keys(wp_path)
ui_map = load_keys(ui_path)
print(f"Loaded wp={len(wp_map)}, ui={len(ui_map)}")

# Fast targeted regex (matches ONLY strings containing optic keywords!)
pat = re.compile(rb'[A-Za-z0-9_/\\-]{0,40}(?:scope|optic|reticle|sight|holo|reflex|reddot|red_dot|acog|lens|eotech|rmr|crosshair|w_at_)[A-Za-z0-9_/\\.-]{0,40}', re.I)

wp_hits, ui_hits, seen = {}, {}, set()
scan_files = [
    r"D:\Games\Grand Theft Auto VI\game\common.rpf",
    r"D:\Games\Grand Theft Auto VI\game\textures.rpf",
    r"D:\Games\Grand Theft Auto VI\game\data.rpf",
    r"D:\Games\Grand Theft Auto VI\game\game_scarlett_master.exe",
    r"D:\Games\Grand Theft Auto VI\game\script.rpf",
]
for sf in scan_files:
    if not os.path.exists(sf): continue
    data = open(sf, "rb").read()
    for m in pat.finditer(data):
        s = m.group(0).decode("ascii", "ignore")
        base = s.rsplit("/", 1)[-1].rsplit("\\", 1)[-1]
        noext = base.rsplit(".", 1)[0]
        for v in (s, s.lower(), base, base.lower(), noext, noext.lower()):
            if not v or v in seen: continue
            seen.add(v)
            k = rhash.mm3_64(v)
            if k in wp_map and k not in wp_hits: wp_hits[k] = (v, wp_map[k])
            if k in ui_map and k not in ui_hits: ui_hits[k] = (v, ui_map[k])

print(f"Candidates: {len(seen)} | wp_hits: {len(wp_hits)} | ui_hits: {len(ui_hits)}")
for k, (n, e) in sorted(wp_hits.items(), key=lambda x: x[1][0]):
    print(f"  WP 0x{k:016X}  {n}  {repr(e)[:100]}")
for k, (n, e) in sorted(ui_hits.items(), key=lambda x: x[1][0])[:30]:
    print(f"  UI 0x{k:016X}  {n}  {repr(e)[:100]}")
# Also print first 25 raw candidate strings mentioning scope/reticle/optic/reflex/holo so we see GTA VI's naming convention!
samples = sorted(s for s in seen if any(w in s.lower() for w in ("scope", "reticle", "optic", "reflex", "holo", "w_at_")) and len(s) >= 6)[:35]
print("SAMPLE STRINGS:", samples)
