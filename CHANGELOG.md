# What's new

## 0.21.0

**In worlds**

- **Seasons.** A world has four, a day each; the corner says which. What bites and what grows well changes with
  them: `/season` tells. Rain waters what is planted, fog brings the rare fish, snow the trout and the cod. The
  owner can keep a season or follow the calendar: `/season winter`, `/season real`, `/season quick`.

**On the desktop**

- **A look into archives.** Opening a zip or tar file shows what is in it; one file can be opened or taken out
  without unpacking the rest.
- **Tar files** (`.tar`, `.tar.gz`, `.tgz`, `.tar.xz`, `.tar.bz2`, `.tar.zst`) are unpacked by Files like zips.
- **Pictures of the screen can be marked.** Click the notice after taking one: Paint opens it, with three new
  tools, Arrow, Blur and Crop. Paint opens pictures up to 3840 points across as they are.
- **Contacts**: your friends from every world in one window, with a note for each, a letter to any of them, and
  Add for a key that someone gave you.

The jukebox was there already: a jukebox from the furniture list, then J.

Update the server too for the seasons. Older and newer versions still work together.

## 0.20.2

- **The calculator follows its window.** Larger, it has larger keys and more of the tape; smaller, lower keys.
  Before, a larger window was half empty and a smaller one cut the keys off.
- **Windows know how small they may get.** No program can be pulled so small that its buttons are cut off any more.
  The window manager keeps to what a program says, also for programs that aren't ours.
- **Windows with one size** - Clock, Sound Recorder, Screen Recorder, Print, Problem Report, Furniture Maker, Look &
  Settings, the games - can't be pulled larger into empty grey, and their button for filling the screen is grey.
- A window can be pulled by its right and its lower edge too, not only by the corner.
- Print showed its note about CUPS cut off; with the largest words Clock and Sound Recorder cut theirs.

## 0.20.1

- **Walking no longer halts.** Over the internet your character stopped for a moment now and then, and over a slow
  line it walked in jerks at a third of the speed: every step waited for the world's answer. Now you walk at once
  and the world follows, so it is as even over a slow line as at home. Others walk more evenly too.

This needs the new server as well as the new desktop. With an older one of either, walking is as it was.

## 0.20.0

**In worlds**

- **Cooking**: a stove makes seven meals of what you catch and grow. They sell for more.
- **A museum**: a museum case shows the first of each fish and find, and who brought it.
- **Better tools**: `/buy rod` for longer and rarer fish, `/buy shovel` for rarer finds.
- **Auctions**: A on an item in the inventory puts it up for a day; L lists what is up.
- **Presents**: W on an item wraps it for someone, also for someone who is out; O opens one. `/gift NAME COINS` wraps coins.
- **Badges**: fourteen of them, shown as a little medal after the name.

**On the desktop**

- **Printing** with Ctrl+P from the PDF viewer, the picture viewer and Notepad. It needs CUPS.
- **Keyboard layout** and a second one to switch to: Look & Settings > Screen > Keyboard.
- **Clock**: alarms, timers and a stopwatch.
- **Sound Recorder** for the microphone.

The Dial menu has Clock and Sound Recorder; the magnifier is still under Look & Settings > Screen > Seeing, and on
Windows and +.

Update the server too for what is new in worlds. Older and newer versions still work together.

## 0.19.1

- **Fish, and what you dug up and grew, have folders of their own** in the inventory: Fish, Dug up and Grown. The ones you
  have already are moved there by themselves.

## 0.19.0

**In worlds**

- **Trading**: click someone and choose "Trade...". Both put up coins, finds and items, and nothing changes hands
  until both agree to the same.
- **The owner's own shop**: `/price` puts a price on the furniture that comes with Dialtone and on everything below,
  and can make a thing rare: `/price halo 500 3` sells only three.
- **Special hats, outfits and pet coats** in the wardrobe, bought with coins.
- **A bike** (R) that is twice as fast, and **a boat** that crosses water.
- **Contests**: `/contest fish 10 100` for the biggest fish, `/contest race 100` for the first at the flag.
- **T** shows the best of the world: most coins, biggest fish, most games won.

**On the desktop**

