"""Export the citadel ranking season rewards from the client's `dict/dungeonseason.lua`.

Writes assets/game/world/citadel_rank_rewards.tsv (rank, item, count) from
`DictLeague:LoadCitadelReward`. Uses `emu_research.luadata` from `RealmRevival/emu-research`.

Usage: python -I tools/reverse/export_citadel_rewards.py research/all_extracted/data/dict
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
EMU_RESEARCH_PY = os.path.join(os.path.dirname(ROOT), "emu-research", "python")
if os.path.isdir(EMU_RESEARCH_PY) and EMU_RESEARCH_PY not in sys.path:
    sys.path.insert(0, EMU_RESEARCH_PY)

from emu_research import luadata  # noqa: E402

OUT = os.path.join(ROOT, "assets", "game", "world", "citadel_rank_rewards.tsv")


def main(dict_dir):
    rows = []
    for name, args in luadata.calls(os.path.join(dict_dir, "dungeonseason.lua")):
        if "LoadCitadelReward" not in name:
            continue
        for arg in args:
            if isinstance(arg, dict):
                for v in arg.values():
                    for item in v.get("RewardItem", {}).values():
                        rows.append((v["Rank"], item["1"], item["2"]))
    with open(OUT, "w", newline="\n") as f:
        f.write("rank\titem_code\tcount\n")
        for rank, item, count in sorted(rows):
            f.write(f"{rank}\t{item}\t{count}\n")
    print(f"{len(rows)} reward rows")


if __name__ == "__main__":
    main(sys.argv[1])
