import sys
from pathlib import Path
from collections import Counter
sys.path.insert(0, r"c:\Users\x3\Desktop\Projects\custom-optics-vi\tools")
import ttpf

wp_path = Path(r"D:\Games\Grand Theft Auto VI\game\data\ttdb\weapons\ttdb_weapons.ttpf")
d = ttpf.read_pool_directory(wp_path)
sample = ttpf.descriptor_fields(d["records"][0])
print("descriptor_fields:", sample)

hist = Counter()
candidates = []
for i, rec in enumerate(d["records"]):
    f = ttpf.descriptor_fields(rec)
    fmt_id = f.get("format", f.get("dxgi_format", 0))
    fmt = ttpf.format_name(fmt_id)
    w, h = f["width"], f["height"]
    hist[(fmt, w, h)] += 1
    # Reticle / optic glass / emissive sights are typically small square textures (<= 512) with alpha or single-channel mask
    if w == h and w <= 512 and fmt not in ("BC5_UNORM", "BC5_SNORM", "BC1_UNORM", "BC1_UNORM_SRGB"):
        candidates.append((i, d["keys"][i], fmt, w, h, f.get("mips", 0), f.get("mode", 0)))

print("\nTop 25 (fmt, w, h) in ttdb_weapons.ttpf:")
for k, c in hist.most_common(25):
    print(f"  {k[0]:18s} {k[1]:4d}x{k[2]:<4d} : {c}")

print(f"\nNon-BC1/BC5 square <=512px candidates: {len(candidates)}")
for item in candidates[:50]:
    print(f"  idx={item[0]:4d} key=0x{item[1]:016X} {item[2]:18s} {item[3]:3d}x{item[4]:<3d} mips={item[5]} mode={item[6]}")
