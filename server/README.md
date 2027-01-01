# Running a Dialtone server

A dedicated world is always there, whether or not you are. The server is one
program, `dialtoned`. It needs no screen, no X11 and no other packages, and it
talks to nobody but its visitors.

A small machine is plenty: an old PC, a Raspberry Pi 4 or 5, or the cheapest
rented server.

## Set it up

1. On the computer you play on, run `dtworld --whoami`. The long line it prints
   is your public key; it is not a secret.
2. On the server, download `dialtone-server-...` for its processor from
   [Releases](https://github.com/lostfile1/Dialtone/releases/latest), then:

       tar xzf dialtone-server-*.tar.gz
       cd dialtone-server-*/
       sudo ./install.sh
       sudo dialtone-world new main --owner YOUR_KEY --title "My Place"

3. Let TCP port 4040 in, if there is a firewall (`sudo ufw allow 4040/tcp`).
   At home, your router has to let people in as well. Add `--open-router` in
   `/etc/dialtone/main.conf` to have the server ask it, and restart the world.
4. Send people the line it printed, with your server's address in it.

You are the owner when you visit. `/help` in the chat lists what you can do;
`/helper NAME` lets others help keep order.

It starts with the machine and starts again if it fails. It runs as a user of
its own that can only write to `/var/lib/dialtone`.

## Looking after it

| Command | Does |
|---------|------|
| `sudo dialtone-world update` | looks for a newer version, makes a backup of each world, and puts it in |
| `sudo dialtone-world list` | every world here, and whether it runs |
| `sudo dialtone-world console main` | who is here, notices, kick, ban, settings; `help` lists it all |
| `sudo dialtone-world tell main say Tea is ready` | one such command, for scripts |
| `sudo dialtone-world web main` | where its web page is, and the password |
| `sudo dialtone-world log main` | what it has said |
| `sudo dialtone-world restart main` | also `start` and `stop` |
| `sudo dialtone-world invite main` | the line to send people |
| `sudo dialtone-world backups main` | the backups there are |
| `sudo dialtone-world restore main latest` | go back to one |

![The web page](../docs/screenshot-server.png)

**The web page** does the same as the console with buttons. It can only be
reached from the server itself, because its password would otherwise cross the
network unprotected. `dialtone-world web main` prints the one line that brings it
to your own computer through `ssh`.

**A world made at home** with Dialtone 0.1 (My World) can move here. Copy
`~/.local/share/dialtone/world` to the server, then:

    sudo dialtone-world adopt mine ./world

It keeps its key, rooms, owner and everything else. The copy you made it from is
left alone.

**Several worlds** can run side by side: `dialtone-world new` again with another
name. Each has its own port, key, owner and backups. Join them with `/portal`.

**To update**, run `sudo dialtone-world update`, or type `/update` in the chat as the owner. By hand: unpack the new version and run `sudo ./install.sh` again. Worlds
that run are restarted; visitors with an older or newer Dialtone can still come.

**To move** to another machine, stop the world and copy its folder in
`/var/lib/dialtone` and its file in `/etc/dialtone`. The folder holds the
world's key, so keep it private.

`sudo ./install.sh --uninstall` takes the server out and leaves your worlds.

## Options

In `/etc/dialtone/main.conf`; restart the world after a change.

| Option | Does |
|--------|------|
| `--listen ADDR:PORT` | default `0.0.0.0:4040`; `[::]:4040` for IPv6 as well |
| `--max N` | most people at once, default 64 (the owner always gets in) |
| `--homes N` | most homes in the world, default 500 |
| `--rooms N` | most rooms in one home, default 32 |
| `--shared MEGABYTES` | how much its cabinets and calendars may hold, default 1024 |
| `--backups FOLDER` | where daily backups go; `--no-backups` makes none |
| `--pass-on anyone` | pass calls on, see below; or `--pass-on KEY,KEY` for chosen worlds |
| `--open-router` | ask the router to let visitors in, for a server at home |
| `--web ADDR:PORT` | the web page to look after it with |
| `--through ADDR:PORT` | be reached through another world that passes calls on |
| `--tiles SHEET.png` | the world's own tiles: 128x16, eight 16x16 tiles in the order grass, water, wall, floor, path, tree, sand, flowers. `--tiles none` goes back. See `examples/night-tiles.png` |

### A world to show people

    sudo dialtone-world new demo --owner YOUR_KEY --title "Greenwood" --demo

makes a world for people who have never seen Dialtone: a bot that explains things,
sample homes of every kind, boards in use, and everyone may make a home. It is a world like
any other, so all of it can be changed.

To have it in the list of everyone who is new, put its address and key in
[`worlds.txt`](../worlds.txt) in the project. Programs look at that file once a day, so
it needs no new release.

### How many homes and rooms

Rooms are loaded when someone goes in and put away a minute after the last one
leaves, so empty ones take disk space and no memory. Measured with 500 homes of
32 furnished rooms each, 16,000 rooms in all: 12 MB of memory at rest, started in
well under a second, 47 MB on disk, and about 4 seconds for a backup of the same
size. Around a dozen backups are kept, so that is what fills a disk first. Dropped
files, songs and cabinets come on top, and what people keep in storage.

### Coins, prices and contests

`sudo dialtone-world tell main coins give NAME 50` hands out coins, `price crown 300` says what a thing costs (`price`
lists them), and `contest fish 10 100` holds a fishing contest of ten minutes for 100 coins. `top` shows who is best.

### A letter each day

If somebody came or something went wrong, the owner gets a letter in the game each morning about the day before. `sudo dialtone-world
tell main daily off` stops it.

### The chat on phones

`/phones on` in the chat, or the web page, turns on a chat page for any browser, on the world's own port:
`http://YOUR-ADDRESS:4040`. `/phones linked` is only for phones that people of this world have linked to
themselves. Mutes, bans and `/newcomers` count for phones too.

The page isn't encrypted by itself. If you have a domain, put it behind something that adds HTTPS, and
give people that address. With [Caddy](https://caddyserver.com), all it takes is this in its `Caddyfile`:

```
chat.example.net {
    reverse_proxy 127.0.0.1:4040
}
```

All phones then seem to come from your own machine, so a ban can't tell a banned person's place from
others; `/phones linked` is the safer choice there.

### Storage

People can keep files on your server: at first admins and builders, 1 GB each and 10 GB for all
together. `/storage` in the chat, `dialtone-world console` or the web page change who may and
how much. They are in `world.storage/`, locked so that you can't read them, and not in the backups.
To put them on another disk, stop the world, move that folder there, leave a link to it, and let the
service write there: `sudo systemctl edit dialtone@main`, with the lines `[Service]` and
`ReadWritePaths=/path/on/that/disk`.
1 GB of the disk always stays free.

What people put in Public or on a shelf is not locked, and you can take down what is in Public. `/storage clear NAME`
deletes all that one person keeps.

32 rooms to a home is a sensible limit; a hundred would work too. What gives out
first is the list of homes. Past about 2,000 full homes it leaves out the rooms of
those least visited, and past about 3,000 the homes themselves. They can still be
reached by address.

### Clubs

Everyone can start a club; `/club start ranks` leaves it to ranks that have "start clubs". What is said in a
club's channel is in `world.json` like all else, so tell people that you could read it. `/club close NAME` ends one.

### Helping friends behind a router

Some home routers won't let visitors in, even with `--open-router`. With `--pass-on anyone`, your server
passes calls on to servers that can't be reached themselves; their owners put
`--through YOUR-ADDRESS:4040` in the options. Everything they say is sealed from you, but
it goes over your connection, up to 120 calls at once. Name the worlds' keys
instead of `anyone` to do it only for friends. It is off unless you turn it on.

## Without systemd

`dialtoned` is all you need:

    ./dialtoned --data world.json --name "My Place" --owner YOUR_KEY

The world is `world.json` and the things beside it with the same name: `.key`,
`.homes/`, `.land`, `.files/`, `.history/`, `.furniture/`, `.music/`, `.cabinets/` and `.backups/`.
Without `--owner`, the first person to come in owns it, so on a public address
always give it. Stop it with Ctrl+C or `kill`; it saves first.

To look after it, run `./dialtoned --data world.json --console` in another
terminal, or add `--web 127.0.0.1:4140` for the web page (its password is in
`world.webkey`).

## Bots

Bots that live in a world are made in it with `/bot NAME`. Programs can visit
too, and `dtbot` is in this download for that; see
[Bots](../examples/bots/README.md).