- **A video player**, which needs `ffmpeg`.
- **A PDF viewer**, which needs `poppler`. It shows the words of .docx and .odt files too.
- **A login screen** of its own for LightDM: `dtgreet --try` to look at it, `sudo dtgreet --on` to use it.
- **Sticky notes can remind you**: click the bell at the top of one.

Update the server too for what is new in worlds. Older and newer versions still work together.

## 0.18.1

- **How many coins you have** stands in the corner of the world window. What comes or goes shows beside it for a moment, and
  `/coins` says it in the chat.
- **The owner can hand out coins**: click someone and choose "Give coins...", or `/coins give NAME 50`. `/coins give everyone 50`
  is for all who are here. `/coins take`, `/coins NAME` and `/coins list` are there too. It works for people who are out.
- Anyone can click someone and choose "Give coins..." to give some of their own.
- A world that was off at midnight counts whoever comes in first for the right day in the owner's letter.

Update the server too for `/coins`.

## 0.18.0

**On the desktop**

- **Search**: press the Windows key by itself and type to find any program, setting, open window or file.
- **Pictures** and **songs** open in Dialtone's own windows. The music player has playlists, goes on when its window is
  closed, and has buttons in the panel. Play keys on the keyboard work.
- **Zip files**: pack and unpack with the right button in Files.
- **Look & Settings > Screen > Seeing**: warmer colours in the evening, larger words, and a magnifier.
- **Videos of the screen**: all of it, a window or a part, with sound if you like. Windows+R begins and ends one.
- **Problem reports**: when a program stops by a fault, a window shows what is known, for you to save or send.

**In worlds**

- **Q** waves, dances, cheers and more, and **S** sits down anywhere.
- **Click a line in a channel** to put a mark under it.
- **K** is a camera. Hang what you take in a frame at home, or put it on your page.
- **Coins**: sell what you catch, dig up and grow, or win at games. Ask coins for furniture you made, and sell it over
  a shop counter in your home.
- **A letter each day** to the world's owner: who came, what was built, and any trouble. `/daily off` stops it.

Update the server too for what is new in worlds. Older and newer versions still work together.

Also: Tab in the furniture list reaches "My own" again.

## 0.17.4

A check of everything, with programs that clicked, typed and sent nonsense at random for a long time.

**Settings can't be lost.** Two programs that saved a setting at the same moment could undo each other's, or
all of them. They take turns now, and no file is ever seen half written. The same goes for shortcuts, friends,
worlds, letters and whom you ignore.

**Friends and ignoring.** The World Browser could put back an older list over what was changed in the chat. It
only changes what you change now, and sees within seconds what the chat did.

**The desktop's icons** are no longer made anew each time some setting changes, which also closed an open menu.

**Servers go on.** Something that goes wrong for one visitor can't stop a whole world any more, only send that one
out. Update the server for this.

## 0.17.3

Taking one shortcut off the desktop could make all of them disappear. They weren't gone: the desktop had
stopped, and showed them again after the next login. Only the one you choose goes now.

If a part of the desktop does stop by a fault, it starts again by itself.

## 0.17.2

In **Add a Shortcut**, the last icons were under the buttons. They have rows of their own now, as many as the
window needs.

The terminal no longer writes an error when its last tab is closed.

The light you carry in the dark, and the clearing around you in fog, go along smoothly when you walk. In 0.17.1 they
jumped from tile to tile, and the dark flickered over you.

## 0.17.1

**Walking looks like walking.** People glide from tile to tile where they used to jump, and the view goes along
smoothly. Both legs move now, arms swing against them, and from the side the legs swing too. Pets follow the same
way. Pictures of your own move their feet.

Holding an arrow key walks evenly, without the wait after the first step. A tap is still one step.

Only the desktop is new; servers can stay on 0.17.0.

## 0.17.0

**Several desktops.** The panel has numbered little screens: click one, or press Ctrl+Alt+Left or Right.
With Shift the window you are in comes along. Settings, Windows says how many there are, up to nine.

**Windows snap.** Drag one to the left or right edge to fill that half, to a corner for a quarter, or to
the top for all of it. The Windows key with the arrows does the same. Drag it away and it has its old size
again. Right-click a title bar for all that a window can do.

