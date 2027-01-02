# The Dialtone guide

Everything the desktop and its worlds can do. To install it, see the
[front page](../README.md).

## Finding a world

Every world is on a server that somebody looks after. Paste the address someone
sent you at "Go to address" (Ctrl+V) and press Enter; worlds you have been to
stay in the list. Explore (F2) follows the portals between them to find more.

In a world, `/invite` copies its address for you to send to others.

To have a world of your own, [run a server](../server/README.md): an old PC or a
Raspberry Pi will do. Version 0.1 could also keep a world on your own computer.
If you made one it is still there, and that page tells how to take it along.

An address can go on to a home, or to a room in it: `HOST/mira/cellar`. `/invite`
from inside a home copies such an address.

## The square

![The square where people arrive](screenshot.png)

You arrive on the dial in the middle of a paved square. The board on the left
lists the homes here, the one on the right is a map, and the phone boxes call
other worlds. Behind them are what's on, and a noticeboard for everyone. Roads lead out to all sides, and the paths of people's houses join
them. **Home** on the keyboard, or `/start`, brings you back from anywhere.

A world made with an older version gets the square when its owner types `/square`.
That takes away the house such worlds began with.

## In a world

| Key | Does |
|-----|------|
| Arrows, or click | walk |
| Click a person | message, letter, give, befriend |
| Enter or `/` | go to the chat, or open it (Esc comes back) |
| I | inventory |
| Space | take what you are standing on; also fish, dig, water and pick, or look at a shelf |
| F, M, E | friends, mail, explore |
| J | the jukebox, if there is one |
| Tab | wardrobe, including your own 16x16 `~/Dialtone/avatar.png` |
| B | build, if you may: click to paint, `1`-`8` pick a tile |
| D, O, L, C, P, X | while building: brush, box, fill, copy, paste, delete |
| Z, Y | while building: undo, redo |
| Esc, twice | back to your list of worlds |
| H | the homes in this world |
| F4, in that list | read a home's page |
| C | your finds: fish, things dug up, seeds, and selling them |
| Q, or S | wave, dance, cheer and so on; S sits down |
| R | on your bike, and off it |
| T | the best of this world: coins, fish, games won |
| L | the auctions |
| O | open a present that waits for you |
| K | the camera |
| P | the ranks here |
| N | a map; outdoors `+` and `-` go nearer and further |
| Home | back to where people arrive |
| V | talk out loud: tap for on and off, or hold it while you speak |

On the start screen the same things are on F2-F6.

Anyone: `/who`, `/msg NAME TEXT`, `/r TEXT` (answer the last message),
`/mail NAME TEXT`, `/friend NAME`, `/send NAME FILE`, `/accept`, `/decline`,
`/ranks`, `/storage` (how much you use), `/pickup` (clear away something you put down), `/invite` (copy this world's
address), `/home`, `/start`, `/go HOME`,
`/knock HOME`, `/letin NAME`, `/pay NAME COINS`, `/trade NAME`, `/buy THING`, `/gift NAME COINS`, `/auctions`, `/museum`, `/badges`, `/top`, `/contest`, `/photo`, `/wave`, `/dance`, `/sit`, `/cheer`, `/laugh`, `/love`, `/wonder`, `/sleep`, `/page HOME` (read its page), `/wear` (put on the theme or
cursor you just took).

At home: `/room NAME`, `/stairs up` or `down`, `/undoor`, `/guest NAME`,
`/roommate NAME`.

Where you may build: `/note TEXT`, `/board NAME`, `/doc NAME`, `/share`, `/bot NAME`.

Admins: `/door ROOM`, `/undoor`, `/rooms`, `/portal ADDRESS LABEL`, `/unportal`,
`/item KIND NAME`, `/nobuild TILES`, `/square`, `/warp X Y`, `/keeper NAME`, `/land NAME`,
`/grow WIDTH HEIGHT`, `/time`, `/weather`, `/season`, `/roof`, `/announce TEXT`, `/builder NAME`,
`/helper NAME`, `/kick NAME`, `/ban NAME`, `/unban KEY`, `/bans`.

Owner: all of these, and `/admin NAME`, `/rank`, `/name NAME`, `/homes`, `/homelist`,
`/unhome NAME`, `/endless`, `/storage` (who may keep files, and how much), `/recent`, `/daily`, `/coins`, `/price`, `/contest`, `/update`, `/drops` (let everyone drop files, not just where they may
build). Item kinds: key, flower, gem, star, cup,
book, disk, coin.

### Waving, dancing and sitting

**Q** shows what you can do: wave, dance, sit down, cheer, laugh, love, wonder and sleep. **S** sits down wherever you
are. Dancing, sitting and sleeping go on until you walk; the others last a few seconds.

### The camera

**K** takes the hints and names off the world. Walk about, strike a pose with 1 to 8, and press **Space**. The picture goes
to `Pictures/Dialtone`, and you can at once

- hang it in a picture frame in the room you are in, if you may build there,
- put it on the page of your home,
- make it your background, look at it, or throw it away.

**N** leaves the names in. Later, Space at a frame of yours lists all your pictures, the newest first.

### Taking back what someone did

`/rollback NAME 2h` counts what someone changed outside and in the world's rooms in the last
two hours, and with `yes` after it takes it all back: tiles, furniture and notes. `30m`, `3d` and
`all` work too. Where somebody else has changed it since, it stays. It works for people who
have left or are banned, and Z takes it back in turn. `/whodid` tells who changed the tile you
stand on, or one beside it.

It takes a rank with `outside` and `order`, such as Admin, and works on those below you. Changes
are kept for 30 days. Left out are homes, which are their owners' business, and rooms, places
and portals made with a command.

### The chat

![The chat beside a world](screenshot-chat.png)

The chat is a program of its own: **Chat** in the Dial menu. In a world, Enter opens it or goes to
it, and Esc comes back.

- **Without the World Browser:** choose a world, or type its address. You hear and are heard by
  those who are outside there, and are listed with "(chat)" after your name. Messages,
  letters, friends, `/invite` and keeping order work; what needs you to be somewhere, such as
  building, giving things or notes, doesn't.
- **With it:** the chat shows the room you are in, and takes every command. When you leave the
  world, you stay in its chat.
- **Only there:** what people say, private messages, who comes and goes, files offered to you and
  the answers to commands. The line at the bottom of the world has tips, and what the world tells
  you about what you do in it.
- **When you come in** you see the last 50 things said outside, unless the owner turned that off
  with `/recent`. Turning it off forgets them. Who is banned takes their words along.
- **Worlds...** (Ctrl+T) joins another in a new tab. Tab goes to the next one, and the cross or
  Ctrl+W leaves. A name in red has something new. Closing the window leaves all of them.

#### Channels

Under the tabs are **Nearby**, which is what is said around you, and the channels of that world. What is
said in a channel reaches everyone in the world, in any room and in the chat only, and its last 100 lines
stay for those who come later. Click one, or use Ctrl+Up and Ctrl+Down. One in red has lines you haven't
read. If someone says your name there, you get a notice.

