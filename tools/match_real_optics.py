import sys, re
from pathlib import Path
sys.path.insert(0, r"c:\Users\x3\Desktop\Projects\custom-optics-vi\tools")
import ttpf, rhash

names_file = Path(r"C:\Users\x3\AppData\Local\vicerpf\names.txt")
lines = names_file.read_text(encoding="utf-8", errors="ignore").splitlines()
print(f"Loaded {len(lines)} GTA VI asset names from names.txt!")

wp_path = Path(r"D:\Games\Grand Theft Auto VI\game\data\ttdb\weapons\ttdb_weapons.ttpf")
ui_path = Path(r"D:\Games\Grand Theft Auto VI\game\data\ttdb\ui\ttdb_ui.ttpf")
wp_dir = ttpf.read_pool_directory(wp_path)
ui_dir = ttpf.read_pool_directory(ui_path)
wp_idx = wp_dir["index_of"]
ui_idx = ui_dir["index_of"]

kw = re.compile(r'(scope|optic|reticle|sight|holo|reflex|reddot|red_dot|acog|rmr|magnifier|lens|eotech|dot_sight)', re.I)

wp_hits = []
ui_hits = []
model_names = []

for raw in lines:
    name = raw.split("\t", 1)[0].strip()
    if not name: continue
    low = name.lower()
    if kw.search(low):
        if low.endswith((".zdr", ".zft", ".ztd")) or low.startswith(("w_at_", "w_pi_", "w_ar_", "w_sr_", "w_sb_", "w_sg_", "w_mg_")):
            model_names.append(name)
        stem = low.rsplit("/", 1)[-1].rsplit("\\", 1)[-1]
        noext = stem.rsplit(".", 1)[0]
        for cand in (low, stem, noext):
            k = rhash.mm3_64(cand)
            if k in wp_idx:
                i = wp_idx[k]
                f = ttpf.descriptor_fields(wp_dir["records"][i])
                wp_hits.append((cand, k, ttpf.format_name(f["format"]), f["width"], f["height"], f["mips"]))
            if k in ui_idx:
                i = ui_idx[k]
                f = ttpf.descriptor_fields(ui_dir["records"][i])
                ui_hits.append((cand, k, ttpf.format_name(f["format"]), f["width"], f["height"], f["mips"]))

# Deduplicate
wp_hits = sorted(set(wp_hits), key=lambda x: x[0])
ui_hits = sorted(set(ui_hits), key=lambda x: x[0])
model_names = sorted(set(model_names))

print(f"\n=== EXACT REAL OPTIC TEXTURES IN ttdb_weapons.ttpf ({len(wp_hits)}) ===")
for name, k, fmt, w, h, mips in wp_hits:
    print(f"  0x{k:016X}  {name:52s}  {fmt:14s} {w:4d}x{h:<4d} mips={mips}")

print(f"\n=== OPTIC / SCOPE / RETICLE MODELS IN names.txt ({len(model_names)}) ===")
for m in model_names[:60]:
    print(" ", m)

print(f"\n=== OPTIC TEXTURES IN ttdb_ui.ttpf ({len(ui_hits)}) ===")
for name, k, fmt, w, h, mips in ui_hits[:30]:
    print(f"  0x{k:016X}  {name:52s}  {fmt:14s} {w:4d}x{h:<4d} mips={mips}")
