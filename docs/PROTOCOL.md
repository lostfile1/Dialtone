# How Dialtone talks

TCP, one message per line; see [`crates/proto/src/lib.rs`](../crates/proto/src/lib.rs).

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

## Versions

`Login` and `Welcome` carry a number, `ver`, for what each side speaks (`PROTO`
in the code; 0.1.0 sent none and counts as 1). The rules that keep old and new
together:

- A new field has a default, so messages without it still make sense.
- A message somebody doesn't know is skipped, and the line stays good. 0.1.0
  hangs up instead, so check `ver` before sending it something new.
- 3 added the sky, bots, chess, cards and sketching.
- 4 added homes and land without end.
- 5 added boards, guestbooks and doorbells.
- 6 added pets, fishing, digging and growing, swap shelves, picture frames and home pages.
- 7 to 10 added undo and ranks, chat only, building many tiles at once, and storage.
- 11 added pieces that react, channels, big screens and areas, and 12 clubs.
- 13 added emotes, marks in channels, coins and shops, and pictures on pages.
- 14 added trading, things to wear and ride, contests, and the best of a world.
- 15 added cooking, a museum, tools, auctions, presents and badges.
- `Sky` has a `season` since 0.21 (no new version for it: a program that doesn't know it leaves it out).
- 16 takes steps as they come: a program need not wait for the answer to one `Move` before it sends the next, and
  shows its own steps at once. A world allows a handful of steps together, but no more of them over time.
- A saved world has a `format`. A server refuses to open one newer than it
  knows, rather than lose part of it.

## Land and homes

The main room still arrives as a map of its own. `Land` says that there is no end to
it. `Chunk` then brings squares of 32 by 32 tiles as someone walks, two in every
direction. The land is computed from a seed (`land.rs`), which stays on the server.
Its rules may never change for a `kind` that worlds were made with, so tests hold
checksums of it.

`Homes` asks for the directory and `HomeSet` makes or changes a home. `Visit { place }`
goes to `home` or `home/room`, or with an empty place to the start. `Houses` and
`HouseLit` say what stands on the map, and `Far { step }` brings the land as seen from
above. See [`homes.rs`](../crates/proto/src/homes.rs).

## Boards and doors

`Pin { piece, act }` does something with a board in this room; after `Look` its `View`
comes each time it changes, until `Leave`. `Door { home, ask }` looks at a home from
outside, signs its book, rings, or answers a ring. The owner gets `Ring`, or `Missed` when
they next arrive. `Soon` says that something begins. See
[`pins.rs`](../crates/proto/src/pins.rs).

## Finds, shelves and pages

`Field { act }` fishes, digs, plants and waters. The server decides what is caught and how
far a plant is, from the time it was planted; `Field { news }` brings what is near.
See [`field.rs`](../crates/proto/src/field.rs).

`Shelf { piece, act }` looks at a swap shelf or a frame, and puts there or takes. What is
taken comes as `ShelfThing`, checked against its SHA-256. `Hung` says which pictures hang in
a room, by hash; clients keep them and ask only for those they lack. The server checks
size and the first bytes, and clients read each file as untrusted. See
[`shelf.rs`](../crates/proto/src/shelf.rs).

`Page { home, act }` reads or writes the page of a home. It is plain text with a few marks,
and holds no scripts or links outside the world. `Photo` adds a picture, which the page names as `!photo N`; `View`
has its SHA-256, and `Get` brings it as `ShelfThing`. See
[`page.rs`](../crates/proto/src/page.rs).

## Reaching a world behind a router

An address `KEY@HOST:PORT` is the world with that key, reached through the world
at `HOST:PORT`.

1. The hidden world dials the one in between, sends `Post` signed with its own
   key, and keeps the line open. `Posted` says that calls will be passed on.
2. A visitor sends `Through { key }` in the clear, then `Hello` as always.
3. The one in between sends `Call` with a one-time ticket to the hidden world,
   which connects again and sends `Pick` with that ticket. The two connections
   are joined, and only bytes are carried from there.
4. Visitor and hidden world shake hands with each other as in steps 1 to 3 at
   the top, with their own keys, so nobody in between can take part.

`Call` also carries a made-up address, the same each time for the same place, so
that a ban works without telling anyone's real address.

## Storage

Files that people keep on a server travel on a connection of their own: `Login` with `quiet` and
`sync`, then `Store { ask }`, answered with `Store { reply }` (see `crates/proto/src/store.rs`).

- Every file has a random key. It is cut into parts of 256 KB, each sealed with ChaCha20-Poly1305;
  the nonce holds the part's number and whether it is the last, so parts can't be moved, left
  out or added.
- What describes a file (its name, size, time and key) is sealed for whom it is for, with the same
  sealing as letters: for the owner, and once for everyone it is shared with. For everyone in the
  world, and for a shelf, it is given openly.
- Where a file is, is in its name, which only its owner can read: `@friends/`, `@public/` and
  `@shelf-ID/` are places, all else is private. The owner's program turns that into who may have it,
  so a server can't move a file from one to the other.
- `Files { piece }` opens a shelf in the world. The server lets that person read what is on it for
  four hours, and add to it if they may build there.
- Parts go as they are, not as text: four bytes of length, then the part sealed by the session.
  After `Go { at }` the client sends from there on, and after `Here { bytes }` the server.
- The server checks who may have a file each time it is asked for. That it is locked as well means
  that a mistake there, or a stolen disk, gives away nothing.

## Emotes

`Emote { what }` waves, dances, sits: 1 more than the place in `EMOTES`, or 0 to stop. All in the room get it. Those that last are
also in `Player.pose` for whoever comes later, and end with the next `Move`.

## Coins and shops

`Shop { ask }` asks how much one has, what is for sale, buys, pays, sells a find, and sets the price of a piece one made. The server
keeps every purse. A piece with a price can only be placed by its maker and those who bought it. See
[`shop.rs`](../crates/proto/src/shop.rs).

The daily letter is ordinary `Mail`, sealed by the world's key for its owner.

`Shop { ask: Top }` asks who is best; `Wear` in its news says what hats, outfits, pet coats, the bike and the boat
cost here and which of them one has ([`wear.rs`](../crates/proto/src/wear.rs)). `Look` has `fancy`, `outfit` and
`shine` for them, which a world sets to 0 for whoever hasn't bought them there.

## Cooking, the museum, auctions, presents and badges

`Field { act: Cook }` makes a meal of finds at a stove; meals are things after the seeds
([`cook.rs`](../crates/proto/src/cook.rs)), and items of kind 15 when taken. In `Shop`: `Museum` and `Donate`;
`Auctions`, `Auction` and `Bid`, where the world holds the item and the highest bid; `Gift` and `Open`, where it holds
what is wrapped until it is opened; and `Badges`. `Player.badges` counts someone's badges, and `Badges { id, n }`
says when that changes. None of it is sent to a program older than 15.

## Trading

`Trade { ask }`: `With` asks someone or says yes to them, `Put` says what one offers, `Agree` carries the count of
the table it agrees to, and `Leave` ends it. The server answers with the whole `Table` after every change, and moves
everything at once when both agreed to the same count. See [`trade.rs`](../crates/proto/src/trade.rs).

## Riding and contests

`Ride { on }` gets on the bike or off it; `Player.ride` says so to those who come later. Someone with a boat may
step onto water. `Contest { now }` tells everyone what contest is on, with the time left and the best so far, or that
there is none ([`contest.rs`](../crates/proto/src/contest.rs)).

## Pieces that react

`Wires` asks what is connected, `Link` connects two pieces or parts them, `How` sets one's behaviour and
`Pull` works a lever or button. The server works out what is on, and tells all in the room with `Lit`, and
`Rang` for a sounder. A gate is solid unless it is in `Lit`.

## Channels

`Channels` lists those someone can see, with the number of the last line in each. `Read` brings the lines
(`Heard`), `Say` adds one (`Word`), and `Unsay` takes one back (`Unsaid`). Lines are numbered through the
whole world, so a client only has to remember the last number it has shown.

`Mark` puts one of `MARKS` under a line, or takes it away if it was there; `Marked` has all marks of a line as they are now.

After a quiet login, `News` tells what waits for someone, without using it up.

## Clubs

`Clubs` asks for the clubs of a world, and from then on the server sends the list anew when it changes. Each
card says what the one who asks is in it; who is in a club is only told to its members. What is done to one goes
as `Chat` with `/club`. A club's channel has the club's name and is only listed for members. Its shelf is one that the server
opens for members without `Files`, and its home lets them in and build.

## Phones

A connection that begins with `GET`, `HEAD` or `POST` is answered as HTTP, if the owner has turned that on.
`/` is the page. It makes a secret and keeps it in the browser. `POST /listen` with that secret and a name
answers with one JSON message to a line, for as long as it stays open; `POST /say` hands in a `Chat`,
`Say`, `Read` or `Unsay`. The server knows a phone by a hash of its secret, and `POST /link` with a code
from `/phone` ties that to somebody's key.

## Big screens

`Screen` gives someone in the room a pass. With it, a second connection (a login for folders) sends `Cast`
questions: `Show` hands in the tiles of 160 by 90 that have changed, as PNG or JPEG, and `Watch` asks for
all that is newer than what one has. The answer is held back until there is something, for three seconds at
most. The server keeps only the newest of each tile, in memory. A pass is good while its owner is in that room.

## Who is a bot

`Login` has `bot: true` for a program, and every `Player` has `bot`: 0 for a
person, 1 for a program somebody runs, 2 for one that lives in the world. The
world adds "(bot)" to the name, and clients do so themselves. A program that
leaves `bot` out breaks the rules of the place; `dtbot` always says it.

## Games

At a chess table, card table or easel all goes through `Club { ask }` and
`Club { piece, view }`; see [`club.rs`](../crates/proto/src/club.rs). A `view` is
made for each person, so a client never has cards or words that it should hide.