**A terminal of our own.** It has tabs, copy and paste, 10,000 lines to scroll back through, search
(Ctrl+Shift+F) and links you can open with Ctrl+click, in the terminal themes from 0.16.1. Ctrl and + makes
the words larger at once. xterm isn't needed any more. In Files, right-click for "Open a terminal here".

**System monitor and calculator.** The monitor shows processor, memory, network and disk, and which
programs use them, and ends one that is stuck (Ctrl+Shift+Esc). The calculator takes whole sums as you
would write them.

**Copied lately.** Windows key and V shows the last 40 texts and pictures you copied. Choose one to paste it
again, or pin it so that it stays. It is only kept in memory until you log out, leaves out what password
programs mark as secret, and can be turned off there. What you copied can still be pasted after its program
has closed.

**Clubs.** The new button in the chat lists the groups in a world. Start one, ask people in, and you have a
channel only members see, a shelf for files in Storage, and a home where all of them can build. A leader and
officers look after it. The world's owner can say who may start one.

Clubs need this version on the server too. Someone with an older one still sees a club's channel, but not
the list.

## 0.16.1

**More homes for the owner.** Whoever owns a world can have as many homes as they like: `/home new`, or F6
in the list of homes. Everyone else still has one. This needs the new version on the server.

**Terminals have themes of their own.** Look & Settings has a page for them: ten looks, colours you mix
yourself, and larger words. Until now a terminal always took the page colour of the desktop's theme, so
it changed whenever that did. "Like desktop" still does; any other choice stays. Terminals that are open
change at once, and those that other programs open now look the same, where before they were black.

## 0.16.0

**Things that react.** Levers, buttons and floor plates can work lamps, sounders, gates, a hidden
door behind a bookshelf and a wall that opens. Put them down, choose **Connect** while building (W),
click one and then what it should work. A lamp or gate can want all of several, or be the other way
round, so puzzles and haunted houses need no programming.

**Channels in the chat.** #general, #help and #trading are heard by everyone in the world, wherever
they are, and keep the last 100 lines each. New ones stand out until you have read them. The owner
makes more with `/channel`, and says which ranks can write in one or see it. `/unsay` takes a line back.

**Chat from a phone.** `/phones on` gives a world a chat page for any browser, at the world's own
address. Friends without Dialtone choose a name; `/phone` links your own phone to you. It is off until
the owner turns it on, and not encrypted unless you put it behind HTTPS.

**Big screens.** Put one up, click it, and show your whole screen, one window or a picture to those in
the room.

**Notices while you are out.** Letters, files, rings at your door, events and your name in a channel now
reach you with no world open. Settings, General, "Worlds" turns that off.

**Areas for ranks.** Drag over a part of the land with **Area** while building, and a rank can build
there and nowhere else outside. `/area` names them and says for whom.

**Mended:** with `/storage all`, people without a rank weren't told that they have storage when they came
in, so files dropped on someone went the old way.

These need this version on the server too. Someone with an older one can still visit; they don't
see the new pieces, channels or screens.

## 0.15.0

**Storage: keep files on a world's server.** It is in the Dial menu, and at the left in Files
under the worlds you know. Files take no room on your computer until you fetch them.

**Where you put a file says who sees it.**

- **Private**: only you. Files are locked before they leave, so the server's owner can't read them.
- **Friends**: all your friends. Who stops being a friend stops seeing it.
- **Public**: everyone in that world, and what others put there is there too.
- Drag files from one to the other. For just a few people, there is "Share with..." in Private.

**Drop files on a person** in the world, on a name in your friends list or in the chat, and they
get them, with a notice that opens them. They don't have to be there.

**Shared with me** is one list, the newest first, with who it is from.

**Shelves with files** for rooms: put files on one, and anyone you let in can take a copy. Who
builds in the room can add. And **a safe**, which opens your own storage.

Files can be up to 2 GB. One that breaks off goes on where it stopped: put it there again.

**For owners.** Admins and builders have storage from the start, 1 GB each and 10 GB for all
together. `/storage` changes that: for everyone, for the ranks you choose, or off. The web page
has it too. Backups of the world leave stored files out.

Storage needs this version on the server as well as on the desktop. Where you have no storage, files
go from hand to hand as before.

Also: the right button now brings a window to the front, so that the keys go to it.

