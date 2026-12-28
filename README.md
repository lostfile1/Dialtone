# Dialtone

A 2D metaverse with no global authority, and a retro-nineties Linux desktop
to live in it from.

![screenshot](screenshot.png)

- **No centre.** Anyone runs a world with `dialtoned`. There is no login
  server, no accounts and no directory. Worlds link to each other with
  portals, and Explore finds new ones by following them.
- **Keys are identity.** You are an ed25519 key, created on first run. Every
  name is shown as `nick#keytag`, and the tag is worked out from the key by
  your own client, so neither a player nor a host can borrow a name.
- **The client is a desktop.** A real X11 session you pick at the login
  screen: window manager, panel, world browser, chat, mail, files, settings.
- **A tool and a toy.** Your inventory is your real hard drive. Hold up a
  file, hand it to someone, drop it on the ground for a team, pin notes to a
  room - in a place you also decorate, wander and collect things in.

![inventory](screenshot-inventory.png)

## Parts

| Program      | What it is |
|--------------|------------|
| `dialtoned`  | World server |
| `dtworld`    | World browser, with a separate chat window |
| `dtmail`     | Mail: sealed letters, collected from every world you visit |
| `dtwm`       | Window manager |
| `dtpanel`    | Panel: Dial menu, window buttons, notices, clock |
| `dtdesk`     | Desktop icons |
| `dtapps`     | Picks applications to make shortcuts to |
| `dtfurn`     | Furniture Maker, a small pixel editor |
| `dtsync`     | Keeps shared folders in step and gives reminders, in the background |
| `dtcal`      | Calendar: your own and those you share |
| `dtfiles`    | File manager |
| `dtsettings` | Colours, clock, nickname, key backup |
| `proto`, `dtnet`, `dtui`, `dtlaunch`, `dtsound` | Libraries: protocol and crypto, client networking and records, drawing, shortcuts |

Everything is Rust. The desktop draws with plain X11 requests (`x11rb`), so
there is no toolkit to install.

## Install

