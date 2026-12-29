//! A world that shows a newcomer what there is: `--demo`, for a new one.
//! Everything in it says that it is there to be looked at, and nothing in it
//! pretends to be a person.

use super::*;

const HOMES: [(&str, &str, u8, u8, u8); 6] = [
    ("living-room", "How a home starts, unless you choose another", 0, 0, 0),
    ("shop", "A home can start as a shop", 2, 1, 1),
    ("library", "Shelves, quiet corners and a noticeboard", 3, 2, 2),
    ("arcade", "Play against the machine, or each other", 4, 3, 3),
    ("office", "To-do list, calendar, poll and shared folders", 5, 4, 4),
    ("studio", "Easels, music and a workbench", 6, 5, 5),
];

/// themes for the shelf in the shop: desk, title, stripes, accent, alerts,
/// windows, pages, text
const LOOKS: [(&str, [u32; 8]); 2] = [
    ("Lagoon.theme", [0x0e5e6e, 0x12305c, 0x2ec4b6, 0xffd166, 0xe5486b, 0xc4d4d2, 0xf6fbf8, 0x0a1c24]),
    ("Late show.theme", [0x1a1020, 0x7a1f3c, 0xd0507a, 0xffc857, 0xff7096, 0x3c2c40, 0x221828, 0xf6e8ee]),
];

fn page_for(name: &str, about: &str) -> String {
    let (style, more) = match name {
        "shop" => ("rose", "* The swap shelf has two themes on it. Take one: it is free\n* Leave one of your own for the next visitor"),
        "library" => ("paper", "* Bring something to read\n* The noticeboard is for tips"),
        "arcade" => ("night", ":game star disk:\n\n* Snake, blocks and pong at the cabinets\n* Chess, checkers and cards at the tables"),
        "office" => ("terminal", "* The to-do list is for everyone here\n* So are the calendar and the cabinet"),
        "studio" => ("stars", "* Two easels to draw at together\n* A picture of your own can go in the frame on the wall"),
        _ => ("clouds", "* A rug, a chair and a lamp\n* The rest is up to you"),
    };
    let next = HOMES[(HOMES.iter().position(|h| h.0 == name).unwrap_or(0) + 1) % HOMES.len()].0;
    format!("!style {style}\n# {}\n> {about}\n---\n{more}\n\n## Under the bonnet\nThis page is a sample. Yours is a text file that you write in Notepad: make a home, press F4 on it in the list of homes, and choose Write it.\n\n-> {next} Next: the {next}\n", name.replace('-', " "))
}

impl State {
    pub fn make_demo(&mut self) {
        self.world.homes = true;
        for (name, about, like, walls, roof) in HOMES {
            self.sample_home(name, about, like, walls, roof);
            self.sample_page(name, &page_for(name, about));
        }
        for (name, c) in LOOKS {
            let parts = ["desk", "title", "title2", "accent", "hot", "face", "paper", "ink"];
            let text: String = parts.iter().zip(c).map(|(p, c)| format!("{p}=#{c:06x}\n")).collect();
            self.stock("shop", "swapshelf", proto::shelf::Kind::Theme, name, text.as_bytes(), &[c[0], c[1], c[2], c[3], c[5], c[6]]);
        }
        self.stock("studio", "frame", proto::shelf::Kind::Picture, "evening.png", include_bytes!("evening.png"), &[]);
        self.write_on(MAIN, "noticeboard", pins::Board::with("Welcome", &["Newest on top. Anyone can put something up here.", "Type /home to make a home of your own in this village.", "This is a world for trying things out. The sample homes have no one in them."]));
        self.write_on("arcade", "poll", pins::Board::with("Which game should we play next?", &["Chess", "Checkers", "Cards", "The arcade"]));
        self.write_on("office", "todo", pins::Board::with("To do", &["Click a line to tick it off", "Type to add another"]));
        self.write_on("office", "noticeboard", pins::Board::with("Good to know", &["The cabinet keeps a folder in step with everyone who shares it. The calendar does the same with dates."]));
        let (x, y) = self.world.rooms[MAIN].spawn_point();
        let look = |skin, hair, shirt| Look { skin, hair, shirt, ..Look::default() }.clamped();
        self.world.folk.push(folk::Bot::host("Pip", MAIN, (x + 2, y - 2), look(1, 3, 2), "Hello {name}, welcome to {world}! I'm a bot. Say help and I'll tell you what there is.", &[
            ("help what", "H lists the homes, N is the map, and /home makes you a home. Ask me about homes, pages, fishing, themes, games, friends or music."),
            ("home homes house", "Type /home, choose a name and how it starts, and a house appears in the village with a path to this square."),
            ("game games play", "Chess and checkers stand on the square. The arcade is one of the homes: press H."),
            ("friend friends", "Click a person to write to them or befriend them. /invite copies this world's address for someone who isn't here."),
            ("fish fishing dig digging seed seeds plant plants garden", "Space beside water casts a line, and a cross in the ground is worth digging at. Seeds from there grow where you plant them, in real time. C is your book of finds."),
            ("season seasons winter summer spring autumn holiday snow", "Press U in a room you may build in: Seasons has pieces for all four. Look & Settings has themes and backgrounds to go with them."),
            ("page pages", "Every home can have a page. Press H, choose a home, and F4 reads it."),
            ("theme themes swap picture frame shelf", "The shop has a swap shelf: take a look for your desktop, or leave one. The studio has a picture in a frame."),
            ("music song", "Click the jukebox by the fire, south-east of here."),
            ("leave exit", "Esc twice takes you back to your list of worlds. The phone boxes lead to others."),
        ]));
        self.save();
    }
    fn write_on(&mut self, room: &str, kind: &str, b: pins::Board) {
        if let Some(r) = self.world.rooms.get_mut(room) {
            if let Some(f) = r.furniture.iter().find(|f| f.kind == kind) {
                r.pins.insert(f.id, b);
            }
        }
    }
}