## 0.14.0

**Updates with one click.** "Update..." in the Dial menu, or a click on the notice, shows what is
new, fetches it, checks that it came whole and puts it in. It asks for your password. On
a server, `sudo dialtone-world update` does the same with a backup first, and so does the
owner's `/update` in the chat, or Update on its web page.

**Building goes faster**

- Hold the mouse and drag to paint or delete.
- Box: filled, or only its edge with Shift. Fill: all that is joined up.
- Copy a part with its furniture and paste it, here, in another room or in another world.
- Each of these is one step to undo. Furniture can now stand anywhere on the land.

**Take back what someone did.** `/rollback NAME 2h` undoes what one person changed outside
and in the world's rooms, except where others have changed it since. `/whodid` says who changed
what you stand on. Changes are kept for 30 days, from this version on.

**What was said lately.** Who comes in sees the last 50 things said outside. `/recent` turns it
off, and forgets them.

## 0.13.0

**The chat is a program of its own.** It is in the Dial menu with its own icon, and no longer
opens or closes with the World Browser.

- Join the chat of any world without going in. Others see you as "(chat)", and nobody stands
  there for you.
- Be in several worlds at once, each in a tab.
- With the World Browser open in the same world, both work together: Enter in the world goes
  to the chat, and you are there only once.
- Leave the world, and you stay in its chat until you close the tab or the window.
- The line at the bottom of the world shows tips and what the world tells you about what you
  do there. Talk, private messages, who comes and goes, files offered, mail and the answers to
  commands you type are only in the chat.

Joining a chat without going in needs this version on the world's server too. On an older one,
you are seen standing where people arrive.

## 0.12.0

**Delete, undo and redo while building.** Press B, then X to delete what you click, Z to
undo and Y to redo, or use the buttons at the top. A board or shelf comes back with
what was on it.

**Ranks, with chat prefixes.** Owner, Admin, Helper and Builder are there from the start,
and the owner can make more. Each has a list of what it allows, and a coloured prefix that
stands before the name in the chat and above the head. P shows them; click a person to give
them one. Helpers and builders from before keep theirs.

**Only the owner and admins can change the world outside,** and any rank you allow it to.
Builders can make a home and build in it, but no longer build outside or in other people's
homes. This also holds for builders in worlds made before.

**Fixed: getting stuck in a wall at a door**

- Coming out of a room could put you inside the walls around it. You now arrive on the
  open side.
- With something right in front of a door, you ended up in the wall itself. Now you arrive
  next to it, and nothing can be put where it would block a door.

Both the world's server and the visitor need this version for deleting, undoing and ranks.

## 0.11.0

**Fixed: the background was not always shown.** After logging in it could be painted over
with a plain colour, and choosing the same one again did nothing.

**Files can now do things to files**

- Copy, cut and paste, also to and from other file managers. If there is one of that name
  already, you are asked: replace it, keep both, or leave it.
- Rename, new folder, new text file, and "Open with".
- Choose several with Ctrl or Shift.
- **A Trash**, the one that other Linux desktops use, from which things can be restored.
- Drag files to another folder, window or program, or to the Trash.
- Search a folder and all below it as you type.
- Dates, sorting, hidden files, and how far a large copy is, with a button to stop it.
- All of it is in the menu of the right button.

Backgrounds can be WebP pictures too.

## 0.10.0

- **Start programs at login**: Look & Settings > Apps. What you had set up to start in
  another desktop starts here too, and can be turned off for Dialtone alone.
- **Choose what opens** your links, pictures, videos, music, PDF files and text. Other
  programs go by it as well.
- **USB drives and cards**: you are told when one is plugged in, and Files has them at the
  left. The sign beside one writes what is left and lets you take it out.
- **Bluetooth**: connect headphones, controllers, keyboards and more from the panel, with
  how full their batteries are.
- Files has places at the left: your folders and drives.

## 0.9.0

**What a desktop needs every day**

- **Shut down, restart and sleep**: Dial > Shut Down. If you have a passphrase, the screen
  is locked before the computer sleeps.
- **Sound**: how loud, the microphone and where it plays, from the panel. The keys for it
  work, and so does the wheel over the icon.
