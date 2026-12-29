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

impl State {
    pub fn make_demo(&mut self) {
        self.world.homes = true;
        for (name, about, like, walls, roof) in HOMES {
            self.sample_home(name, about, like, walls, roof);
        }
        self.write_on(MAIN, "noticeboard", pins::Board::with("Welcome", &["Newest on top. Anyone can put something up here.", "Type /home to make a home of your own in this village.", "This is a world for trying things out. The sample homes have no one in them."]));
        self.write_on("arcade", "poll", pins::Board::with("Which game should we play next?", &["Chess", "Checkers", "Cards", "The arcade"]));
        self.write_on("office", "todo", pins::Board::with("To do", &["Click a line to tick it off", "Type to add another"]));
        self.write_on("office", "noticeboard", pins::Board::with("Good to know", &["The cabinet keeps a folder in step with everyone who shares it. The calendar does the same with dates."]));
        let (x, y) = self.world.rooms[MAIN].spawn_point();
        let look = |skin, hair, shirt| Look { skin, hair, shirt, ..Look::default() }.clamped();
        self.world.folk.push(folk::Bot::host("Pip", MAIN, (x + 2, y - 2), look(1, 3, 2), "Hello {name}, welcome to {world}! I'm a bot. Say help and I'll tell you what there is.", &[
            ("help what", "H lists the homes, N is the map, and /home makes you a home. Ask me about homes, games, friends or music."),
            ("home homes house", "Type /home, choose a name and how it starts, and a house appears in the village with a path to this square."),
            ("game games play", "Chess and checkers stand on the square. The arcade is one of the homes: press H."),
            ("friend friends", "Click a person to write to them or befriend them. /invite copies this world's address for someone who isn't here."),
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
