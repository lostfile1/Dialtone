# Dialtone (working name)

A 2D metaverse with no global authority, and a retro-nineties Linux desktop
to live in it from.

![screenshot](screenshot.png)

- **No centre.** Anyone runs a world with `dialtoned`. There is no login
  server, no account system and no world directory. You keep your own list
  of worlds; worlds link to each other with portals.
- **Keys are identity.** You are an ed25519 key, created on first run. Every
  name is shown as `nick#keytag`, so a nickname can't be impersonated. Worlds
  have keys too, and your client remembers each one (trust on first use) and
  refuses to connect if a world's key changes.
- **The client is a desktop.** A real X11 session you pick at the login
  screen: its own window manager, panel and world browser.

## Parts

| Program      | What it is |
|--------------|------------|
| `dialtoned`  | World server: tile map, players, chat, building, items, portals, file relay |
| `dtwm`       | Window manager: bevelled frames, move, resize, minimise, maximise, close, shortcuts |
| `dtpanel`    | Panel: Dial menu, window buttons, clock |
| `dtworld`    | World browser: your key, your worlds, wardrobe, your things, and the world itself |
| `dtfiles`    | File manager |
| `dtsettings` | Desktop colours, clock, nickname |
| `proto`      | Protocol, keys and encryption (library) |
| `dtui`       | Shared drawing code and themes (library) |

Everything is Rust. The desktop draws with plain X11 requests (`x11rb`),
so there is no toolkit to install.

## Build and run

    make                      # cargo build --release
    sudo make install         # then choose "Dialtone" at your login screen
    make try                  # or try it inside a window (needs Xephyr)

Host a world:

    dialtoned --name "My Place" --listen 0.0.0.0:4040 --data world.json

The first key to log in becomes the owner (or pass `--owner PUBKEY`;
`dtworld --whoami` prints yours). The world's own key is saved next to the
data file as `world.key`.

## In a world

| Key | Does |
|-----|------|
| Arrows | walk |
| Enter | chat (`/` starts a command) |
| Tab | wardrobe: skin, hair, colours, hat |
| Space | take the item you are standing on |
| I | your things; Enter holds one up or puts it away |
| B | build mode, if you may build: click to paint, `1`-`8` pick a tile |
| Esc | back to your list of worlds |

Commands for anyone: `/who`, `/msg NAME TEXT` (private message),
`/send NAME FILE`, `/accept`, `/decline`.

Commands for the owner: `/portal HOST[:PORT] LABEL`, `/unportal`,
`/name NEW NAME`, `/item KIND NAME`, `/unitem`, `/builder NAME` (toggle),
`/builders`, `/kick NAME`, `/ban NAME`, `/unban KEY`, `/bans`.
`NAME` is the start of someone's name; item kinds are
key, flower, gem, star, cup, book, disk, coin.

### Items

An item is a certificate. When you take one, the world signs
(kind, name, itself, your key). Your client keeps it in `items.json`, and
any other world can check that signature on its own, so your things travel
with you, show where they came from, and can't be forged or copied onto
someone else's key. No world has to trust any other.

### Sending files

`/send NAME FILE` offers a file (up to 16 MB) to someone in the same world.
Nothing moves until they type `/accept`. The two players agree on a key of
their own, signed with their identity keys, so the world relays the file
but cannot read it. Received files go to `~/Downloads`, never overwrite
anything, and are never opened automatically.

## The desktop

Dial menu: World Browser, Files, Terminal, Settings, Log Out. Click a
window's button in the panel to bring it back, or to tuck it away if it is
already in front.

| Shortcut | Does |
|----------|------|
| Alt+Tab | next window |
| Alt+F4 | close |
| Alt+F9 / Alt+F10 | minimise / maximise |
| Ctrl+Alt+T / W / F | terminal / world browser / files |

Your files live in `~/.config/dialtone/`: `identity.key` (keep it safe; it
is you), `worlds` (bookmarks), `known_worlds` (pinned world keys), `nick`,
`look`, `items.json`, `desktop` (theme and clock).

## Protocol

TCP, one message per line; see `crates/proto/src/lib.rs`.

1. Client sends `Hello {nonce, eph}` (a one-session X25519 key).
2. World replies `Hello {world_key, nonce, eph, sig}`, signing the client's
   nonce and both session keys.
3. Both derive ChaCha20-Poly1305 keys; every later line is encrypted and
   authenticated, with a counter so nothing can be replayed or reordered.
4. Client sends `Login {key, nick, sig, look}`, signing the world's nonce,
   the world's key and both session keys.
5. World sends `Welcome` with the map, players, portals and items.

## Limits to know about

- Private messages are hidden from the network and other players, but the
  world's host relays them and could read them. Files are the exception:
  those are sealed between the two players.
- A world's key is trusted the first time you visit. Compare keys out of
  band if it matters.
- One file transfer in each direction at a time, and both people must be
  in the same world.
