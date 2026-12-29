#!/usr/bin/env python3
"""Walks up to people who arrive, says hello, and shows them the first door."""
import json
import sys

me, doors, people = None, [], {}
leading = None


def do(**what):
    print(json.dumps(what), flush=True)


for line in sys.stdin:
    e = json.loads(line)
    kind = e["event"]
    if kind in ("arrived", "room"):
        me, doors = e["you"], e["doors"]
        people = {p["id"]: p for p in e["people"]}
    elif kind == "join":
        p = e["person"]
        people[p["id"]] = p
        if not p["bot"] and leading is None:
            leading = p
            do(do="walk", x=p["x"], y=p["y"])
    elif kind == "leave":
        people.pop(e["person"]["id"], None)
        if leading and leading["id"] == e["person"]["id"]:
            leading = None
    elif kind == "move" and e["id"] in people:
        people[e["id"]].update(x=e["x"], y=e["y"])
    elif kind in ("there", "stuck") and leading:
        name = leading["name"].split("#")[0]
        if doors:
            d = doors[0]
            do(do="say", text=f"Hello {name}! The {d['to']} is this way.")
            do(do="walk", x=d["x"], y=d["y"] + 1)
        else:
            do(do="say", text=f"Hello {name}!")
        leading = None
