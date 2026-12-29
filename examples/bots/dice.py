#!/usr/bin/env python3
"""Rolls dice when somebody says "roll" or "roll 3d6"."""
import json
import random
import re
import sys


def do(**what):
    print(json.dumps(what), flush=True)


for line in sys.stdin:
    e = json.loads(line)
    if e["event"] != "chat" or e["bot"]:
        continue
    m = re.search(r"\broll(?:\s+(\d{1,2})?d(\d{1,3}))?\b", e["text"].lower())
    if m:
        count, sides = max(1, int(m[1] or 1)), max(2, int(m[2] or 6))
        dice = [random.randint(1, sides) for _ in range(count)]
        who = e["from"].split("#")[0]
        total = f" = {sum(dice)}" if count > 1 else ""
        do(do="say", text=f"{who} rolls {' + '.join(map(str, dice))}{total}")
