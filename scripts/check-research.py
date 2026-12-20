"""Recount the published Uni-MapX CSV and audit banking document references.

Only reads public, fixed-revision data via HTTPS. Requires Python 3.10+.
This does not rerun simulation or contact a model.
"""
from collections import defaultdict, Counter
import csv
import hashlib
from io import StringIO
import json
from statistics import mean
from urllib.request import urlopen

UNI = "ad7551c2030f05ca5ae5a8827f85a12f4ba6cfbc"
BANK = "9daa383b5fe51615248e320759c86a9e100ba5fa"


def fetch(url, checksum=None):
    with urlopen(url, timeout=60) as response:
        data = response.read(8 * 1024 * 1024)
    if checksum and hashlib.sha256(data).hexdigest() != checksum:
        raise ValueError("Release checksum changed")
    return data


def robotics():
    data = fetch(
        f"https://raw.githubusercontent.com/zhaolin-Sun-AI/Uni-MapX/{UNI}/evaluation/scored.csv",
        "621bf352ce08214e0c71a0f6d2197b772372bda4dc7d15b20b6521447a8c27f9",
    )
    rows = list(csv.DictReader(StringIO(data.decode())))
    result, scores = {}, {}
    for panel in ("astra", "neon"):
        by_group = defaultdict(lambda: defaultdict(list))
        scores[panel] = {}
        success = 0
        for row in rows:
            if row["panel"] != panel:
                continue
            pair = (row["task"], row["layout_id"])
            value = float(row["score_raw"]) * 100
            if pair in scores[panel]:
                raise ValueError("Duplicate task and layout")
            by_group[row["group"]][row["task"]].append(value)
            scores[panel][pair] = value
            success += int(row["success"])
        if len(scores[panel]) != 230 or any(
            len(v) != 5 for g in by_group.values() for v in g.values()
        ):
            raise ValueError("Unexpected run count")
        parts = {g: mean(mean(v) for v in d.values()) for g, d in by_group.items()}
        generalization = mean([parts["gen_clean"], parts["gen_random"]])
        score = mean([generalization, parts["precision"], parts["long_horizon"], parts["memory"]])
        result[panel] = dict(runs=230, successes=success, parts=parts, macro=score)
    a, b = scores.values()
    signs = Counter((a[k] > b[k]) - (a[k] < b[k]) for k in a.keys() & b.keys())
    result["shared_layouts"] = dict(higher=signs[1], equal=signs[0], lower=signs[-1])
    return result


def banking():
    base = "data/tau2/domains/banking_knowledge"
    tree = json.loads(fetch(
        f"https://api.github.com/repos/sierra-research/tau2-bench/git/trees/{BANK}?recursive=1"
    ))
    if tree["truncated"] or tree["sha"] != BANK:
        raise ValueError("Incomplete file inventory")
    docs = {
        row["path"].rsplit("/", 1)[1].removesuffix(".json")
        for row in tree["tree"]
        if row["type"] == "blob" and row["path"].startswith(base + "/documents/")
        and row["path"].endswith(".json")
    }
    tasks = json.loads(fetch(
        f"https://raw.githubusercontent.com/sierra-research/tau2-bench/{BANK}/{base}/tasks.json",
        "213c7f3e6dc0420b1184ee271e39e38c6ece3c43edfa362db49a560828ebd543",
    ))
    needed = [k for t in tasks for k in t["required_documents"]]
    return dict(tasks=len(tasks), documents=len(docs), references=len(needed),
                distinct=len(set(needed)), missing=len(set(needed) - docs))


if __name__ == "__main__":
    print(json.dumps(dict(unimapx=robotics(), banking=banking()), indent=2))
