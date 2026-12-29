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
4. Send people the line it printed, with your server's address in it.

You are the owner when you visit. `/help` in the chat lists what you can do;
`/helper NAME` lets others help keep order.

It starts with the machine and starts again if it fails. It runs as a user of
its own that can only write to `/var/lib/dialtone`.

## Looking after it

| Command | Does |
|---------|------|
| `sudo dialtone-world list` | every world here, and whether it runs |
| `sudo dialtone-world log main` | what it has said |
| `sudo dialtone-world restart main` | also `start` and `stop` |
| `sudo dialtone-world invite main` | the line to send people |
| `sudo dialtone-world backups main` | the backups there are |
| `sudo dialtone-world restore main latest` | go back to one |

**Several worlds** can run side by side: `dialtone-world new` again with another
name. Each has its own port, key, owner and backups. Join them with `/portal`.

**To update**, unpack the new version and run `sudo ./install.sh` again. Worlds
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
| `--shared MEGABYTES` | how much its cabinets and calendars may hold, default 1024 |
| `--backups FOLDER` | where daily backups go; `--no-backups` makes none |
| `--pass-on anyone` | pass calls on, see below; or `--pass-on KEY,KEY` for chosen worlds |
| `--open-router` | ask the router to let visitors in, for a server at home |
| `--through ADDR:PORT` | be reached through another world that passes calls on |
| `--tiles SHEET.png` | the world's own tiles: 128x16, eight 16x16 tiles in the order grass, water, wall, floor, path, tree, sand, flowers. `--tiles none` goes back. See `examples/night-tiles.png` |

### Helping friends behind a router

Some home routers won't let visitors in. With `--pass-on anyone`, your server
passes calls on to worlds that can't be reached themselves; their owners choose
it under F7 > "How they get here". Everything they say is sealed from you, but
it goes over your connection, up to 120 calls at once. Name the worlds' keys
instead of `anyone` to do it only for friends. It is off unless you turn it on.

## Without systemd

`dialtoned` is all you need:

    ./dialtoned --data world.json --name "My Place" --owner YOUR_KEY

The world is `world.json` and the things beside it with the same name: `.key`,
`.files/`, `.history/`, `.furniture/`, `.music/`, `.cabinets/` and `.backups/`.
Without `--owner`, the first person to come in owns it, so on a public address
always give it. Stop it with Ctrl+C or `kill`; it saves first.
