//! Small pictures of our own, sixteen points each way, in the colours of
//! the theme.

use crate::{Theme, Ui};
use x11rb::protocol::xproto::*;
use x11rb::wrapper::ConnectionExt as _;

/// '#' edge, 'w' white, 'g' grey, 's' shade, 't' title, 'T' stripes,
/// 'a' accent, 'h' alert, 'b' blue, 'r' red, 'n' brown, 'e' green, 'k' skin
pub const ICONS: [(&str, [&str; 16]); 34] = [
    ("picture", ["                ", "################", "#nnnnnnnnnnnnnn#", "#n############n#", "#n#bbbbbbbbbb#n#", "#n#bbbbbbbaab#n#", "#n#bbbbbbbaab#n#", "#n#bbb#bbbbbb#n#", "#n#bb#e#bb#bb#n#", "#n#b#eee##e#b#n#", "#n##eeeeeeee##n#", "#n#eeeeeeeeee#n#", "#n############n#", "#nnnnnnnnnnnnnn#", "################", "                "]),
    ("lens", ["                ", "    ######      ", "   #bbbbbb#     ", "  #bwwbbbbb#    ", " #bwwbbbbbbb#   ", " #bwbbbbbbbb#   ", " #bbbbbbbbbb#   ", " #bbbbbbbbbb#   ", " #bbbbbbbbbb#   ", "  #bbbbbbbb##   ", "   #bbbbbb#nn#  ", "    ######nnnn# ", "         #nnnnn#", "          #nnnn#", "           ###  ", "                "]),
    ("record", ["                ", "     ######     ", "   ##gggggg##   ", "  #gggggggggg#  ", " #ggg######ggg# ", " #gg#hhhhhh#gg# ", "#gg#hwwhhhhh#gg#", "#gg#hwhhhhhh#gg#", "#gg#hhhhhhhh#gg#", "#gg#hhhhhhhh#gg#", " #gg#hhhhhh#gg# ", " #ggg######ggg# ", "  #gggggggggg#  ", "   ##gggggg##   ", "     ######     ", "                "]),
    ("globe", ["     ######     ", "   ##bbeebb##   ", "  #bbeeeebbbb#  ", " #bbeeeeebbbbe# ", " #beeeeebbbbee# ", "#bbeeeebbbbbeee#", "#bbbeeebbbbeeee#", "#bbbbeebbbbeeee#", "#bbbbbbbbbbbeee#", "#bbbbbeebbbbbee#", "#bbbbeeeebbbbbb#", " #bbbeeeeebbbb# ", " #bbbbeeeebbbb# ", "  #bbbeeebbbb#  ", "   ##bbebbb##   ", "     ######     "]),
    ("mail", ["                ", "                ", "################", "#ww##########ww#", "#wwww######wwww#", "#w#wwww##wwww#w#", "#ww#wwwwwwww#ww#", "#www##wwww##www#", "#wwwww####wwwww#", "#wwwwwwwwwwwwww#", "#wwwwwwwwwwhhww#", "#wwwwwwwwwwhhww#", "#wwwwwwwwwwwwww#", "################", "                ", "                "]),
    ("calendar", ["                ", "  ##   ##   ##  ", " ############## ", " #hhhhhhhhhhhh# ", " #hhhhhhhhhhhh# ", " ############## ", " #wwwwwwwwwwww# ", " #wsswsswsswww# ", " #wwwwwwwwwwww# ", " #wsswaawsswsw# ", " #wwwwaawwwwww# ", " #wsswsswsswww# ", " #wwwwwwwwwwww# ", " ############## ", "                ", "                "]),
    ("folder", ["                ", "                ", " ######         ", "#aaaaaa#        ", "#aaaaaaa####### ", "#wwwwwwwwwwwwww#", "#aaaaaaaaaaaaaa#", "#aaaaaaaaaaaaaa#", "#aaaaaaaaaaaaaa#", "#aaaaaaaaaaaaaa#", "#aaaaaaaaaaaaaa#", "#aaaaaaaaaaaaaa#", "#aaaaaaaaaaaaaa#", " ############## ", "                ", "                "]),
    ("file", ["  #########     ", "  #wwwwwww##    ", "  #wwwwwww#w#   ", "  #wsssssw####  ", "  #wwwwwwwwww#  ", "  #wssssssssw#  ", "  #wwwwwwwwww#  ", "  #wssssssssw#  ", "  #wwwwwwwwww#  ", "  #wssssssssw#  ", "  #wwwwwwwwww#  ", "  #wsssssswww#  ", "  #wwwwwwwwww#  ", "  #wwwwwwwwww#  ", "  ############  ", "                "]),
    ("terminal", ["                ", "############### ", "#ggggggggggggg# ", "#g###########g# ", "#g#ee########g# ", "#g##ee#######g# ", "#g###ee######g# ", "#g##ee#######g# ", "#g#ee##eeee##g# ", "#g###########g# ", "#g###########g# ", "#ggggggggggggg# ", "############### ", "   #sssssss#    ", "  ###########   ", "                "]),
    ("sofa", ["                ", "                ", "                ", "  ############  ", " #TTTTTTTTTTTT# ", " #TTTTTT#TTTTT# ", " #TTTTTT#TTTTT# ", "###TTTTT#TTTT###", "#TT##########TT#", "#TT#aaaa#aaa#TT#", "#TT#aaaa#aaa#TT#", "#TT##########TT#", "#TTTTTTTTTTTTTT#", "################", " ##          ## ", "                "]),
    ("gear", ["      ####      ", "  ##  #gg#  ##  ", " #gg###gg###gg# ", " #gggggggggggg# ", "  #gggggggggg#  ", "  #ggg####ggg#  ", "###gg#    #gg###", "#gggg#    #gggg#", "#gggg#    #gggg#", "###gg#    #gg###", "  #ggg####ggg#  ", "  #gggggggggg#  ", " #gggggggggggg# ", " #gg###gg###gg# ", "  ##  #gg#  ##  ", "      ####      "]),
    ("computer", [" ############## ", " #gggggggggggg# ", " #g##########g# ", " #g#bbbbbbbb#g# ", " #g#bwwbbbbb#g# ", " #g#bwbbbbbb#g# ", " #g#bbbbbbbb#g# ", " #g#bbbbbbbb#g# ", " #g##########g# ", " #gggggggggegg# ", " ############## ", "     #ssss#     ", "################", "#gggggggggg#a#g#", "#gggggggggggggg#", "################"]),
    ("music", ["       ######## ", "     ###hhhhhh# ", "     #hhhh##### ", "     #####    s ", "     s        s ", "     s        s ", "     s        s ", "     s        s ", "     s        s ", "     s     #### ", "     s    #hhh# ", "  ####    #hhh# ", " #hhh#     ###  ", " #hhh#          ", "  ###           ", "                "]),
    ("paint", ["            ### ", "           #aa# ", "          #aa#  ", "         #aa#   ", "   #### #aa#    ", " ##kkkk##a#     ", "#kkkkkk#s#k#    ", "#krrkk#s#kkk#   ", "#krrkk##kkkkk#  ", "#kkkkkkkkkeek#  ", "#kkbbkkkkkeek#  ", " #kbbkkkkkkk#   ", " #kkkkaakkk##   ", "  ##kkaakk#     ", "    #####       ", "                "]),
    ("game", ["                ", "                ", "                ", "   ###    ###   ", "  #ggg####ggg#  ", " #gggggggggggg# ", " #gg#ggggggrgg# ", "#gg###ggggrgrgg#", "#ggg#ggggggrggg#", "#gggggggggggggg#", "#ggggg####ggggg#", "#gggg#    #gggg#", " #gg#      #gg# ", "  ##        ##  ", "                ", "                "]),
    ("camera", ["                ", "                ", "     ######     ", "    #gggggg#    ", "################", "#gggggggggggaag#", "#ssss######ssss#", "#sss#bbbbbb#sss#", "#ss#bbwwbbbb#ss#", "#ss#bbwbbbbb#ss#", "#ss#bbbbbbbb#ss#", "#sss#bbbbbb#sss#", "#ssss######ssss#", "################", "                ", "                "]),
    ("film", ["################", "##w##w##w##w##w#", "################", "#bbbbbbbbbbbbbb#", "#bbbb#bbbbbbbbb#", "#bbbb###bbbbbbb#", "#bbbb#ww##bbbbb#", "#bbbb#wwww##bbb#", "#bbbb#wwww##bbb#", "#bbbb#ww##bbbbb#", "#bbbb###bbbbbbb#", "#bbbb#bbbbbbbbb#", "################", "##w##w##w##w##w#", "################", "                "]),
    ("chat", ["  ############  ", " #wwwwwwwwwwww# ", "#wwwwwwwwwwwwww#", "#wwssssssssswww#", "#wwwwwwwwwwwwww#", "#wwsssssssswwww#", "#wwwwwwwwwwwwww#", "#wwsssssswwwwww#", "#wwwwwwwwwwwwww#", " #wwwwwwwwwwww# ", "  ###ww#######  ", "    #ww#        ", "    #w#         ", "    ##          ", "    #           ", "                "]),
    ("phone", ["                ", "   ##########   ", " ##rrrrrrrrrr## ", "#rrrrrrrrrrrrrr#", "#rrr########rrr#", "#rrr# #rr# #rrr#", " ###  #rr#  ### ", "     ######     ", "   ##rrrrrr##   ", "  #rrr####rrr#  ", "  #rr#wwww#rr#  ", " #rrr#w##w#rrr# ", " #rrr#wwww#rrr# ", " #rrrr####rrrr# ", " ############## ", "                "]),
    ("book", ["                ", "  ############  ", " #tttttttttttt# ", " #ttttttttttt#w#", " #tt#######tt#w#", " #tt#aaaaa#tt#w#", " #tt#######tt#w#", " #ttttttttttt#w#", " #ttttttttttt#w#", " #ttttttttttt#w#", " #ttttttttttt#w#", " #ttttttttttt#w#", " #############w#", " #wwwwwwwwwwwww#", "  ############# ", "                "]),
    ("house", ["       ##       ", "      #rr#  ### ", "     #rrrr# #n# ", "    #rrrrrr##n# ", "   #rrrrrrrr#n# ", "  #rrrrrrrrrr## ", " #rrrrrrrrrrrr# ", "#rrrrrrrrrrrrrr#", "###wwwwwwwwww###", "  #w####w##w##  ", "  #w#aa#w#nn##  ", "  #w#aa#w#nn##  ", "  #w####w#nn##  ", "  #wwwwww#nn##  ", "  ############  ", "                "]),
    ("safe", ["                ", " ############## ", " #ssssssssssss# ", " #sggggggggggs# ", " #sg########gs# ", " #sg#wggggg#gs# ", " #sg#gg##gg#gs# ", " #sg#g#kk#g#gs# ", " #sg#g#kk#g#gs# ", " #sg#gg##gg#gs# ", " #sg#ggggg##gs# ", " #sg########gs# ", " #sggggggggggs# ", " ############## ", "  ##        ##  ", "                "]),
    ("disk", [" ############## ", "#tt#gggggg#tttt#", "#tt#gg##gg#tttt#", "#tt#gg##gg#tttt#", "#tt#gggggg#tttt#", "#tt########tttt#", "#tttttttttttttt#", "#t############t#", "#t#wwwwwwwwww#t#", "#t#wssssssssw#t#", "#t#wwwwwwwwww#t#", "#t#wssssssssw#t#", "#t#wwwwwwwwww#t#", "#t#wwwwwwwwww#t#", " ############## ", "                "]),
    ("star", ["       ##       ", "       ##       ", "      #aa#      ", "      #aa#      ", "     #aaaa#     ", "######aaaa######", " #aaaaaaaaaaaa# ", "  ##aaaaaaaa##  ", "    #aaaaaa#    ", "    #aaaaaa#    ", "   #aaa##aaa#   ", "   #aa#  #aa#   ", "  #a##    ##a#  ", "  ##        ##  ", "                ", "                "]),
    ("heart", ["                ", "  ####    ####  ", " #hhhh#  #hhhh# ", "#hhwwhh##hhhhhh#", "#hhwhhhhhhhhhhh#", "#hhhhhhhhhhhhhh#", "#hhhhhhhhhhhhhh#", " #hhhhhhhhhhhh# ", "  #hhhhhhhhhh#  ", "   #hhhhhhhh#   ", "    #hhhhhh#    ", "     #hhhh#     ", "      #hh#      ", "       ##       ", "                ", "                "]),
    ("key", ["                ", "   #####        ", "  #aaaaa#       ", " #aa###aa#      ", " #a#   #a#      ", " #a#   #a#######", " #a#   #aaaaaaa#", " #aa###aa##a#a##", "  #aaaaa# #a#a# ", "   #####  ### # ", "                ", "                ", "                ", "                ", "                ", "                "]),
    ("cart", ["                ", "###             ", "#ss#            ", " ##s############", "  #s#eeeeeeeeee#", "  #s#e#e#e#e#ee#", "   #s#eeeeeeee# ", "   #s#e#e#e#ee# ", "    #s#eeeeee#  ", "    #s#######   ", "    #ssssssss#  ", "     ########   ", "    ##    ##    ", "   #ss#  #ss#   ", "    ##    ##    ", "                "]),
    ("chart", ["################", "#gggggggggggggg#", "#g############g#", "#g############g#", "#g#######e####g#", "#g######ee####g#", "#g#e####e#e###g#", "#g#ee##ee#e###g#", "#ge##e#e##e##eg#", "#g###ee###e#e#g#", "#g####e###ee##g#", "#g############g#", "#gggggggggggggg#", "################", "     #ssss#     ", "   ##########   "]),
    ("sum", ["  ############  ", " #gggggggggggg# ", " #g##########g# ", " #g#eeeeeeee#g# ", " #g#eeeeeeee#g# ", " #g##########g# ", " #gggggggggggg# ", " #gwwgwwgwwgaa# ", " #gwwgwwgwwgaa# ", " #gggggggggggg# ", " #gwwgwwgwwgaa# ", " #gwwgwwgwwgaa# ", " #gggggggggggg# ", " #gwwwwwgwwghh# ", " #gggggggggggg# ", "  ############  "]),
    ("clip", ["      ####      ", "  ####gg####    ", " #nn#gggggg#nn# ", " #nn########nn# ", " #n#wwwwwwww#n# ", " #n#wssssssw#n# ", " #n#wwwwwwww#n# ", " #n#wssssssw#n# ", " #n#wwwwwwww#n# ", " #n#wsssswww#n# ", " #n#wwwwwwww#n# ", " #n#wwwwwwww#n# ", " #n##########n# ", " #nnnnnnnnnnnn# ", " ############## ", "                "]),
    ("trash", ["      ####      ", "  ############  ", " #gggggggggggg# ", "  ############  ", "  #gggggggggg#  ", "  #gg#gg#gg#g#  ", "  #gg#gg#gg#g#  ", "  #gg#gg#gg#g#  ", "  #gg#gg#gg#g#  ", "  #gg#gg#gg#g#  ", "  #gg#gg#gg#g#  ", "  #gg#gg#gg#g#  ", "  #gggggggggg#  ", "   ##########   ", "                ", "                "]),
    ("power", ["                ", "       ##       ", "       ##       ", "   ##  ##  ##   ", "  #h#  ##  #h#  ", " #h#   ##   #h# ", " #h#   ##   #h# ", "#h#    ##    #h#", "#h#          #h#", "#h#          #h#", " #h#        #h# ", " #h##      ##h# ", "  #hh######hh#  ", "   ##hhhhhh##   ", "     ######     ", "                "]),
    ("bluetooth", ["    ########    ", "   #bbbbbbbb#   ", "  #bbbbwbbbbb#  ", "  #bbbbwwbbbb#  ", "  #bbbbwbwbbb#  ", "  #bwbbwbbwbb#  ", "  #bbwbwbwbbb#  ", "  #bbbwwwbbbb#  ", "  #bbbwwwbbbb#  ", "  #bbwbwbwbbb#  ", "  #bwbbwbbwbb#  ", "  #bbbbwbwbbb#  ", "  #bbbbwwbbbb#  ", "  #bbbbwbbbbb#  ", "   #bbbbbbbb#   ", "    ########    "]),
    ("waves", ["                ", "    ########    ", "  ##bbbbbbbb##  ", " #bbb######bbb# ", "#bb##      ##bb#", "##   ######   ##", "   ##bbbbbb##   ", "  #bbb####bbb#  ", "  ###      ###  ", "      ####      ", "     #bbbb#     ", "     #b##b#     ", "      ####      ", "      #bb#      ", "      ####      ", "                "]),
];

