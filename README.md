# Dialtone

[![Build](https://github.com/lostfile1/Dialtone/actions/workflows/build.yml/badge.svg)](https://github.com/lostfile1/Dialtone/actions/workflows/build.yml)
[![Download](https://img.shields.io/github/v/release/lostfile1/Dialtone?label=download)](https://github.com/lostfile1/Dialtone/releases/latest)
[![Licence: MIT](https://img.shields.io/badge/licence-MIT-blue)](LICENSE)

**A retro-nineties Linux desktop, and small 2D worlds that people run
themselves.** No accounts, no company, no central server.

![A world, its chat and the desktop around it](docs/screenshot.png)

Make the desktop your own, with themes, backgrounds, cursors and icons:

![Four desktops in different themes](docs/screenshot-looks.png)

You are a key made on your own computer. Walk about in worlds your friends
host, make a home there with a house on the map, ring at your neighbours', build and furnish rooms, play checkers, talk out loud, and share
folders, documents and calendars. It is a place to be and a tool to use.

## Try it

You need Linux with X11.

1. Download the file for your computer from
   [Releases](https://github.com/lostfile1/Dialtone/releases/latest):
   `x86_64` for most PCs, `aarch64` for a Raspberry Pi 4/5 or other 64-bit ARM.
2. Unpack it, open a terminal in that folder, and run `sudo ./install.sh`
3. Log out and choose "Dialtone" at the login screen, or run `dtworld` in the
   desktop you already use.

To see the whole desktop without logging out, run `dialtone-window`. It opens in a window,
as a test person who has nothing to do with your own key and files (needs Xephyr).

Then paste the address of a world, or run one yourself as below. A short guide
shows you round the first time. If text is missing or odd, install the standard X
fonts (`xfonts-base` on Debian and Ubuntu).
`sudo ./install.sh --uninstall` takes it out again.

## Run a world

Every world is on a **dedicated server**. That is a separate download,
`dialtone-server-...`, for any Linux machine, with or without a screen. An old
PC or a Raspberry Pi will do:

    sudo ./install.sh
    sudo dialtone-world new main --owner YOUR_KEY --title "My Place"

You look after it from a terminal or a web page: who is there, notices, bans,
settings and backups. See [running a server](server/README.md).

## What's in it

| | |
|---|---|
| ![A furnished room](docs/screenshot-room.png) | ![Checkers and an arcade game](docs/screenshot-games.png) |
| **Build and furnish** rooms, with pieces you draw yourself | **Play** chess, cards, checkers, a drawing game and the arcade |
| ![A shared document](docs/screenshot-document.png) | ![A shared folder](docs/screenshot-cabinet.png) |
| **Write and draw together**, with earlier versions kept | **Share folders and calendars**, sealed from the host if you like |
| ![Night and rain](docs/screenshot-night.png) | ![The map of a village](docs/screenshot-map.png) |
| **Day, night and weather**, with bots to talk to | **A village that grows** on land 100 million tiles across |
| ![The homes in a world](docs/screenshot-homes.png) | ![Locked cabinet](docs/screenshot-locked.png) |
| **Homes** for everyone or only for friends, with rooms, stairs, a bell and a guestbook | **Locks** that even the host can't open |
| ![Widgets, Paint and a pet](docs/screenshot-widgets.png) | ![A home page](docs/screenshot-page.png) |
| **Paint, Notepad, widgets**, screensavers, sound themes and a pet | **Home pages** as they used to be, and fishing, digging and gardens outside |

![A desktop and a room for each season](docs/screenshot-seasons.png)

**The seasons**, with furniture, themes, backgrounds, hats and screensavers for each.

And what a desktop needs every day: Wi-Fi, Bluetooth, USB drives, sound, battery, tray icons, notices, screenshots,
full screen, several monitors, a lock.

**Storage** on a world's server: put files in Private, Friends or Public, drop them on a person, or on a
shelf in your home. Private ones are locked before they leave your computer.

**Levers, plates and hidden doors** you connect yourself, for puzzles and haunted houses. **Big screens** to show
your desktop to a room. **Chat channels**, also from a phone's browser.

**Clubs** with a channel, files and a home of their own. **A terminal** with tabs and themes, **several desktops**,
windows that snap, a **system monitor**, a **calculator** and a **clipboard that remembers**.

**A search** on the Windows key, **pictures and music** in windows of their own, **night light**, a **magnifier** and **videos of the
screen**.

**Coins** from fishing, gardens and games, and **shops** for the furniture you make. **Wave, dance and sit down**, and take
**pictures** in the world for your home or its page. **Trade** with others, buy **hats, a bike and a boat**, and hold
**contests**. **Cook** what you catch, fill the **museum**, hold **auctions**, wrap **presents** and earn **badges**.

Also: your real files as your inventory, sealed letters and private messages,
talking out loud to those near you, daily backups, and tools to keep order.

- **[The guide](docs/GUIDE.md)**: everything it can do, all the keys and
  commands, and its limits
- **[Running a server](server/README.md)**
- **[Bots](examples/bots/README.md)**: make people to talk to, or write programs
- **[How it talks](docs/PROTOCOL.md)**: the protocol
- **[What's new](CHANGELOG.md)**

## How it can work without a centre

- Anyone runs a world. Worlds link to each other with portals, and Explore
  finds new ones by following them. There is no directory.
- Every name is shown with a tag worked out from its key by your own client, so
  neither a player nor a host can borrow one.
- Everything is encrypted on the way. A host can read what is said aloud in
  its rooms, but not private messages, letters, files handed over, locked
  cabinets, or what people keep in storage.

## Parts

| Program      | What it is |
|--------------|------------|
| `dialtoned`  | World server, also by itself on a machine without a screen |
| `dtworld`    | World browser |
| `dtupdate`   | Puts in a newer version |
| `dtchat`     | Chat, by itself or beside the world browser |
| `dtmail`     | Mail: sealed letters, collected from every world you visit |
| `dialtone-window` | The whole desktop in a window, for testing |
| `dtwm`       | Window manager |
| `dtpanel`    | Panel: Dial menu, window buttons, tray, network, sound, battery, notices, clock |
| `dtdesk`     | Desktop icons |
| `dtterm`     | Terminal |
| `dttop`, `dtcalc` | System monitor and calculator |
| `dtclip`     | What was copied lately |
| `dtnote`, `dtpaint` | Notepad and Paint |
| `dtview`, `dttunes` | Picture viewer and music player |
| `dtvideo`, `dtdoc` | Video player and PDF viewer |
| `dtgreet`    | Login screen, for LightDM |
| `dtprint`    | Print a file, by CUPS |
| `dtpack`     | A look into zip and tar files |
| `dtpeople`   | Contacts: your friends from every world |
| `dtclock`, `dtmemo` | Alarms, timers and a stopwatch; sound recorder |
| `dtsearch`   | Search, on the Windows key |
| `dtlens`     | Magnifier |
| `dtrec`      | Videos of the screen |
| `dtreport`   | What is known when a program failed, to keep or send |
| `dtwidgets`  | Sticky notes, weather, music, friends, and the pet |
| `dtsaver`    | Screensavers and the lock |
| `dtlink`     | Network window |
| `dtblue`     | Bluetooth window |
| `dtshot`     | Pictures of the screen |
| `dtcast`     | Big screens: shows your screen, a window or a picture to a room |
| `dtopen`     | Opens a file with the program chosen for it, and starts programs at login |
| `dtapps`     | Picks applications to make shortcuts to, and their icons |
| `dtfurn`     | Furniture Maker, a small pixel editor |
| `dtsync`     | Keeps shared folders in step, gives reminders, and tells what waits in your worlds, in the background |
| `dtcal`      | Calendar: your own and those you share |
| `dtbot`      | Lets a program of yours be in a world |
| `dtfiles`    | File manager |
| `dtsettings` | Themes, background, colours, cursor, windows, nickname, key backup |
| `proto`, `dtnet`, `dtui`, `dtlaunch`, `dtwall`, `dtsound`, `dtchime`, `dtbus`, `dtdisks`, `dtops` | Libraries: protocol and crypto, client networking and records, drawing, shortcuts and icons, backgrounds and cursors, sounds, D-Bus, drives, what is done to files |

Everything is Rust. The desktop draws with plain X11 requests (`x11rb`), so
there is no toolkit to install.

## Build it yourself

    make                      # cargo build --release
    sudo make install         # then choose "Dialtone" at your login screen
    make try                  # or try it inside a window (needs Xephyr)
    make try ARGS="--as anna" # as someone else, for two at once
    cargo test

## Taking part

It is early days. If something breaks, please
[open an issue](https://github.com/lostfile1/Dialtone/issues) and say which
version it is and what you did. Changes are welcome too: run `cargo test`
first, and keep to the [rules for versions](docs/PROTOCOL.md#versions) if you
touch what is sent between programs.

[MIT licence](LICENSE).
