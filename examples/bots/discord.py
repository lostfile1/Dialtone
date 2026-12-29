#!/usr/bin/env python3
"""Joins a room in a Dialtone world to a Discord channel, both ways.

Needs, in the environment:
  DISCORD_WEBHOOK   the address of a webhook made for the channel
                    (channel settings > Integrations > Webhooks)
  DISCORD_TOKEN     a bot's token, and
  DISCORD_CHANNEL   the channel's id, to bring messages the other way. The bot
                    needs to see the channel and read its history, and "Message
                    Content Intent" turned on at discord.com/developers.
Without the last two it only passes on what is said in the world.

Tell people that you run this: what they say in that room then leaves the
world. Only the Python standard library is used.
"""
import json
import os
import re
import sys
import threading
import time
import urllib.error
import urllib.request

API = os.environ.get("DISCORD_API", "https://discord.com/api/v10")
HOOK = os.environ.get("DISCORD_WEBHOOK", "")
TOKEN = os.environ.get("DISCORD_TOKEN", "")
CHANNEL = os.environ.get("DISCORD_CHANNEL", "")
AGENT = "DiscordBot (https://github.com/lostfile1/Dialtone, 1)"


def ask(url, body=None, headers=None):
    """One request, waiting when Discord says that we ask too often."""
    data = None if body is None else json.dumps(body).encode()
    h = {"User-Agent": AGENT, "Content-Type": "application/json", **(headers or {})}
    for _ in range(4):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, data, h), timeout=20) as r:
                text = r.read()
                return json.loads(text) if text else None
        except urllib.error.HTTPError as e:
            if e.code != 429:
                raise
            try:
                wait = float(json.loads(e.read()).get("retry_after", 2))
            except ValueError:
                wait = 2
            time.sleep(min(wait, 60) + 0.2)
    return None


def do(**what):
    print(json.dumps(what), flush=True)


def from_discord():
    head = {"Authorization": f"Bot {TOKEN}"}
    last = None
    while True:
        try:
            q = "limit=1" if last is None else f"limit=50&after={last}"
            got = ask(f"{API}/channels/{CHANNEL}/messages?{q}", headers=head) or []
            for m in sorted(got, key=lambda m: int(m["id"])):
                first, last = last is None, m["id"]
                # not what was there before, nor what we sent there ourselves
                if first or m.get("webhook_id") or m["author"].get("bot"):
                    continue
                who = m["author"].get("global_name") or m["author"]["username"]
                text = " ".join(m.get("content", "").split())
                for a in m.get("attachments", []):
                    text += f" [{a.get('filename', 'a file')}]"
                if text.strip():
                    do(do="say", text=f"{who} (Discord): {text.strip()}")
            if last is None:
                last = "0"
        except (OSError, ValueError, KeyError) as e:
            print(f"from Discord: {e}", file=sys.stderr)
            time.sleep(20)
        time.sleep(3)


if not HOOK:
    sys.exit("DISCORD_WEBHOOK is not set")
if TOKEN and CHANNEL:
    threading.Thread(target=from_discord, daemon=True).start()

for line in sys.stdin:
    e = json.loads(line)
    if e["event"] != "chat" or e["bot"]:
        continue
    name = re.sub("discord|clyde", "...", e["from"].split("#")[0], flags=re.I)[:60] or "someone"
    try:
        # nobody in the world can call people on Discord with @everyone
        ask(HOOK, {"username": name, "content": e["text"], "allowed_mentions": {"parse": []}})
    except OSError as x:
        print(f"to Discord: {x}", file=sys.stderr)