/// Our own programs and their icons.
pub const OURS: [(&str, &str); 33] = [("dtpeople", "star"), ("dtpack", "folder"), ("dtprint", "file"), ("dtclock", "calendar"), ("dtmemo", "record"),("dtview", "picture"), ("dtvideo", "record"), ("dtdoc", "file"), ("dtgreet", "gear"), ("dttunes", "music"), ("dtsearch", "lens"), ("dtlens", "lens"), ("dtrec", "record"), ("dtreport", "clip"), ("dtfiles --storage", "safe"), ("dtupdate", "disk"), ("dtchat", "chat"), ("dtlink", "waves"), ("dtblue", "bluetooth"), ("dtworld", "globe"), ("dtmail", "mail"), ("dtcal", "calendar"), ("dtfiles", "folder"), ("dtfurn", "sofa"), ("dtsettings", "gear"), ("dtapps", "star"), ("dtnote", "file"), ("dtpaint", "paint"), ("xterm", "terminal"), ("dtterm", "terminal"), ("dttop", "chart"), ("dtcalc", "sum"), ("dtclip", "clip")];

/// Its points, with how solid each is in the top byte.
pub fn icon(name: &str, t: &Theme) -> Option<[u32; 256]> {
    let rows = &ICONS.iter().find(|i| i.0 == name)?.1;
    let mut px = [0; 256];
    for (y, r) in rows.iter().enumerate() {
        for (x, c) in r.bytes().enumerate().take(16) {
            let c = match c {
                b'#' => 0x1c1a18,
                b'w' => 0xffffff,
                b'g' => 0xcac6bc,
                b's' => 0x85827a,
                b't' => t.title,
                b'T' => t.title2,
                b'a' => t.accent,
                b'h' => t.hot,
                b'b' => 0x3a78d0,
                b'r' => 0xc83c30,
                b'n' => 0x8a5a30,
                b'e' => 0x48a850,
                b'k' => 0xecc890,
                _ => continue,
            };
            px[y * 16 + x] = 0xff00_0000 | c;
        }
    }
    Some(px)
}

impl Ui {
    /// Give a window of ours its icon, for panels to show.
    pub fn set_icon(&self, win: Window, name: &str) {
        let Some(px) = icon(name, &self.theme) else { return };
        let mut v = vec![16, 16];
        v.extend(px);
        v.extend([32, 32]);
        v.extend((0..1024).map(|i| px[i / 64 * 16 + i % 32 / 2]));
        let _ = self.conn.change_property32(PropMode::REPLACE, win, self.atom("_NET_WM_ICON"), AtomEnum::CARDINAL, &v);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sixteen_each_way() {
        for (n, rows) in super::ICONS {
            for (y, r) in rows.iter().enumerate() {
                assert_eq!(r.len(), 16, "{n}, row {y}");
                assert!(r.bytes().all(|c| b" #wgstTahbrnek".contains(&c)), "{n}, row {y}");
            }
        }
    }
}
