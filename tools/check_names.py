import sys, json, re
from pathlib import Path
sys.path.insert(0, r"c:\Users\x3\Desktop\Projects\custom-optics-vi\tools")
import ttpf, rhash

wp_path = Path(r"D:\Games\Grand Theft Auto VI\game\data\ttdb\weapons\ttdb_weapons.ttpf")
d = ttpf.read_pool_directory(wp_path)
print("read_pool_directory keys:", list(d.keys()))
for k, v in d.items():
    print(f"  {k}: {type(v).__name__} {len(v) if hasattr(v,'__len__') else v}")

# Load real GTA VI names from menyooStuff\names.json
names_path = Path(r"C:\Users\x3\AppData\Local\VODKA\menyooStuff\names.json")
raw = names_path.read_text(encoding="utf-8", errors="ignore")
kw = re.compile(r'"([^"]*(?:scope|optic|reticle|sight|holo|reflex|reddot|acog|rmr|magnifier|sniper|lens)[^"]*)"', re.I)
matches = sorted(set(kw.findall(raw)))
print(f"\nFound {len(matches)} optic-related names in menyooStuff/names.json:")
for m in matches[:80]:
    print(" ", m)