- **Network**: see what you are connected to, and join, leave or forget Wi-Fi. Needs
  NetworkManager.
- **Battery and brightness**, with a warning when it runs low and the keys for brightness.
- **Notices from other programs**, with their pictures and buttons.
- **Tray icons** and their menus, of the new kind and the old.
- **Full screen** for films, games and browsers. The panel, the screensaver and pop-ups
  stay away meanwhile. Alt+F11 does it to any window.
- **Pictures of the screen**: Print Screen for all of it, with Alt for a window, with Shift
  for a part. They are in Pictures/Screenshots and can be pasted.

## 0.8.0

**The whole desktop in a window**

- `dialtone-window`, or "Dialtone in a Window" in the menu of the desktop you have, opens
  all of Dialtone without logging out. It needs Xephyr.
- It is a test person with a key, settings and files of their own, so nothing of yours is
  touched. `--as anna` opens one for someone else: two of them can meet in a world.
  `--fresh` starts over, and `--mine` is you.
- The window can be resized and maximised.
- The menu of the desktop no longer goes behind the panel near the bottom.

## 0.7.0

**For every screen**

- **Size of everything**: Normal, Double or Triple, in Look & Settings > Windows. Automatic
  chooses for you, so a 4K screen is no longer full of tiny letters. Points stay square and
  sharp. Other programs that understand such a setting are started at the same size.
- **Changing the resolution** while you are logged in: the panel, background, icons and
  windows follow at once.
- **More than one screen**: the panel, icons and widgets are on the main one, and each has the
  whole background. Windows open where the mouse is and fill the screen they are on.
  Unplug one, and its windows come over to the other.
- The lock covers a screen that is plugged in while it is up.

## 0.6.0

**The seasons**

- **34 pieces of furniture**, under Seasons in the furniture window: cherry trees, tulips and a
  garden swing; a paddling pool, an ice cream cart and a barbecue; carved pumpkins, a
  scarecrow and a harvest table; a tree with lights, a snowman, a sleigh, nine candles,
  paper lanterns, ice to skate on, and more. Those with a light in them glow at night.
- **8 themes**: Blossom, Meadow, Beach, Firefly, Harvest, Pumpkin, Snowfall and Evergreen.
- **6 backgrounds**: spring, the beach, autumn, a haunted house, snow, and New Year.
- **4 screensavers**: petals, fireflies, leaves and snow.
- **6 hats**: a party hat, a straw hat, flowers, a witch's hat, a bobble hat and rabbit ears.

Whoever visits with an older version sees plain boxes for the new pieces, and another hat.

## 0.5.1

**Easier on the eye**

- The Dial menu shows which row you are on. The arrow keys, Enter and Esc work in it, and in
  the menu of the desktop.
- What is chosen stands out from what isn't, above all in dark themes.
- Windows open beside the desktop icons, not on top of them, and the chat next to the world.
- Names too long for their place end in two dots. Files says `Home` and `~/Pictures`
  where it gave the whole path.
- The way out of a room has its sign below the door, where nobody stands in front of it.

**Fixed**

- The screen can be locked while a menu is open, and Ctrl+Alt+L is answered at once.
- With many shortcuts, the Dial menu could be taller than a small screen.
- Paint and the Furniture Maker fit on a screen of 800 by 600.
- In the Furniture Maker, a large piece was drawn over the colours.
- After you hung a picture, it could open again by itself.
- A window button could show the icon of a program that had been closed.

## 0.5.0

**On the desktop**

- **Notepad and Paint.** Paint saves PNG, and its pictures can hang on a wall in a world.
- **Widgets**: sticky notes, the weather, a music player, and which friends are about.
- **Screensavers**: flying telephones, stars, lines, a clock, or a live view of the
  world you are in. **Ctrl+Alt+L** locks the screen.
- **Sound themes** for logging in, notices, windows, and a modem that dials when you
  join a world. Five to choose from, or files of yours.
- **A pet**, one of eight. It walks about on your desktop, and follows you in worlds
  where others see it.

**In worlds**

- **Swap shelves**: leave a theme, a cursor or an icon for others, and take theirs.
  `/wear` puts on what you just took.
- **Picture frames** to hang a picture of yours in.
- **Fishing, digging and growing** in the endless land. Seeds grow in real time.
  **C** opens your book of finds.
