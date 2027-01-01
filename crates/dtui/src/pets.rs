//! Animals that keep one company, in worlds and on the desktop.

/// '#' edge, 'o' the coat, 'd' its shade, 'w' white, 'e' eye, 'p' pink,
/// 'y' yellow. They look to the left; two steps, then asleep.
type Frame = [&'static str; 12];
pub const PETS: [(&str, [Frame; 3]); 8] = [
    ("Cat", [
        ["                ", " ##  ##         ", " #o##o#      ## ", " #oooo#     #o# ", "#eoeoo#     #o# ", "#owpoo#######o# ", " #wwooooooooo#  ", "  ##oooooodoo#  ", "   #oooooooood# ", "   #o##ooo##oo# ", "   #o# #o# #o#  ", "   ##  ##  ##   "],
        ["                ", " ##  ##       ##", " #o##o#      #o#", " #oooo#      #o#", "#eoeoo#     #o# ", "#owpoo#######o# ", " #wwooooooooo#  ", "  ##oooooodoo#  ", "   #oooooooood# ", "   #oo##oo##oo# ", "    #o# #o# #o# ", "    ##  ##  ##  "],
        ["                ", "                ", "                ", "                ", "                ", "    ######      ", "  ##oooooo##    ", " ##oo##oooooo#  ", " #o##o#oodooo#  ", "#dooood#oooood# ", "#owwoo#ooo#ooo# ", " ############## "],
    ]),
    ("Dog", [
        ["                ", "   ####         ", "  #oooo##     # ", " #oeoodd#    #o#", "##oooodd#    #o#", "#ooooood######o#", " ##wwo#dooooooo#", "   ##wwoooooooo#", "    #wooooooodo#", "    #oo###ooo#o#", "    #o# #o# #o# ", "    ##  ##  ##  "],
        ["                ", "   ####        #", "  #oooo##     #o", " #oeoodd#    #o#", "##oooodd#    #o#", "#ooooood######o#", " ##wwo#dooooooo#", "   ##wwoooooooo#", "    #wooooooodo#", "    #ooo##ooo#o#", "     #o# #o##o# ", "     ##  ## ##  "],
        ["                ", "                ", "                ", "                ", "                ", "       #####    ", "   ####ooooo##  ", "  #ooodoooooo#  ", " #o##oddoooooo# ", "#ooooodd#ooooo##", " #wwwo##wwooooo#", "  ############# "],
    ]),
    ("Bird", [
        ["                ", "     ####       ", "    #oooo#      ", "   #oeooo#      ", " yy#ooooo#      ", "  y#wooooo#  ## ", "    #woooooo#o# ", "    #wwoddddo#  ", "     #wwoddo#   ", "      #####     ", "      y  y      ", "     yy yy      "],
        ["     ####       ", "    #oooo#      ", "   #oeooo#      ", " yy#ooooo#      ", "  y#woooo#   ## ", "    #wooddd#oo# ", "    #wwodddoo#  ", "    #wwoooo##   ", "     ######     ", "      y  y      ", "     yy  y      ", "        yy      "],
        ["                ", "                ", "                ", "                ", "      #####     ", "    ##ooooo#    ", "   #oooooooo#   ", "  y#o##ooodd##  ", "  y#oooooddoo#  ", "   #wwooddoo#   ", "    #wwwwoo#    ", "     ######     "],
    ]),
    ("Frog", [
        ["                ", "                ", "                ", "   ###          ", "  #weo##        ", "  #eeooo##      ", " #ooooooooo##   ", "#oooooooooooo#  ", "#wwwwoooodoooo# ", " #wwwwoo#dooooo#", "  #o##ooo#oooo# ", " ###  ######### "],
        ["                ", "    ###         ", "   #weo##       ", "   #eeooo##     ", "  #ooooooooo#   ", " #oooooooooooo# ", " #wwwwoooodooo##", "  #wwwwoo#d##oo#", "   #o###oo##oo##", "  ##   #oo##o#  ", "        ###  ## ", "                "],
        ["                ", "                ", "                ", "                ", "                ", "   ###          ", "  #ooo####      ", "  #ddoooooo##   ", " #ooooooooooo## ", " #wwwwoooodooo# ", "  #wwwwoo#oooo# ", "  ############# "],
    ]),
    ("Rabbit", [
        ["  ##  #         ", " #po##o#        ", " #po##o#        ", "  #oo#oo#       ", "  #ooooo#       ", " #oeoooo####    ", " #pooooooooo##  ", "  #wwooooooooo# ", "   ##ooooodooww#", "    #oo##oddow# ", "    #o# #ooo#   ", "   ##  ####     "],
        ["    ##  #       ", "   #po##o#      ", "   #poo#o#      ", "   #ooooo#      ", "  #oeoooo####   ", "  #pooooooooo## ", "   #wwoooooooww#", "    ##ooooodow# ", "    #o##ooodo#  ", "   #o#   ##oo#  ", "   ##      #o#  ", "            ##  "],
        ["                ", "                ", "                ", "                ", "       #####    ", "   ####ooooo##  ", "  #pppooooooo#  ", " #oo###oooooo## ", " #o##oooooooww# ", "#pooooooodooww# ", " #wwwoooooooo#  ", "  ############  "],
    ]),
    ("Turtle", [
        ["                ", "                ", "                ", "      ######    ", "    ##dodood##  ", "    #odoodoodo# ", " ###doodoodood# ", "#wew#oddoodood# ", "#www############", " ##wwwwwwwwwww# ", "   #w##   #w#   ", "   ###    ###   "],
        ["                ", "                ", "                ", "      ######    ", "    ##dodood##  ", "    #odoodoodo# ", " ## #doodood##  ", "#we##oddoodood# ", "#www############", " ###wwwwwwwwww# ", "    #w#  #w##   ", "    ###  ###    "],
        ["                ", "                ", "                ", "                ", "                ", "      ######    ", "    ##dodood##  ", "   #doodoodoo#  ", "   #odoodoodo## ", "  #doddoodoodd# ", "  ############# ", "   ##########   "],
    ]),
    ("Ghost", [
        ["     ######     ", "    #wwwwww#    ", "   #wwwwwwww#   ", "   #weewwwww#   ", "  #wweewwewww#  ", "  #wwwwwwwwww#  ", "  #wwwwwwwwwo#  ", "  #wwwwwwwwwo#  ", " #wwwwwwwwwoo#  ", " #wwwwwwwwwo#   ", "  #w##ww##o#    ", "   #  ##  #     "],
        ["                ", "     ######     ", "    #wwwwww#    ", "   #wwwwwwww#   ", "   #weewwwww#   ", "  #wweewwewww#  ", "  #wwwwwwwwww#  ", "  #wwwwwwwwwo#  ", "  #wwwwwwwwwoo# ", "   #wwwwwwwwo#  ", "    #w##ww##o#  ", "     #  ##  #   "],
        ["                ", "                ", "                ", "     ######     ", "   ##wwwwww##   ", "  #wwwwwwwwww#  ", "  #w###w###ww#  ", " #wwwwwwwwwwwo# ", " #wwwwwwwwwwwo# ", " #wwwwwwwwwwoo# ", "  #w##ww##ww##  ", "   #  ##  ##    "],
    ]),
    ("Robot", [
        ["      y         ", "      #         ", "   #######      ", "   #ooooo#      ", "   #eoeoo#      ", "   #ooooo####   ", "   ###oooooood# ", "    #ooyooooood#", "    #oooooooood#", "    ########### ", "    #d# #d# #d# ", "    ### ### ### "],
        ["     y          ", "      #         ", "   #######      ", "   #ooooo#      ", "   #eoeoo#      ", "   #ooooo####   ", "   ###oooooood# ", "    #ooyooooood#", "    #oooooooood#", "    ########### ", "     #d# #d##d# ", "     ### ###### "],
        ["                ", "                ", "                ", "      #         ", "   #######      ", "   #ooooo#      ", "   ###o##o####  ", "   #ooooooooood#", "   ##oodoooooo# ", "    #oooooooood#", "    ########### ", "    ##########  "],
    ]),
];
/// (what it is called, the coat, its shade)
pub const COATS: [(&str, u32, u32); 8] = [("orange", 0xe89040, 0xb86420), ("grey", 0x9a9aa4, 0x6c6c78), ("black", 0x46424e, 0x2c2834), ("white", 0xf4efe4, 0xccc4b4), ("brown", 0x9a6438, 0x6c4224), ("green", 0x68b050, 0x3e8038), ("blue", 0x60a0d8, 0x3a70a8), ("pink", 0xf0a0b8, 0xc86c8c)];

/// Points of one, 16 by 12, with how solid each is in the top byte.
/// `step` is 0 or 1 to walk, 2 to sleep.
pub fn pet(kind: usize, coat: usize, step: usize, right: bool) -> [u32; 16 * 12] {
    let (_, o, d) = COATS[coat % COATS.len()];
    pet_in(kind, (o, d), step, right)
}
/// Coats that are not for every day: golden, ghost, neon and midnight.
pub const SHINES: [(u32, u32); 4] = [(0xf2c230, 0xc08a14), (0xe8f0f8, 0xb4c4dc), (0x40f0d0, 0xe040c0), (0x2a3268, 0x141838)];
/// The same in any two colours.
pub fn pet_in(kind: usize, (o, d): (u32, u32), step: usize, right: bool) -> [u32; 16 * 12] {
    let mut out = [0; 192];
    let f = &PETS[kind % PETS.len()].1[step.min(2)];
    for (y, r) in f.iter().enumerate() {
        for (x, c) in r.bytes().enumerate() {
            let c = match c {
                b'#' => 0x1c1a18,
                b'o' => o,
                b'd' => d,
                b'w' => 0xfdf8ee,
                b'e' => 0x101010,
                b'p' => 0xf08aa0,
                b'y' => 0xf2b830,
                _ => continue,
            };
            out[y * 16 + if right { 15 - x } else { x }] = 0xff00_0000 | c;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn whole() {
        for (n, frames) in super::PETS {
            for (i, f) in frames.iter().enumerate() {
                for (y, r) in f.iter().enumerate() {
                    assert_eq!(r.len(), 16, "{n} {i}, row {y}: {r}");
                }
            }
        }
        assert_eq!(super::pet(0, 0, 0, false)[16 + 1], super::pet(0, 0, 0, true)[16 + 14]);
    }
}
