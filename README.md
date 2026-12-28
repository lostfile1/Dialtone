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

| Program     | What it is |
|-------------|------------|
| `dialtoned` | World server: top-down tile map, players, chat, building, portals |
| `dtwm`      | Window manager: bevelled frames, move, resize, maximise, close |
| `dtpanel`   | Panel: Dial menu, window buttons, clock |
| `dtworld`   | World browser: your key, your worlds, and the world view itself |
| `proto`     | Protocol and key handling (library) |
| `dtui`      | Shared drawing code for the desktop look (library) |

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

- Arrows move, Enter chats, Esc goes back to your list of worlds.
- Owner: `B` toggles build mode; click to paint, `1`-`8` pick a tile.
- Owner: `/portal host[:port] Label` puts a portal where you stand,
  `/unportal` removes it, `/name New Name` renames the world. `/who` for all.
- Step on a portal to travel to that world.

Your files live in `~/.config/dialtone/`: `identity.key` (keep it safe; it
is you), `worlds` (bookmarks), `known_worlds` (pinned world keys), `nick`.

## Protocol

TCP, one JSON message per line; see `crates/proto/src/lib.rs`.

1. Client sends `Hello {nonce}`.
2. World replies `Hello {world_key, nonce, sig}`, signing the client's nonce.
3. Client sends `Login {key, nick, sig}`, signing the world's nonce together
   with the world's key, so a login can't be replayed elsewhere.
4. World sends `Welcome` with the map, players and portals.

## Not done yet

- The connection is authenticated but not encrypted.
- Only the owner can build; no builder list, no bans.
- No avatars beyond a key-coloured figure, no items, no private messages.
- Desktop: no minimise, no keyboard shortcuts, no file manager or settings.
