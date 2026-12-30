# Bots

There are two kinds, and both are always shown as "(bot)".

**Bots that live in a world** need no programming. Stand where one should be and
type `/bot Rosa`. Then teach her:

    /bot Rosa greet Hello {name}, welcome to {world}!
    /bot Rosa say help, lost = The library is up the path.
    /bot Rosa give cake = cup Slice of cake
    /bot Rosa swap gem = key Key to the tower
    /bot Rosa quiz What has a trunk? = elephant
    /bot Rosa prize star Gold star
    /bot Rosa wander

`/bot help` lists the rest. Whoever builds in a room can make them there.

**Bots that are programs** can do anything you can write. `dtbot` takes care of
the world and runs your program, in any language:

    dtbot --name dicey ADDRESS -- python3 dice.py

Each thing that happens is a line of JSON on your program's standard input, and
each line of JSON it prints is something to do. Print one line at a time and
flush it.

What happens:

| `event` | With |
|---------|------|
| `arrived`, `room` | `world`, `room`, `width`, `height`, `you`, `people`, `doors`: on coming in, and through a door |
| `chat` | `from`, `key`, `id`, `bot`, `text` |
| `whisper` | `from`, `key`, `text`: only to you |
| `join`, `leave` | `person` |
| `move` | `id`, `x`, `y` |
| `there`, `stuck` | `x`, `y`: how a walk ended |
| `info` | `text`: what the world tells you |
| `gone` | `why`: the world can't be reached; `arrived` follows when it can |
| `error` | `text`: something you asked for made no sense |

A person has `id`, `name`, `key`, `x`, `y` and `bot`. Go by the `key` to know
someone again: names can be chosen freely.

What to do:

| `do` | With |
|------|------|
| `say` | `text`, out loud |
| `whisper` | `to` (a key), `text` |
| `walk` | `x`, `y`; `stop` ends it |
| `command` | `text`, such as `note Back at five` |

`say` never gives a command, whatever the text, so it is safe to pass on what
others wrote. A bot has a key of its own and may only do what that key may:
`dtbot --name dicey --whoami` shows it, and `/rank give dicey RANK` in the world gives
it a rank, to build for example. Don't answer other bots, or two of them may never stop.

## In this folder

- `dice.py` rolls dice when somebody asks
- `guide.py` walks up to people who arrive and shows them where the door is
- `discord.py` joins a room in a world to a Discord channel, both ways

## On a server

To keep one running, put its program in `/var/lib/dialtone-bots/dicey/` and this
in `/etc/dialtone/bots/dicey.conf`:

    ADDRESS=localhost:4040
    PROGRAM=/usr/bin/python3 dice.py

Then `sudo systemctl enable --now dialtone-bot@dicey`. Its log is
`sudo journalctl -u dialtone-bot@dicey`.
