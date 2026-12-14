"""Export costume gem sockets, gems and magic stones from the client's item dictionaries.

Reads the extracted Lua 5.1 data chunks (`dict/item_*.lua`) with `emu_research.luadata`
from `RealmRevival/emu-research` and writes:
  assets/game/items/avatar_zam_slots.tsv  costume item -> ZamSlotNum
  assets/game/items/zam_gems.tsv          gem (item type 26) -> accepted costume parts
  assets/game/items/magic_stones.tsv      magic stone -> enchant option and value range

Usage: python -I tools/reverse/export_socket_tables.py research/all_extracted/data/dict
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
EMU_RESEARCH_PY = os.path.join(os.path.dirname(ROOT), "emu-research", "python")
if os.path.isdir(EMU_RESEARCH_PY) and EMU_RESEARCH_PY not in sys.path:
    sys.path.insert(0, EMU_RESEARCH_PY)

from emu_research import luadata  # noqa: E402

OUT = os.path.join(ROOT, "assets", "game", "items")

# Costume part flags of a gem record -> avatar part code used by the server ("C" + part).
GEM_PARTS = [("Body_A", "bod"), ("Helmet", "hel"), ("Glove", "glo"), ("Boots", "sho"),
             ("Body_B", "bel"), ("Shoulder", "der"), ("Cloak", "clo")]
# Equipment part flags of a magic stone's enchant record.
STONE_PARTS = ["Weapon", "SubWeapon", "Body_A", "Body_B", "Helmet", "Glove", "Boots",
               "Shoulder", "Cloak", "Necklace", "Earring", "Ring", "Armlet"]


def calls(path):
    for name, args in luadata.calls(path):
        for arg in args:
            if isinstance(arg, dict):
                yield name, [v for v in arg.values() if isinstance(v, dict)]


def main(dict_dir):
    zam_slots, gems, stones, enchants = {}, {}, {}, {}
    for name in sorted(os.listdir(dict_dir)):
        if not (name.startswith("item_") and name.endswith(".lua")):
            continue
        for method, rows in calls(os.path.join(dict_dir, name)):
            for v in rows:
                if "LoadItem" in method:
                    item = v.get("ItemID", "")
                    if "ZamSlotNum" in v:
                        zam_slots[item] = v["ZamSlotNum"]
                    if v.get("Type") == 26 and item.startswith("Cmag"):
                        parts = [code for flag, code in GEM_PARTS if v.get(flag)]
                        gems[item] = (v.get("ActivateLv", 0), parts)
                    if name == "item_magicstone.lua" and v.get("AdjValue"):
                        stones[item] = v["AdjValue"]
                elif "LoadMgEffType" in method and "MagicEnchantID" in v:
                    enchants[v["MagicEnchantID"]] = v
    with open(os.path.join(OUT, "avatar_zam_slots.tsv"), "w", newline="\n") as f:
        f.write("item_id\tzam_slots\n")
        for item in sorted(zam_slots):
            f.write(f"{item}\t{zam_slots[item]}\n")
    with open(os.path.join(OUT, "zam_gems.tsv"), "w", newline="\n") as f:
        f.write("item_id\tactivate_lv\tparts\n")
        for item in sorted(gems):
            lv, parts = gems[item]
            f.write(f"{item}\t{lv}\t{','.join(parts)}\n")
    with open(os.path.join(OUT, "magic_stones.tsv"), "w", newline="\n") as f:
        f.write("item_id\tenchant_id\tvalue_min\tvalue_max\tsuccess_prob\tinsert_price\tremove_price\tparts\n")
        for item in sorted(stones):
            e = enchants.get(stones[item])
            if not e:
                continue
            parts = [p for p in STONE_PARTS if e.get(p)]
            f.write(f"{item}\t{stones[item]}\t{e.get('ValueFigureMin', 0)}\t{e.get('ValueFigureMax', 0)}\t"
                    f"{e.get('SucProb', 1)}\t{e.get('InsertionPrice', 0)}\t{e.get('RemovePrice', 0)}\t"
                    f"{','.join(parts)}\n")
    print(f"{len(zam_slots)} costumes, {len(gems)} gems, {len(stones)} magic stones")


if __name__ == "__main__":
    main(sys.argv[1])