Get the file for your computer from
[Releases](https://github.com/lostfile1/Dialtone/releases): `x86_64` for
most PCs, `aarch64` for a Raspberry Pi 4/5 or other 64-bit ARM. Then:

    tar xzf dialtone-*.tar.gz
    cd dialtone-*/
    sudo ./install.sh

Log out and choose "Dialtone" at the login screen, or just run `dtworld` in
the desktop you already use. The first time, it says hello, makes a small world
that only you can enter, and shows you round. "Welcome Tour" in the Dial menu
does that again. `sudo ./install.sh --uninstall` takes it out.
It needs X11 with its standard bitmap fonts (`xfonts-base` on Debian and
Ubuntu); `xterm` for the Terminal entry.

### Your own world, and having people over

Press **F7** (My World). Your world runs on your computer while you use
Dialtone. "Who can come" opens it to others or shuts it again, and "Copy its
address" gives you the line to send them; they paste it with Ctrl+V at "Go to
address". People on your network can come straight in. From further away, your
router has to pass port 4040 on to your computer. Its files are in
`~/.local/share/dialtone/world/`.

For a world that is always on, run `dialtoned` on a server; see below.

## Build it yourself

    make                      # cargo build --release
    sudo make install         # then choose "Dialtone" at your login screen
    make try                  # or try it inside a window (needs Xephyr)

Host a world:

    dialtoned --name "My Place" --owner YOUR_PUBLIC_KEY

`dtworld --whoami` prints your key. Without `--owner`, the first key to log
in becomes the owner, so on a public address always pass it.

| Option | Does |
|--------|------|
| `--listen ADDR:PORT` | default `0.0.0.0:4040` |
| `--data FILE` | the world, default `world.json`; its key goes beside it as `.key`, dropped files in `.files/`, version history in `.history/`, made furniture in `.furniture/`, songs in `.music/`, cabinets and calendars in `.cabinets/` |
| `--max N` | most players at once, default 64 (the owner always gets in) |
| `--shared MEGABYTES` | how much its cabinets and calendars may hold, default 1024 |
| `--backups FOLDER` | where daily backups go; `--no-backups` makes none |
| `--tiles SHEET.png` | the world's own tiles: 128x16, eight 16x16 tiles in the order grass, water, wall, floor, path, tree, sand, flowers. `--tiles none` goes back. See `examples/night-tiles.png` |

It prints an invite, `HOST:PORT/KEY`. Someone who types the whole thing is
certain to reach your world and nobody else's.

## In a world

| Key | Does |
|-----|------|
| Arrows, or click | walk |
| Click a person | message, letter, give, befriend |
| Enter or `/` | go to the chat window (Esc comes back) |
| I | inventory |
| Space | take what you are standing on |
| F, M, E | friends, mail, explore |
| J | the jukebox, if there is one |
| Tab | wardrobe, including your own 16x16 `~/Dialtone/avatar.png` |
| B | build, if you may: click to paint, `1`-`8` pick a tile |
| Esc, twice | back to your list of worlds |
| F7 | your own world, who can come, and its backups |
| V | talk out loud: tap for on and off, or hold it while you speak |

On the start screen the same things are on F2-F6.

Anyone: `/who`, `/msg NAME TEXT`, `/r TEXT` (answer the last message),
`/mail NAME TEXT`, `/friend NAME`, `/send NAME FILE`, `/accept`, `/decline`,
`/pickup` (clear away something you put down).

Builders: `/note TEXT`, `/board NAME`, `/doc NAME`, `/share`.

Owner: `/door ROOM`, `/undoor`, `/rooms`, `/portal ADDRESS LABEL`,
`/unportal`, `/name NAME`, `/item KIND NAME`, `/homes`, `/keeper NAME`, `/drops` (let everyone drop
files, not just builders), `/builder NAME`, `/builders`, `/kick NAME`,
`/ban NAME`, `/unban KEY`, `/bans`. Item kinds: key, flower, gem, star, cup,
book, disk, coin.

### Rooms

`/door Workshop` puts a door where you stand and a new room behind it. Rooms
can have doors to more rooms. Chat, notes and files stay in their room.

### A room of your own

A visitor can have a room to decorate in two ways:

- The owner types `/homes` once. After that anyone can stand outside and type
  `/home` to get one room, with its door where they stand.
- The owner goes into any room and types `/keeper NAME`. That person may then
  build and furnish there.

### Furniture

![room](screenshot-room.png)

Press B to build, then F (or U at any time) for the furniture list. There are
38 pieces to start with.

- **Click** puts the piece down, and again for another. The outline is red
  where it won't fit. **R** turns it round.
- **Right-click** lifts a piece, to move it. Esc lets go of it for good.
- Seats can be sat on, rugs go under things, the rest is solid.

**Make your own** with the Furniture Maker (Dial menu, or "Make one..." in the
list). Draw it, say how many tiles it covers and whether it is solid, a seat
or a rug, and save. "Start from..." opens any built-in piece to change. Then
choose it under "My own", which brings it into that world for others to use
too.

Pieces are plain PNG files in `~/Dialtone/Furniture`: 16 pixels to a tile, up
to 3 tiles each way, plus one more in height for tall things. You can use any
paint program instead. A world keeps up to 400 made pieces, 60 from each
person. Whoever made one can remove it when no room uses it; the owner can
remove it at any time, from every room.

### Sound and the jukebox

You hear footsteps (different on grass, floor and sand), doors, portals and
furniture being moved, quieter and to one side when they are further off.

Put a **jukebox** in a room from the furniture list, then click it or press J.
Everyone in the room hears the same song at the same moment, and someone who
walks in joins it where it is. It has five tunes of its own, written for
Dialtone.

- **Enter** plays a song, or puts it in the queue if one is on.
- **A** goes to your files; J there brings an MP3, Ogg, FLAC or WAV into this
  world's jukeboxes (up to 16 MB and 20 minutes, where you may build). Bring
  only music you may share: visitors' computers get a copy to play.
- **S** skips: whoever chose the song can, and anyone who builds there.
- **+** and **-** set your own volume, which is also louder nearer the box.

Effects and music can be turned off in Settings. Sound goes through whichever
of `pacat`, `pw-cat` or `aplay` is installed; without one, all is silent.

### Games

![games](screenshot-games.png)

Two pieces from the furniture list can be played. Click one, or press Space
beside it.

- **Checkers table.** Take a seat and wait for someone, or play the computer.
  Click a piece, then where it goes. If you can take a piece you must, and
  men that reach the far side become kings. Anyone else can watch. If you
  walk away the game stays set out, and whoever takes the seat plays on.
- **Arcade cabinet.** Crosstalk: tones come down the line in two kinds, and
  you can only hear one at a time. Left and Right move, Space switches. It
  waits for you while you are in another window. Each world keeps the ten
  best scores, one for each person.

The world referees both. It checks each checkers move, and it plays your
arcade game again from the keys you pressed, so a made-up score is refused.

### Shared folders

![cabinet](screenshot-cabinet.png)

A **filing cabinet** holds a folder that a group keeps together. Put one in a
room from the furniture list, click it and give it a name. Then:

- **K** keeps the folder on your computer, in `~/Dialtone/Shared`. From then
  on it is an ordinary folder: whatever anyone adds, changes or removes in it
  reaches everyone else in a few seconds.
- **P** shows who shares it. Whoever set it up adds people who are in the
  room (**A**), takes them out (**X**), or lets anyone who comes to it join.
- **H** on a file shows its earlier versions, to bring one back. **U** on a
  removed file brings back everything that person removed at the time.

You don't have to be in the world, or have it open: `dtsync` works in the
background while you are logged in. What you change offline goes out later.

It is careful with your files. If two people change the same file, both
versions stay, one as `plan (mira's copy).txt`. If your folder is thrown away,
or its disk isn't there, syncing stops; it is never taken to mean "remove
everything for everyone". The world keeps the last 5 versions of each file,
and removed files, for 30 days while there is space.

#### Locked cabinets

![locked](screenshot-locked.png)

Choose "Set up a locked one..." and not even the host can read it. Files and
their names are sealed on your computer before they leave it, with a key that
only the people you add are given. Everything else works the same.

- Only whoever locked it can add people. They do so by the key of the person
  standing there, so check the tag after the name (or that it's a friend).
- Taking someone out changes the key. They keep what they already have, and
  can't open anything put in later.
- If the world ever claims that the cabinet isn't locked, offers an old key,
  or that someone else locked it, syncing stops and nothing is sent.
- A cabinet is locked from the start or not at all. To lock files you already
  share, move them into a new one.

On a machine without a screen, `dtsync` runs on its own, `dtsync --once`
syncs a single time, and `dtsync --status` says how each folder is doing.

### Calendars

![calendar](screenshot-calendar.png)

Click the clock on the panel, or choose Calendar in the Dial menu. "Just me"
is your own and needs no world. To share one, put a **calendar** in a room
from the furniture list and set it up like a filing cabinet, locked if you
like. **K** adds it to your page, and **P** says who shares it.

- **N**, or a double click on a day, makes an event. Leave the time empty for
  a whole day. Events can repeat, and one day can be left out.
- Reminders pop up on everyone's desktop, whether or not the world is open.
  Turn them off for any calendar at the bottom right.
- Times are shown in your own time zone. What repeats at nine stays at nine
  where it was made when the clocks change.
- Click a calendar's name to hide it, and the names of the days to start
  weeks on Sunday or Monday.
- Deleted by mistake? Click the calendar in its room: **U** brings it back.

Each event is an ordinary iCalendar (`.ics`) file, yours in
`~/Dialtone/Calendar` and shared ones in `~/Dialtone/Shared`. Other programs
can read them, and `.ics` files you put there show up.

### Talking out loud

Tap **V** to turn your microphone on, and again to turn it off; or hold it
down only while you speak. People in the same room hear you, louder the nearer
they are, up to 16 tiles away. White arcs show who is talking.

The microphone is off until you press V, and off again when you leave a world.
While it is on, a red sign and the window's title say so. Use headphones, or
others hear themselves. "Voices" in Settings turns off hearing everyone.
Recording uses `parec`, `pw-cat` or `arecord`, whichever you have.

### Keeping order

Anyone can click a person and **ignore** them, in every world from then on, or
**report** them to those who look after this one.

The owner can choose helpers with `/helper NAME`. Owner and helpers get more in
the same menu, or type:

| Command | Does |
|---------|------|
| `/mute NAME MINUTES WHY` | no talking, writing or drawing here for a while; `/unmute`, `/mutes` |
| `/kick NAME WHY` | out, for two minutes at least |
| `/ban NAME WHY` | out for good, also if they have left already; `/unban`, `/bans` |
| `/newcomers` | let in only people who have been here before, or everyone again |
| `/log`, `/log 40`, `/log NAME` | who did what, and why |

Helpers can't do these to the owner or to each other. Making a new key doesn't
get around a ban for a week, as newcomers from the same place are kept out too.
The owner can turn off talking out loud for the whole world with `/voices`.

### Backups

A world makes a whole copy of itself once a day while it runs, and keeps the
last three, one a day for a week and one a week for four weeks. Unchanged files
are shared between them, so they take little space. For your own world, F7 >
Backups lists them and goes back to one.

For `dialtoned`, they are in `world.backups/` beside the world. **Put them on
another disk** with `--backups FOLDER`; on the same one they don't help when it
breaks. The owner can type `/backup` and `/backups`. To go back:

    dialtoned --data world.json --backups FOLDER --list-backups
    dialtoned --data world.json --backups FOLDER --restore latest

Every file is checked first, and what was there is set aside. A backup holds
the world's key, so keep it private.

### Whiteboards and documents

`/board NAME` or `/doc NAME` puts one where you stand; Space opens it in its
own window, which stays open while you walk about. Everyone who has it open
sees changes as they happen.

- **Whiteboard:** pen, text, rubber, eight colours, three widths. Undo takes
  back your own last mark. Wipe asks first.
- **Document:** several people can type at once; you see their cursors.
  Select by dragging, double-clicking a word, or Shift with the arrows.
  Ctrl+A/X/C/V select all, cut, copy and paste, also to and from other
  programs. Ctrl+Z and Ctrl+Y undo and redo your own typing and leave
  everyone else's alone. Ctrl+S saves a copy, Ctrl+Home/End jump.
- **History** (Ctrl+H in a document) lists earlier versions with who made
  them. Look through them and press Enter to bring one back; what it
  replaces is kept too. The world keeps a version about every two minutes of
  work, when someone new starts editing, and before anything big is deleted
  or a board is wiped: up to 60, thinned so old ones survive. Only people
  who can edit can see it.
- **Save** puts a `.png` or `.txt` in `~/Dialtone/Saved`.

Builders can edit; `/share` while standing on one lets everyone. Anyone can
read. `/pickup yes` erases one for good, by whoever placed it or the owner.

![document](screenshot-document.png)

### Inventory

The inventory opens on your home folder and can go anywhere on the disk.
World items come first; they are ordinary files in `~/Dialtone/Items`.

- **Enter** holds something up. For a file, others see its name only.
- **G** gives it to someone in the room. Files are sealed between the two of
  you and wait for their `/accept`.
- **D** drops a copy of a file on the ground for anyone to take.
- **O** opens it with your usual program.

Nothing on your disk leaves it until you press G or D. What you receive
goes to `~/Downloads`, never overwrites anything and is never opened for you.

An item is a certificate signed by the world that gave it, naming your key.
Any world can check it. Giving one away happens in the world that issued it:
that world cancels yours and signs a new one to the other person.

### Friends

Friends are saved by key, on your computer only, and marked with a star.
Nobody can see where you are unless you turn that on (S in the friends
list); then the world you are in may tell the friends on your list, and
nobody else.

### Mail

Leave a letter at any world you both visit. It is sealed so the world can't
read it, and is collected the next time they check that world.

## The desktop

![desktop](screenshot-desktop.png)

### Shortcuts to your other programs

Right-click the desktop, or Dial > Add a Shortcut (Ctrl+Alt+A). It lists
the applications installed on your computer; type to narrow the list, then
put one on the desktop or in the Dial menu. Anything else you type can be
used as a command. In Files, "To desktop" does the same for a file or
folder.

Double-click an icon to open it, drag to move it, right-click for the rest.
Icons are read from PNG files; programs that only ship SVG icons get a tile
with their first letter.

### Notices

A pop-up, a sound and a count beside the clock tell you about private
messages, your name in chat, files offered to you, new mail, and friends who
turn up (if they share where they are). Nothing pops up for a chat you are
already looking at. Click a notice to go there; click the bell for recent
ones. Pop-ups and sounds can be turned off in Settings.

### Keys

| Shortcut | Does |
|----------|------|
| Alt+Tab | next window |
| Alt+F4 / F9 / F10 | close / minimise / maximise |
| Ctrl+Alt+T / W / F / M | terminal / world browser / files / mail |
| Ctrl+Alt+A / D | add a shortcut / show the desktop |

## Backup

Settings > Back up locks your key, items, friends, worlds and letters with a
passphrase into `~/Dialtone/backup.txt`. Copy it somewhere else. Restore
reads it from the same place and keeps the key it replaces. In a terminal:
`dtworld --backup FILE`, `dtworld --restore FILE`.

Everything else about you is in `~/.config/dialtone/`.

## Protocol

TCP, one message per line; see `crates/proto/src/lib.rs`.

1. Both sides send `Hello` with a nonce and a one-session X25519 key; the
   world signs its own.
2. All later lines are ChaCha20-Poly1305 with a counter, so nothing can be
   read, changed, replayed or reordered on the way.
3. The client sends `Login`, signed over the world's key and both session
   keys. A `quiet` login only collects and leaves mail. `Describe` instead of
   `Login` asks a world's name, headcount and portals without saying who asks.
   A quiet login with `sync` stays open for `dtsync`, which then only talks
   about cabinets (see `crates/proto/src/cabinet.rs`, and
   `lock.rs` for locked ones).

Private messages and letters are sealed with a key only the two people can
derive, and carry the sender and time inside the seal.

## Limits to know about

- A host can read room chat, notes, boards, documents and files dropped on the ground, and can
  see who writes to whom and when. It can't read private messages, letters
  or files handed over directly. If you turn on friend sharing, the host
  sees your list of friends' keys.
- A plain address is trusted the first time you visit. Invites and portals
  carry the key, so they are not.
- The name tag is 8 digits of the key. Someone patient could make a key with
  the same tag, so trust the friend star, which checks all of it.
- An item given away is cancelled only in the world that issued it. A cheat
  who kept the old file could still show it off elsewhere.
- Private messages use long-term keys: someone who steals your key and has
  recorded the traffic could read old ones.
- Files are up to 16 MB; four on their way out at once. A world keeps up to
  512 MB of dropped files and songs together, and 100 songs.
- Both people must be in the same room to hand things over.
- Boards hold 4,000 marks and documents 100,000 characters; a world holds
  100 of them. Drawing and typing are saved every 3 seconds, so a crash can
  lose that much. Erasing a board or document erases its history.
- Documents are plain text. Letters the desktop's font lacks (Chinese,
  Japanese, emoji) are kept but show as `?`, and can be pasted but not typed.
- Notices come from the world browser, so it has to be running.
- A room holds 400 pieces of furniture. Furniture can be mirrored but not
  turned to face away.
- Checkers games are forgotten when the world restarts; arcade scores are kept.
- The world can tell a made-up arcade score from a played one, but not a
  person from a program that plays well.
- Shared folders: files up to 64 MB, 1,500 to a cabinet, 1 GB for the whole
  world (`dialtoned --shared MEGABYTES` changes that). Links, hidden files and
  empty folders are not shared. The host can read what is in an
  ordinary cabinet.
- Of a locked cabinet, the host still sees its name, who shares it, how many
  files there are, how big they are and who changed them when. It can't alter
  a file unnoticed, but it could remove one or put an earlier version back.
  If everyone in it loses their Dialtone key, nobody can open it again: back
  your key up.
- Someone taken out of a cabinet keeps the files they already have.
- Calendars show events that repeat in unusual ways ("the first Monday")
  only once, and those can't be changed here. There is no import from or
  link to online calendars.
- Reminders need `dtsync` and the panel to be running.
- Voices have about the quality of a good telephone line, take some 200
  kilobits a second for each person talking, and up to 8 are heard in a room.
  They are encrypted on the way, but the host could listen, as with room chat.
- A muted person can still write privately to the owner and helpers.
- X11 only.