**Click a line** to put a mark under it: yes, no, love, laugh, wow or sad. Click a mark that is there to add yours, or to
take yours away.

`/unsay` takes back your last line there, and for those who keep order, `/unsay NAME` somebody else's.
`/channel` lists them. For whoever may give ranks:

- `/channel new NAME TOPIC`, `/channel topic NAME TEXT`, `/channel up NAME`, `/channel clear NAME`,
  `/channel remove NAME`
- `/channel write news admin` lets only admins (and the owner) write in #news; `everyone` opens it again.
- `/channel read staff admin, helper` hides #staff from all others.

#### Clubs

A club is a group in a world with things of its own: a channel, a shelf for files and a home. **Clubs**, at the
top of the chat, lists them. Click one to join it, or to ask; an officer of the club then lets you in. If
you are invited, it says so there.

- **Channel** is like the others, but only members see it. Not even the owner of the world does in the
  chat, though whoever runs the server could read it on its disk.
- **Files** opens the club's shelf in Storage. Members can add to it and take what is there. Files count for
  whoever put them there, are not locked from the server, and leave with that person.
- **Home** takes you to its home. An officer who may make homes in that world makes it. All members can go in and build.

**Start a club...** makes one; `/club new owls We watch the stars` does too. You can lead three and be in ten.
Its leader makes officers, hands it over, opens it to everyone or closes it for good. Click a member
to see what you can do. All of it also works by typing: `/club help`.

`/club start ranks` lets only ranks with "start clubs" make one, `/club start everyone` lets all. The owner,
and who may give ranks, can close any club.

#### From a phone

If a world's owner has typed `/phones on`, its chat is also a web page: `http://` and the world's address
with its port, such as `http://example.net:4040`. It has the channels and what is said outside.

- Anyone can choose a name there. They are shown with "(phone)", and mutes and bans count for them.
- To be yourself there, type `/phone` in that world's chat and open the link on your phone within ten
  minutes. `/phone off` unlinks your phones. A phone can only talk: no commands, no building, no private messages.
- `/phones linked` lets in only phones that are linked, and `/phones off` ends it.
- The page isn't encrypted, so others on the same Wi-Fi could read along, or speak as that phone.
  [Running a server](../server/README.md) says how to put it behind HTTPS.

### Ranks

![Ranks](screenshot-ranks.png)

A rank says what people may do in a world, and puts a coloured prefix before their name, in
the chat and above their head. **P** shows the ranks of the world you are in. Four are there from
the start:

| Rank | May |
|------|-----|
| **Owner** | everything |
| **Admin** (`/admin NAME`) | everything below, but not change ranks or the world's own settings |
| **Helper** (`/helper NAME`) | mute, put out and ban |
| **Builder** (`/builder NAME`) | make a home, keep files on the server |

The owner can change them, and make more: press P, then Enter on a rank to switch what it may
do, its prefix and its colour; `+` and `-` move it up and down. **To give someone a rank**, click
them and choose "Their rank...", or use the server's web page.