- **Home pages.** Every home can have a page like the first ones on the web, with links, a
  visitor counter and a ring that goes from one to the next. F4 in the list of homes
  reads it.

Worlds need this version too for shelves, frames, finds and pages.

## 0.4.1

**Animated cursors.** Add an `.ani` file from Windows, or a Linux cursor that moves, in
Dial > Look & Settings > Cursor.

## 0.4.0

**Make the desktop your own.** All of it is in Dial > Look & Settings, and takes
effect at once in every window that is open.

- **18 themes**, light and dark, and your own: change any colour with sliders and
  give the theme a name. Each is one small file that you can pass on.
- **Backgrounds**: six scenes and ten patterns drawn in the colours of your theme,
  or a PNG or JPEG picture of yours.
- **Cursors**: ten to pick from in three sizes, or add your own from a PNG, a Windows
  `.cur` or a Linux cursor file.
- **Application icons**: shortcuts show the program's own icon, whether it is PNG, SVG,
  ICO, XPM or JPEG. Right-click one to change its name or icon: take one of 24 that
  come with Dialtone, or any picture. The Dial menu and the window buttons have
  icons too.
- **Windows**: five kinds of title bar, buttons on the left or the right, the panel at
  the top or the bottom, a 12 or 24 hour clock, and the date.

Fixed: putting a shortcut in the Dial menu no longer undoes its name.

## 0.3.0

- **A bell at every door.** Ring at a home that is only for friends, and its owner
  gets a notice and can let you in. If nobody is in, they hear of it later.
- **A guestbook in every home**, and a letterbox outside. Click a house to see whose
  it is, ring, write in the book or leave a letter.
- **Boards that do something**: things to do, a poll, notices, and what's on. Say you'll
  come to something and it goes into your own calendar, which reminds you.
- **Homes can start as** a shop, a library, an arcade, an office or a studio.
- **A world to show**: `dialtone-world new NAME --owner KEY --demo` makes one with a guide,
  sample homes and boards already in use.
- Someone new can find a world to begin with in their list, once there is one in
  [worlds.txt](worlds.txt).

## 0.2.1

What a last check of 0.2.0 found. Whoever runs a server should take this one.

- Laying `/square` in an older world stopped the server if someone was in the old
  house, and could take the walls off a house that stood on the lawn.
- `/grow` could move the place where people arrive off its square.
- After `/home` in the chat, what you type goes into the window that opens.
- A newly made room survives a power cut.

## 0.2.0

**Every world is on a dedicated server now.** The server is a download of its
own: one program for any Linux, without a desktop. The desktop only visits.
A My World made with 0.1 stays where it is, and `dialtone-world adopt` moves it
to a server.

New for those who run one:

- Look after a world from a terminal (`dialtone-world console`) or a web page:
  who is there, notices, mute, kick, ban, settings and backups.
- A server at home can ask the router to let visitors in, or be reached through
  another server that passes calls on without being able to read them.

New in the worlds:

- **Homes.** A world is a directory of homes (H), each with rooms and levels, for
  everyone, for friends only, or by address. `/home` makes one.
- **A village.** Homes have houses on the map, with a path to the square and lit
  windows when someone is in.
- **Land without end**, 100 million tiles across, and a map that zooms out.
- **A new start**: a paved square with a board of homes, a map and phone boxes, in
  place of the old starting house. `/endless` and `/square` bring both to older worlds.
- Doors go in walls, and `/stairs` leads to another level when those are full.
- **Bots** to talk to: they greet, answer, give, swap and ask quiz questions.
  `/bot help`. Programs can visit too, with examples for dice and Discord.
- **Other places outdoors** (`/land`), up to 200 by 200 tiles.
- **Day, night and weather**, with street lamps and campfires.
- **Chess, cards and a drawing game.**
- `/invite` copies the address of the world you are in.

Also:

- Old and new versions get along from now on; what one side doesn't know is left
  out.
- Dialtone tells you when a new version is out. Settings turns that off.
- Dialtone is under the MIT licence.

## 0.1.0

The first release: the desktop, worlds, rooms, furniture, chat, voice, mail,
games, jukebox, shared folders, documents and calendars, backups and tools to
keep order.