| What | Allows |
|------|--------|
| `outside` | changing the world outside |
| `rooms` | building in the world's own rooms |
| `places` | rooms, outdoor places and portals: `/door`, `/land`, `/portal`, `/square` and so on |
| `home` | making a home |
| `storage` | keeping files on the server, see [Storage](#storage) |
| `files` | dropping files anywhere |
| `items` | `/item` |
| `sky` | `/time`, `/weather` and `/season` |
| `warp` | `/warp` |
| `announce` | `/announce` |
| `order` | muting, putting people out, the log |
| `ban` | `/ban`, `/unban` |
| `ranks` | giving ranks below their own |

Someone can have several ranks. They may do what any of them allows, and the highest one with a
prefix is shown. Nobody can give a rank as high as their own, or one that allows what they may
not do, and nobody can mute, put out or ban someone who stands as high as they do.

The same by typing, there or in the server's console:

    /rank new gardener Green     a rank, and its prefix
    /rank allow gardener outside items
    /rank deny gardener items
    /rank prefix gardener Grower     or none
    /rank color gardener green
    /rank up gardener     also down, delete
    /rank give sam gardener     also take

### Who may build where

**Outside**, only the owner, admins and other ranks with `outside`. That is the land, and the
places made with `/land` or opened with `/roof`. A builder's home still gets its house there.
**In homes**, only those they belong to, and the owner of the world. **In the world's own
rooms**, ranks with `rooms`, and whoever `/keeper NAME` lets in that one. Fishing, digging and
planting are for everyone.

**Areas** let a rank build in one part of the land and nowhere else out there. Whoever builds outside and
may give ranks presses B, chooses **Area** and drags over the land. It is for the lowest rank at first.
`/area` lists them, `/area area1 for builder, artist` says for whom, `/area area1 name Market` names it,
and `/area Market remove` takes it away; what was built stays. While building, dashed lines show where
your areas are.

### Deleting and undoing

Press **B** to build. The tools are at the top:

| Tool | Does |
|------|------|
| **Brush** (D) | paints where you click or drag |
| **Box** (O) | drag for a filled box; with Shift only its edge, for walls |
| **Fill** (L) | changes all that is joined up and the same, up to 4,096 tiles |
| **Copy** (C) | drag over a part, with the furniture that is all in it |
| **Paste** (P) | puts it down where you click, also in another room or world |
| **Delete** (X) | takes away what is outlined in red; drag for more, with Shift a whole box |

Delete takes furniture first, then a note or an item, then what was painted, back to the
ground that was there. Esc goes back to the brush.

**Undo** (Z) takes back your last 200 changes in the place where you are, one at a time,
and **Redo** (Y) does them again. A board, shelf or cabinet comes back with all that was on it.
You only undo your own changes, and not where somebody has changed it since. The list is
kept until the world's server restarts. Whiteboards, documents and files on the ground
can't be brought back, so they are only removed with `/pickup`.

### Rooms

`/door Workshop` puts a new room behind the wall you stand beside, with a door in
that wall. A wall takes a door on every second tile, away from the corners. When the
walls are full, `/stairs up` or `/stairs down` adds another level. Outdoors, a door
stands where you are. Chat, notes and files stay in their room.

### Homes

![The homes in a world](screenshot-homes.png)

A world is a directory of homes. **H** lists them: type to search, Tab sorts by
who is in, name, newest or lately used, and Right shows the rooms in one. Enter goes
there. The list also comes up when you arrive; F5 in it turns that off.

`/home` makes one of your own, or changes it. You choose

- its **name**, and a line about it for the list,
- what it **starts as**: a living room, an empty room, a shop, a library, an arcade, an
  office or a studio. All of it can be changed later,
- **who can come**: everyone, friends only (those you add with `/guest NAME`), or
  not in the list, for people who have its address,
- **a house on the map**, with its walls and roof. It goes to a free plot in the
  village, or where you point: green fits, red doesn't. A path is laid to the
  square. Its windows are lit when someone is in.

Inside, `/room Cellar` makes a room behind the wall you stand beside, and
`/stairs up` another level. `/roommate NAME` lets a guest make rooms in your home
too, up to a quarter of what it holds. `/undoor` beside a door takes a room away.

Whoever owns the world can have more than one: `/home new`, or F6 in the list (H), makes another. `/home NAME`
changes the one of that name, and F2 the one you have picked in the list. `/guest`, `/roommate` and
`/home remove` are for the one you are in.

#### At the door

Click a house (or F3 in the list) to see whose it is, go in, leave a letter, or write
in the guestbook, which also lies inside.

A home for friends only has a **bell**. Its owner, and guests who may make rooms there,
get a notice with "Let them in". Whoever is let in goes straight inside, and can come
and go for half an hour. If nobody is in, the owner is told when they are back. Ringing
is not possible for people the world has muted, and nothing reaches you from those you
ignore. Everybody can write in the guestbook, but only those who may go in can read
it, and its owner can take lines out.

In a new world, only builders can make homes (`/builder NAME`). `/homes` lets everyone.
A home holds 32 rooms unless the server says otherwise. All of it is kept on the
world's server, and whoever runs it can open any room. `/homelist` shows which homes
nobody has visited for long, and `/unhome NAME` removes one.

#### Its page

![A home page](screenshot-page.png)

Every home can have a page that people read without walking there: **F4** in the list,
"Read its page" at the door, or `/page HOME`. The counter goes up once a day for each
person. "Ring" goes on to the next home that has one.

On your own, press **Write it**. The page opens in Notepad as a text file, and is up
when you save it there. The marks are

| Line | Becomes |
|------|---------|
| `!style stars` | the look: paper, night, stars, mint, rose, terminal, bricks or clouds |
| `# Words` and `## Words` | a large heading, a smaller one |
| `* Words` | an item in a list |
| `> Words` | a line in the middle |
| `---` | a coloured rule |
| `-> library My favourite place` | a link to another home in this world |
| `:star phone house:` | up to a row of the 24 icons that come with Dialtone |
| `!photo 1` | a picture you took with the camera (**K**); it writes this line for you |

Move the `!photo` line to where the picture should be. Without its line a picture is gone. A page holds six.

The files are in `Dialtone/Pages`. If only friends may come in, only they can read it.

### Land without end

The land goes on for 50 million tiles each way from the square. It is worked out as you
walk, and only what people change is saved. On the map, `-` shows more and more of it.
`/nobuild 30` keeps visitors' houses 30 tiles away from where you stand.
A world made with an older version keeps its fence until its owner types `/endless`.

#### Fishing, digging and growing

The line at the bottom says what **Space** does where you stand.

- **Fish** beside water: cast, wait, and press Space again within two or three seconds of
  the bite. What lives there depends on whether it is a lake or the sea, day or
  night, and rain.
- **Dig** where there is a cross in the ground. There are new ones each day, further out
  than the village.
- **Plant** the seeds you dig up, from your finds (**C**), on grass a little way out. They
  grow whether anyone is there or not: a tulip takes 4 hours, a telephone tree 4 days.
  Watering helps, and anyone can water. What is ripe is yours to pick for
  three days, and anyone's after that.

Your finds are kept by that world. Enter on one makes it an item, to keep in your inventory
or give away. Such items have folders of their own in the inventory, and on the disk in `Dialtone/Items`:
**Fish**, **Dug up**, **Grown** and **Meals**. The ones you had before are moved there the next time you start the world browser. **S** sells one for coins, **A** all of that kind.

#### Coins and shops

Every world has coins of its own, and keeps count of them itself. How many you have stands in the corner of the world
window, with what came or went beside it for a moment. `/coins` says it too, also in the chat and on a phone. You get them by

- selling what you catch, dig up and grow: what is rare or takes long is worth more,
- winning at checkers, chess and cards, and a good game at the arcade, up to 50 coins a day,
- selling furniture you made,
- somebody giving you some: click them and choose "Give coins...", or `/pay NAME COINS`.

**The owner** can hand out new ones, also to people who are out:

| | |
|---|---|
| `/coins give NAME 50` | give someone coins; "Give coins..." on a person does the same |
| `/coins give everyone 50` | to all who are here |
| `/coins take NAME 50` | take some back |
| `/coins NAME`, `/coins list` | what someone has, and who has the most |

It is written down in `/log`. At the server it works without the `/`.

**Trading.** Click someone and choose "Trade...", or `/trade NAME`. When they say yes the same way, a table opens for
both: put up coins, what you caught, dug up and grew, and items from this world. Left and Right change how many.
Nothing changes hands until both have pressed Enter on "Agree" for the same table; any change takes both agreements
back. Esc, walking into another room or leaving ends it with nothing lost.

**Things to wear and ride.** The wardrobe (Tab) has three more rows: special hats, outfits, and coats for your pet.
You can try each on; Enter buys it, for this world. A **bike** (`/buy bike`, then **R**) is twice as fast outdoors, and
with a **boat** (`/buy boat`) you just walk onto water. What you bought in one world you have there only: each
world counts its own coins.

**The owner's own shop.** `/price` lists what the world itself sells. The owner says what each costs, and can make
a thing rare:

| | |
|---|---|
| `/price crown 300` | what a hat, an outfit, a coat, the bike or the boat costs; 0 makes it free |
| `/price Sofa 40` | furniture that comes with Dialtone can cost coins too; **P** in the furniture window does the same |
| `/price halo 500 3` | only 3 can ever be bought |

What the world sells is paid to nobody: those coins are gone. The owner has everything without paying.

**Contests.** The owner can hold one at a time. The first gets the prize, the second half of it, the third a quarter.

| | |
|---|---|
| `/contest fish 10 100` | for 10 minutes: whoever catches the biggest fish wins 100 coins |
| `/contest race 100` | typed where the finish is: a flag stands there. Then walk to the start, wait for the others to stand by you, and type `/contest go`. A race is run on foot |
| `/contest stop` | call it off; nobody is paid |

**T**, or `/top`, shows who has the most coins, caught the biggest fish and won the most games.

**Cooking.** Put a **stove** from the furniture list in your home, stand beside it and press Space. It shows seven
meals and what each takes: fish, and what you grew. A meal sells for more than twice what went into it, or you make
it an item (Enter in your finds) to give away; those go to a folder `Meals`.

**Better tools.** `/buy rod` gets a rod with which fish are longer and the rare ones bite twice as often;
`/buy shovel` a shovel that digs up rare things twice as often. Like everything the world sells, the owner says what
they cost with `/price`.

**The museum.** A **museum case** from the furniture list, anywhere in the world, shows what the world's museum has:
the first of each fish and each thing dug up, and who brought it. Space beside it, or `/museum`; Enter gives it one
of yours that it lacks, for three times what that sells for. There are 23 things to find.

**Auctions.** In your inventory, **A** on an item from this world puts it up for a day: choose where the bidding
starts. **L**, or `/auctions`, lists what is up; Enter bids the next step. Your coins are held while you lead and come
back when someone bids more. When it ends the winner has the item and you the coins, also if either is out; if
nobody bid, it comes back to you.

**Presents.** In your inventory, **W** on an item wraps it for someone who is here or one of your friends;
`/gift NAME 50 happy birthday` wraps coins with a few words. Whoever it is for hears of it, at once or when they
come, and opens it with **O**.

**Badges.** Fourteen things earn a badge, among them your first catch, cooking, giving to the museum, trading,
winning a contest or an auction, and catching every kind of fish. A little medal after your name says how many you
have; click someone and choose "Their badges" to see which, or `/badges` for yours.

**To sell furniture you made**, bring it into the world (U, "My own"), then choose it under "This world" and press **P**
for its price. From then on others have to buy it once before they can put it down, as often as they like. 0 makes it
free again. What stands somewhere already stays.

A **shop counter**, from the furniture list, sells what you have made when it stands in your home. Outside homes, one sells
all there is for sale in that world. Click it, or press Space beside it. If something of yours is sold while you are out, you
are told when you come back.

### Day, night and other places

![night](screenshot-night.png)

`/land Greenwood` puts a way in where you stand, to a new place outdoors with
woods, lakes and paths. `/land Greenwood 150 120` says how big; up to 200 by 200
tiles. `/grow WIDTH HEIGHT` makes the room or place you are in bigger. **N** shows
a map of it; click there to walk.

![map](screenshot-map.png)

A day takes two hours and the weather changes by itself. The owner can choose
otherwise: `/time real` follows the server's clock, `/time night` or
`/time 17:30` stays there, and `/weather clear`, `rain`, `snow`, `fog` or `auto`.

**Seasons.** A world has a spring, a summer, an autumn and a winter, a day each, so its year takes four days. The
corner says which it is, and `/season` what it brings:

| | bites | doesn't | grows twice as fast |
|---|---|---|---|
| spring | carp, trout, eel, mackerel | catfish, cod, swordfish | tulip, bluebell |
| summer | carp, catfish, eel, mackerel, swordfish | trout, cod | tomato, sunflower |
| autumn | carp, trout, catfish, eel, cod | mackerel, swordfish | pumpkin |
| winter | trout, cod | carp, catfish, eel, mackerel, swordfish | nothing: all but the telephone tree takes twice as long |

The other fish bite all year. The weather does its part: **rain** waters what is planted and brings the eel,
**fog** brings the rare fish twice as often, and in **snow**, which falls in winter where rain would, trout and cod
bite twice as often. The owner, or whoever has the sky, can say otherwise: `/season winter` stays there,
`/season real` follows the calendar, `/season quick` is a day each again.
At night street lamps, campfires and windows light their surroundings, and
everyone carries a little light. `/roof` takes the roof off the room you are in,
or puts it on.

### Bots

`/bot Rosa` puts someone called Rosa where you stand. Teach her to greet people,
answer to words, hand things out, swap them, or ask quiz questions:

    /bot Rosa greet Hello {name}, welcome to {world}!
    /bot Rosa say help, lost = The library is up the path.
    /bot Rosa give cake = cup Slice of cake

`/bot help` lists the rest. She only knows what she was told. Programs can be in
a world too, for games, news or a link to a Discord channel; see
[Bots](../examples/bots/README.md). Everything of the kind has "(bot)" after its
name, which no person's name can have.

### A room of your own

A visitor can have a room to decorate in two ways:

- They make a home, as above, once the owner has typed `/homes` or `/builder NAME`.
- The owner or an admin goes into a room indoors and types `/keeper NAME`. That person may then
  build and furnish there.

### Furniture

![room](screenshot-room.png)

Press B to build, then F (or U at any time) for the furniture list. There are
68 pieces to start with, and more for the seasons.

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

#### Things that react

Under Standard are a **lever** (stays as you put it), a **button** (on for four seconds) and a **floor plate**
(on while someone, or a bot, stands on it). They work a **signal lamp**, a **sounder**, a **gate**, a
**hidden door** that looks like a bookshelf and a **secret wall** that looks like brick.

- **Connect** (W) while building: click a lever, then what it should work. Again takes the line away.
  One lever can work many things, and many levers one.
- With a lamp, sounder or gate chosen, **A** changes between "any of them is on" and "all of them are on",
  and **N** turns it round: a gate that closes, a lamp that goes out. **S** changes what a sounder
  sounds like: bell, knock, creak, thunder, wind, magic, beep or door.
- With a lever chosen, **R** makes it fall back once nobody is in the room, so that a puzzle is there
  for the next ones.
- Lamps and gates can work others in turn.
- Click a lever or button to go there and work it, or press Space beside it. Everyone can.
- A gate never closes on someone. Connections go along when you move a piece in the same room, and
  come back with undo. A copy of a place comes without them.

#### Big screens

A **big screen** (under Standard) shows everyone in the room what one of you puts on it. Click it. **Show
something...** offers your whole screen, each open window, or a picture. A window is shown even while others
are in front of it. **Stop** ends it, and so does closing that window or leaving the room.

Who builds there can show, and can press **Others may show**. The lit screen in the room shows that
something is on. It is up to 1280 by 720 and about four pictures a second: good for a talk, a drawing or
a slow game, not for films, and it has no sound. The host could see what you show; nothing of it is kept.

#### For the seasons

**Seasons** in the furniture window has 34 pieces for spring, summer, autumn and winter. They
can be used all year. Lights, stockings and paper lanterns hang on a wall: put them down
right in front of it. The tree, lanterns, pumpkin and candles give light at night. You can sit
in the paddling pool.

![A room for each season](screenshot-seasons.png)

#### Swap shelves and picture frames

A **swap shelf** holds themes, cursors and icons. Anyone can leave one of theirs (**P**) and
take a copy of what is there (Enter); it goes in the same folder as your own. Then
`/wear` puts it on.

A **picture frame** goes on a wall. Whoever builds there hangs a PNG or JPEG from their
Pictures folder in it. Click it to see it large, or to save a copy.

You can also hand someone a theme or cursor file: `/wear` works for that too.

### Boards

![A board with things to do](screenshot-boards.png)

Four pieces of furniture (U) that people use together. Click one; it changes
for everybody who looks at it.

| Piece | What it is for |
|-------|----------------|
| To-do board | add things, tick them off |
| Poll | one vote each, which can be moved |
| Noticeboard | the newest on top |
| What's on | things with a day and time |

Type and press Enter to add a line. Delete takes one of yours away. Those who build in
the room can take away any, choose with F2 whether everyone may write, and give the
board a title: type it and press F3. What is on a board goes along when you move it.

Press Enter on something that is **on** to say you'll come. It goes into your own
calendar, which reminds you ten minutes before, also when you are not in Dialtone.
Press again and it is taken out. Everyone in the world is told when something on the
square begins; at somebody's home, those who said they would come.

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

Five pieces from the furniture list can be played. Click one, or press Space
beside it.

- **Checkers table.** Take a seat and wait for someone, or play the computer.
  Click a piece, then where it goes. If you can take a piece you must, and
  men that reach the far side become kings. Anyone else can watch. If you
  walk away the game stays set out, and whoever takes the seat plays on.
- **Chess table.** The full rules, against someone or the computer. The world
  calls check, mate and draws.
- **Card table.** Eights, for two to four; the computer can take any seat. Put
  down a card of the same suit or number, or an eight, which fits anything and
  names the next suit. Whoever is out of cards first wins. After 45 seconds
  without a move, the computer plays that turn for you.
- **Sketching easel.** For two to eight. One draws a word and the others guess it
  by typing; the sooner, the more points. Everyone draws twice.
- **Arcade cabinet.** Crosstalk: tones come down the line in two kinds, and
  you can only hear one at a time. Left and Right move, Space switches. It
  waits for you while you are in another window. Each world keeps the ten
  best scores, one for each person.

![chess](screenshot-chess.png)

The world referees all of them. It checks every move, never shows anyone a card
or a word they shouldn't see, and it plays your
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

### A letter each day

The owner finds a letter in their mail each morning if somebody came the day before or something went wrong: who
came and who for the first time, what was built and by whom, new homes and furniture, what helpers did and what
was reported, and trouble with the world itself, such as a backup that failed. Only the owner can read it.

`/daily` shows today so far, `/daily now` sends it, `/daily off` stops the letters and `/daily on` brings them back.

### Backups

A world makes a whole copy of itself once a day while it runs, and keeps the
last three, one a day for a week and one a week for four weeks. Unchanged files
are shared between them, so they take little space.
They are in `world.backups/` beside the world. **Put them on
another disk** with `--backups FOLDER`; on the same one they don't help when it
breaks. The owner can type `/backup` and `/backups`. To go back, on the server:

    sudo dialtone-world backups main
    sudo dialtone-world restore main latest

Every file is checked first, and what was there is set aside. A backup holds
the world's key, so keep it private.

What people keep in [storage](#storage) is left out: it is too much to copy every day. It stays
where it is when you go back. To have a copy, copy the folder `world.storage/`.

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

Those who may build there can edit; `/share` while standing on one lets everyone. Anyone can
read. `/pickup yes` erases one for good, by whoever placed it or the owner.

![document](screenshot-document.png)

### Inventory

The inventory opens on your home folder and can go anywhere on the disk.
World items come first; they are ordinary files in `~/Dialtone/Items`.

- **Enter** holds something up. For a file, others see its name only.
- **G** gives it to someone in the room. Files go through [storage](#storage), locked for them;
  without storage they go from you to them and wait for their `/accept`.
- **D** drops a copy of a file on the ground for anyone to take.
- **O** opens it with your usual program.

Nothing on your disk leaves it until you press G or D, or drag it somewhere. What you accept
goes to `~/Downloads`, never overwrites anything and is never opened for you.

An item is a certificate signed by the world that gave it, naming your key.
Any world can check it. Giving one away happens in the world that issued it:
that world cancels yours and signs a new one to the other person.

### Friends

Friends are saved by key, on your computer only, and marked with a star.
Nobody can see where you are unless you turn that on (S in the friends
list); then the world you are in may tell the friends on your list, and
nobody else.

**Contacts** in the Dial menu is that same list on the desktop, for all worlds at once: type to find someone,
Enter writes them a letter, Ctrl+N keeps a note about them that only you see, Del takes them off. **Add** takes a
key that someone gave you, so you can befriend people without meeting them in a world first; **Copy my key** is
yours to give. Mail, `/msg`, presents and the Friends shelf all use this one list.

### Mail

Leave a letter at any world you both visit. It is sealed so the world can't
read it, and is collected the next time they check that world.

## The desktop

![desktop](screenshot-desktop.png)

### Making it yours

![Four desktops in different themes](screenshot-looks.png)

Dial > Look & Settings, or right-click the desktop. Everything changes at once.

- **Themes:** 26, light and dark, 8 of them for a season. The arrow keys go through them.
- **Background:** scenes and patterns in the colours of your theme, six for a time of the
  year (press Seasons), or a PNG, JPEG
  or WebP picture of yours: filled, whole, stretched, centred or tiled. In Files, right-click
  a picture and choose "Use as background".
- **Colours:** change any colour of the theme you have. The first change makes a
  theme of your own, which you can name.
- **Cursor:** ten kinds, three sizes. "Add your own" takes a PNG with a clear
  background, a `.cur` file from Windows or a Linux cursor file. Moving ones work
  too: `.ani` files and Linux cursors that move. Then click its picture where it
  should point. Some programs bring a pointer of their own.
- **Windows:** title bars, which side the buttons are on, where the panel is, the
  clock and the date.

What is yours is in `Dialtone/Themes`, `Dialtone/Cursors` and `Dialtone/Icons` in your
home folder. To give someone a theme, send them its file; they put it in the
same place.

### Notepad and Paint

Both are in the Dial menu. **Notepad** edits plain text; F1 lists its keys. **Paint** has a
pencil, brush, spray, fill, shapes and text, undoes many steps, opens PNG and JPEG and
saves PNG in Pictures. "Background" puts the picture on your desktop.

For pictures of the screen it has three more: **Arrow** (W) points at something, **Blur** (U) makes what is in a box
unreadable, and **Crop** (C) keeps only what is in a box; Ctrl+Z brings the rest back. Ctrl+S saves over the picture.

### Widgets

![Widgets, Paint and a pet](screenshot-widgets.png)

In Look & Settings > Extras. Drag one by its title.

- **Sticky notes:** right-click the desktop > New sticky note. Each is a text file in
  `Dialtone/Notes`; one you take off moves to `Old` in there. The **bell** at its top makes it
  remind you: each click is a later time (10 and 30 minutes, 1, 3 and 8 hours, a day), and once more turns
  it off. When the time comes a notice pops up with the note's first line, and the note says "Reminder!"
  until you click it.
- **Weather** for a town you type. It asks [Open-Meteo](https://open-meteo.com), which then
  sees that town and your internet address. Until you type one, nothing is sent.
- **Music:** plays what is in your Music folder.
- **Friends** who are about in the worlds on your list, if they share where they are. It
  needs the world browser to be running.
- **A pet**, in a colour you choose. The wardrobe (Tab in a world) has it too.

### Finding things

The **Windows key** by itself opens a search. Type a part of a name: programs, settings, open windows, and the files and
folders of your home folder. Enter opens the first, the arrows go to another. Shift+Enter shows a file in its
folder. With nothing typed it lists what you opened from there lately.

### Pictures and music

Pictures and songs open in Dialtone's own windows. To have another program do that: Look & Settings > Apps.

**Pictures:** Left and Right go through the folder, the wheel goes nearer, dragging moves it. F fills the screen, S shows all one
after the other, R turns it, B makes it your background, E opens it in Paint, Del puts it in the Trash. It shows PNG, JPEG, WebP
and GIF, also those that move.

**Music** plays MP3, Ogg, FLAC, WAV and M4A, beginning with what is in your Music folder. Drop files or folders
on it for others. Right-click a song to put it on a playlist. Playlists are plain `.m3u` files in
`~/.config/dialtone/playlists`. Space plays and pauses, the arrows skip five seconds, with Ctrl they go to another song.

Close the window and the music plays on. The panel has buttons for back, play and on; the right button there brings the
window back. The play keys of a keyboard work too, also for other programs that play something.

### Easier to see

Look & Settings > Screen > Seeing.

- **Size of the words:** two sizes above the usual one.
- **Night light:** warmer colours, always or only in the evening, from and until when you say. It can't change the
  colours in a window for testing.
- **Magnifier:** goes with the pointer. Windows and `+` makes it larger, Windows and `-` smaller and then away.

### The keyboard

Look & Settings > Screen > Keyboard sets the layout of the keyboard, and a second one to switch to with Alt+Shift,
Windows+Space or Caps Lock. It changes at once, also in programs that are open, and is set again each time you log
in. "Leave alone" keeps what the computer has.

### The login screen

Dialtone has a login screen of its own, for computers that use **LightDM** to log in. It shows who can log in,
asks for the password, and lets you choose the desktop with F1. LightDM checks the password; the screen never keeps it.

`dtgreet --try` shows it in a window, to look at. To use it:

```
sudo dtgreet --on
```

and it is there from the next start. `sudo dtgreet --off` gives back the one you had. If your computer logs in
with something else (GDM, SDDM), `--on` says so and changes nothing.

If it should ever not come up: press Ctrl+Alt+F3, log in there, and type `sudo dtgreet --off`.

### Screensaver and lock

In Look & Settings > Screen: which one, and after how many minutes. "World" shows the
world you are in as it goes on; Petals, Fireflies, Leaves and Snow are for the seasons. **Ctrl+Alt+L** locks the screen once you have chosen a
passphrase there, and the screensaver can lock it as well.

The lock keeps out people who pass by. It doesn't protect your files from someone who can
restart the computer or reach another console of it. Forgotten it? Log in on a console
(Ctrl+Alt+F3) and delete `~/.config/dialtone/lock`.

### Sounds

In Look & Settings > Sounds: five themes, and which sounds you want. For your own, make a
folder in `Dialtone/Sounds` with files called `login`, `logout`, `notice`, `mail`, `open`,
`close` and `join`, as `.wav`, `.ogg`, `.flac` or `.mp3`. Those you leave out stay
silent.

### Sound, network and battery

They are beside the bell, as far as your computer has them.

- **Sound:** click for how loud it is, the microphone, and what it plays through. The wheel
  over it turns it up and down, the middle button mutes it. It works with PulseAudio,
  PipeWire and ALSA; choosing what it plays through needs the program `pactl`.
- **Network:** click for the Wi-Fi in reach. Two quick clicks join one. This is done by
  NetworkManager; without it you only see whether there is a connection. Wi-Fi that wants
  a name as well as a password, as in offices, has to be set up once with `nmtui`.
- **Battery:** how full, how long it lasts, and how bright the screen is. You are told at
  15% and at 5%.

- **Bluetooth:** click for what is near. First make the other thing ready to connect: on
  headphones and controllers one mostly holds a button until a light blinks. It comes
  back by itself after that. Sound needs PulseAudio or PipeWire with their Bluetooth part.

Tray icons of other programs come beside these. Click one, or use the right button for
its menu.

### Shutting down

Dial > Shut Down has Sleep, Restart and Shut down. A button that is grey isn't possible on
this computer, or not allowed to you. It needs systemd-logind or elogind. If you have a
passphrase, the screen is locked before the computer sleeps, also when you close the lid.
In a window for testing it isn't there, since it would shut down the real computer.

### Files

Click to select, with Ctrl for one more and Shift for all up to there. Double-click or
Enter opens. **The right button has all that can be done**, and so has Menu for the folder.

| Keys | |
|------|---|
| Ctrl+C / X / V | copy / cut / paste |
| F2, Ctrl+Shift+N | rename, new folder |
| Del, Shift+Del | to the Trash, delete for good |
| Ctrl+A / F / H / N | all / search / hidden files / another window |
| Backspace | the folder above |

**Drag** files to a folder, a place at the left, another window or another program. On the
same drive that moves them, to another it copies; Ctrl always copies, Shift always moves.

Nothing is ever written over without asking. When there is one of that name already, you
can replace it, keep both or leave it, for this one or for all that follow. A large copy
shows how far it is, and Stop leaves nothing half done.

**Zip and tar files:** right-click things and choose "Pack into a zip", or "Unpack here" on a zip or a tar file
(`.tar`, `.tar.gz`, `.tgz`, `.tar.xz`, `.tar.bz2`, `.tar.zst`). What comes out gets a folder of its own, and nothing
in one can write outside it. Zips with a password can't be opened here; tar files need the program `tar`, which
every Linux has.

**A look inside:** opening a zip or tar file shows what is in it, with sizes. Enter opens one file without
unpacking the rest, "This one out" puts one file or folder beside the archive, "Unpack all" does what "Unpack here"
does.

**The Trash** is at the left. Choose something in it and Restore puts it back where it was.
It is the same Trash that other Linux desktops use. A USB drive has one of its own, so
empty the Trash to get the room on it back.

**Search** looks in this folder and all below it, by name.

### Storage

![A file in the Public place](screenshot-storage.png)

You can keep files on the server of a world. **Storage** in the Dial menu opens it, and so do the
worlds under "Storage" at the left in Files.

**Where a file is says who sees it:**

| Place | Who can see and download it |
|-------|-----------------------------|
| **Private** | only you, and people you pick with "Share with..." |
| **Friends** | everyone in your friends list, as it is now |
| **Public** | everyone who comes to that world |
| **Shelves** | who opens that shelf in the world, see below |

Drag files and folders there from your computer, also right onto the names of the places, and from
one place to another. Taken back to Private, a file is only yours again. Others can only look and
download, never change it, and they keep what they have downloaded.

**Shared with me** has all that others share with you, the newest first and with who it is from. A
mark stands before what you haven't seen yet. In Public you find what everyone put there.

**To get files**, drag them to a folder, or choose Download in the menu (right button), which puts
them in Downloads. A double-click opens a copy to look at; to change it, download it and store it
again. There is no Trash: what you delete is gone.

A file can be up to 2 GB. If it breaks off, or you stop it, it shows how much came: put the same
file there again within a week, and only the rest goes.

**To give files to someone**, drop them on that person: in the world, in your friends list (F), or on
their name in the chat. `/send NAME FILE` does the same. They get a notice, now or when they come
back, and a click on it opens the files. You find what you gave in Private, under "Sent"; delete it
there to take it back. Where you have no storage, files go from hand to hand: the other has to be
there and type `/accept`.

**Shelves.** Put a "Shelf with files" from the furniture list in a room. Who builds in that room can
drop files on it, or open it and drag them in; everyone who can go in can open it and take copies,
for some hours also after leaving. So a home for friends only makes a shelf for friends only. Take
a file off, or the shelf away, and nobody gets it any more; it stays in your storage under
"Shelves". A **safe** opens your own storage, whoever's room it stands in.

**Who can read it.** Files are locked on your computer with a key of their own, and that is
locked with yours, and for those you share it with. The server's owner sees how many files you have,
how big they are, when they came and whom you share them with, but not their names or what is in
them. What is in Public or on a shelf is open to the owner as well. If you lose your Dialtone key,
nobody can open your files again: [back it up](#backup).

**If the world is yours**, you say who can have storage and how much. Admins and builders have it from
the start.

    /storage               how things are
    /storage all           everyone who comes may keep files
    /storage ranks         only ranks with "storage": /rank allow helper storage
    /storage off           nobody can add any more; what is there can still be fetched
    /storage each 2GB      for each person; at first 1 GB
    /storage total 50GB    for all together; at first 10 GB
    /storage who           who uses how much
    /storage clear NAME    delete all that someone keeps, asks first

One GB of the server's disk always stays free. You and those with `order` can take down what others
put in Public: right button, "Take down". It is still theirs, but only for them.

### Drives

When you plug in a USB drive or a card, a notice tells you; click it to open the drive. In
Files, drives are at the left under your folders. **Before you pull one out, click the sign
beside it** and wait until you are told that you can: what you copied may not all be
written yet. If something still uses it, close that first.

This needs UDisks (`udisks2`), which most systems have. Drives that ask for a passphrase
can't be opened from here yet.

### Programs: at login, and for your files

Look & Settings > Apps.

- **Open with:** which program is for web links, mail links, pictures, videos, music, PDF
  files and text. Click one to see what you have. It is kept in `~/.config/mimeapps.list`,
  so other programs and desktops go by it too.
- **Start at login:** tick what should start. "Add a program" adds one, for Dialtone only.
  Programs that set themselves to start, as chat programs do, are listed too. Turning one
  off counts for Dialtone and leaves other desktops as they are.

What the panel does already, such as other programs' network icons, is off to begin with.

### Pictures of the screen

**Print Screen** takes all of it, **Alt+Print Screen** the window you are in, and
**Shift+Print Screen** lets you draw round a part (Esc for nothing). They go to
`Pictures/Screenshots`, and can be pasted right away. Click the notice to open the picture in Paint, to crop it,
point at something with an arrow or blur a part.

### Videos

Videos open in Dialtone's own player, unless you choose another in Look & Settings > Apps. It needs `ffmpeg`,
which most systems have; without it the window says so.

Space pauses, Left and Right go 5 seconds back and on (with Shift, a minute), Up and Down or the wheel change the
sound, M silences it, F or a double click fills the screen, N and P go to the next and the one before of the
same folder.

It is a simple player: no subtitles, and a very large video can stutter on a slow machine. For those, a program
like mpv or VLC does more.

### PDFs and documents

PDFs open in Dialtone's own viewer, unless you choose another in Look & Settings > Apps. Its pages are drawn by `poppler`
(`pdftoppm`), or `mutool` if that is there instead.

Space and PgDn go on, the arrows and the wheel move, + and - change the size, Ctrl+F finds words, G goes to a
page, Ctrl+C copies the words of the page.

It also shows the words of `.docx` and `.odt` files, without their looks: no fonts, tables or pictures.

### Printing

**Ctrl+P** in the PDF viewer, the picture viewer and Notepad asks which printer and how many copies, and sends
the file there. Printing is done by CUPS, as on every Linux desktop: if it isn't installed or no printer is set
up yet, the window says what to do. Printers are added at `http://localhost:631`.

### Clock and sound recorder

**Clock** in the Dial menu has alarms, timers and a stopwatch. Alarms ring every day at their time, timers after
so many minutes, both with a notice and a sound, also when the window is closed; the computer has to be on and you
logged in.

**Sound Recorder** records the microphone: Space begins and ends. Recordings are WAV files in `Music/Recordings`;
Enter plays one.

### Videos of the screen

Dial > Screen Recorder, or **Windows+R** to begin and to end. It records the whole screen, one window or a part, without sound, with
what plays, or with the microphone. The red dot in the panel shows that it is on and stops it. Videos go to `Videos/Recordings`.

With `ffmpeg` installed they become MP4, which plays anywhere. Without it they are MKV files that are a lot larger; VLC and mpv
play them.

### When something goes wrong

If a program of Dialtone stops by a fault, a window shows what is known about it: which program and version, where in it, and your
system and screen. You can save or copy that and send it, for example at
[the project's issues](https://github.com/lostfile1/Dialtone/issues). Nothing is sent by itself. The last 20 are in
`~/.config/dialtone/problems`; search for "problem" to see the last one again.

### Terminal

| Keys | Do |
|------|----|
| Ctrl+Shift+T / W | a new tab / close it |
| Ctrl+Shift+Left / Right, or Alt+1 to 9 | go to another |
| Ctrl+Shift+C / V | copy / paste; the middle button pastes what was last marked |
| Ctrl+Shift+F | search what was written; Enter goes up, Shift+Enter down |
| Shift+Page Up / Down, or the wheel | scroll back |
| Ctrl and + / - | larger, smaller |

Two clicks mark a word, three a line. Ctrl+click opens a link. Files dropped on it are typed as their names.
Right-click for all of this. `dtterm -e PROGRAM` runs something in one, `dtterm --in FOLDER` begins there.

### Calculator and system monitor

The calculator takes whole sums: `3 * (4 + 1)`, `200 + 10%`, `sqrt 2`, `2^10`, `sin 30` (in degrees), `0xff`. It shows
what comes out while you type. Up brings back the one before; `ans` is the last answer.

The system monitor (Ctrl+Shift+Esc) lists what runs. Click a heading to sort, type to search. **End it** asks a program to
close, and **Force** stops one that doesn't answer; what it hadn't saved is lost.

### Copied lately

**Windows+V** shows the last 40 things you copied, texts and pictures. Enter or a click copies one again, so
you can paste it. Tab pins one: it stays when others make room. Type to search, Delete forgets one. Nothing of it
goes on the disk, and it is gone when you log out. What password programs mark as secret isn't kept, but not all of
them do that; **Remembering** turns it off.

### Several desktops

The numbers in the panel are desktops. Click one, or turn the wheel over them. A window can be on one or, from the menu
you get by right-clicking its title bar, on all. Settings > Windows says how many there are, and whether windows
fill a part of the screen when you drag them to an edge.

### Screens and sizes

Dialtone needs 800 by 600 points at least.

**Terminals**, in Look & Settings > Terminal, can look like the desktop, in one of ten looks, or in colours you
choose for the ground, the words and the cursor. Only the first follows the desktop's theme. What is open
changes at once. An xterm gets these colours too, unless you have set your own in `~/.Xresources`.

**Size of everything**, in Look & Settings > Screen > Seeing, makes it all two or three times as large, for
screens with very small points. Automatic goes by how close together they are. The
desktop changes at once; a program that is open keeps its size until you open it again.
Programs made with GTK or Qt are started at the same size, unless you have set
`GDK_SCALE` or `QT_SCALE_FACTOR` yourself. Others keep their own.

With several screens, the main one has the panel, the icons and the widgets. Your system
decides which that is; `xrandr --output NAME --primary` changes it. The size is the same on
all of them.

### In a window, for testing

`dialtone-window` opens the whole desktop in a window of the one you have. "Dialtone in a
Window" in its menu does the same. It needs Xephyr: `xserver-xephyr` on Debian and Ubuntu,
`xorg-server-xephyr` on Arch, `xorg-x11-server-Xephyr` on Fedora.

    dialtone-window                 as "tester"
    dialtone-window --as anna       as someone else, also beside the first
    dialtone-window --fresh         forget all about tester first, and be new here
    dialtone-window --mine          as yourself, with your own key and files
    dialtone-window --size 1024x768
    dialtone-window --fullscreen

A test person has a key, settings and a home folder of their own, in
`~/.local/share/dialtone-window`. Open two with different names to try letters, games and
locked doors by yourself. With `--mine`, what you change is changed for real; don't use it
while you are logged in to Dialtone as well.

Dial > Log Out ends it, and so does closing the window. Ctrl+Shift gives the window all the
keys, such as Alt+Tab, and pressing it again gives them back.

### Shortcuts to your other programs

Right-click the desktop, or Dial > Add a Shortcut (Ctrl+Alt+A). It lists
the applications installed on your computer; type to narrow the list, then
put one on the desktop or in the Dial menu. Anything else you type can be
used as a command. In Files, "Shortcut on desktop" in the right-click menu does the same for a file or
folder.

Double-click an icon to open it, drag to move it, right-click for the rest.
A program without an icon gets a tile with its first letter.

Shortcuts have the icon that the program brings. To change it, right-click the
shortcut and pick "Change name or icon"; for one in the Dial menu, right-click it
there. Take one of the 24 drawn ones, or any PNG, SVG, ICO, XPM or JPEG picture.
"Name & icon..." does the same while you add one. A `.desktop` file put on the
desktop from Files becomes a shortcut to its program.

### New versions

Once a day Dialtone asks GitHub whether a newer version is out, and tells you if
so. Nothing about you is sent. "Updates" in Settings turns it off.

### Updating

**Update...** in the Dial menu looks for a newer Dialtone and shows what is new. The notice about
a new version leads there too. Update fetches it from the Releases page, checks its
sum, and opens a window that asks for your password. Log out and in again to use it.

A server is updated by itself: see [its own guide](../server/README.md), or type `/update` in the
chat of your world.

### Notices

A pop-up, a sound and a count beside the clock tell you about private
messages, your name in chat, files offered to you, new mail, and friends who
turn up (if they share where they are). Nothing pops up for a chat you are
already looking at. Click a notice to go there; click the bell for recent
ones. Pop-ups and sounds can be turned off in Settings.

Other programs leave theirs here too, with buttons if they have any. An urgent one stays
until you click it. Nothing pops up over a film or a game in full screen unless it is
urgent; it is in the list afterwards.

**While you are out**, the worlds in your list are asked every few minutes for letters, files people gave
you, rings and lines at your home, events that begin, and your name in a channel. So their hosts can tell
that you are logged in. **Worlds** in Settings, General turns it off.

### Keys

| Shortcut | Does |
|----------|------|
| Alt+Tab | next window |
| Alt+F4 / F9 / F10 / F11 | close / minimise / maximise / full screen |
| Ctrl+Alt+T / W / F / M | terminal / world browser / files / mail |
| Ctrl+Alt+Left / Right | the desktop before / after; with Shift, take the window along |
| Ctrl+Alt+1 to 9 | that desktop |
| Windows+Left / Right | the window fills half; then Up or Down for a quarter |
| Windows+Up / Down | fills the screen / as it was, then out of the way |
| Alt+Space | what can be done with the window |
| Windows | search |
| Windows+V | copied lately |
| Windows+R | record the screen, or stop |
| Windows and + / - | magnifier, larger / smaller |
| Ctrl+P | print, in the PDF viewer, the picture viewer and Notepad |
| Ctrl+Shift+Esc | system monitor |
| Ctrl+Alt+A / D | add a shortcut / show the desktop |
| Ctrl+Alt+L | lock the screen |
| Print Screen | a picture of the screen; with Alt the window, with Shift a part |
| Sound, brightness and play keys | as they say |

## Backup

Settings > Back up locks your key, items, friends, worlds and letters with a
passphrase into `~/Dialtone/backup.txt`. Copy it somewhere else. Restore
reads it from the same place and keeps the key it replaces. In a terminal:
`dtworld --backup FILE`, `dtworld --restore FILE`.

Everything else about you is in `~/.config/dialtone/`.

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
- Notices while you are out come within about three minutes, not at once.
- What a phone says can be read, and that phone imitated, by others on its way, unless the page is behind
  HTTPS. A linked phone can talk as you, and nothing else.
- A world has up to 20 channels, 60 areas, 100 phones and 20 screens in use at once, and a room 400 connections.
- A world remembers up to a million changed tiles of its endless land, and holds 500
  homes (`dialtoned --homes`) of 32 rooms (`--rooms`).
- A swap shelf holds 30 things. A picture for a frame is made to fit in
  800 pixels and 400 KB, cursors are up to 250 KB, icons 100 KB; a world holds 3,000 of them.
- The host can read home pages, and what is on shelves and in frames.
- You can have 24 plants growing in a world. A page is up to 6,000 letters and 200 lines.
- Someone with a version before 0.5 can visit, but doesn't see pets, plants, shelves,
  frames or pages.
- Someone with 0.1 can visit, but sees only the first map, without the boards.
- A board holds 100 lines, a poll 12 answers and a guestbook 100 lines, 10 from one
  person. Whoever runs the world can read them all.
- A room holds 400 pieces of furniture. Furniture can be mirrored but not
  turned to face away.
- Games on a table are forgotten when the world restarts; arcade scores are kept.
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
- Storage: files up to 2 GB, 5,000 files and folders for each person, each shared with up to
  100 people. With more friends than that, Friends is for the first 100. A friend who is taken off
  the list while a world can't be reached loses access once your Dialtone reaches it again. Hidden files and links are not stored. The host can't read or alter a file unnoticed,
  but could remove one. Both the server and the desktop need 0.15 or later.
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
- A world's version and yours needn't match, from 0.1.0 on. What the older side
  doesn't know is left out.
