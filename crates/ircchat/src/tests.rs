extern crate std;

use super::*;
use alloc::vec;

#[test]
fn messages() {
    let m = Message::parse("@time=x :alice!a@host PRIVMSG #almanac :hello there\r\n").unwrap();
    assert_eq!((m.nick(), m.command.as_str()), ("alice", "PRIVMSG"));
    assert_eq!(m.params, vec!["#almanac", "hello there"]);
    let m = Message::parse("PING :irc.test").unwrap();
    assert_eq!((m.prefix.as_str(), m.param(0)), ("", "irc.test"));
    assert_eq!(Message::parse(":irc.test 001 ray :Welcome").unwrap().nick(), "");
    assert_eq!(Message::parse(":irc.test   353 ray = #a :@ray bob").unwrap().params.len(), 4);
    assert!(Message::parse("").is_none());
    assert_eq!(line("PRIVMSG", &["#a", "hi there"]), "PRIVMSG #a :hi there");
    assert_eq!(line("JOIN", &["#a"]), "JOIN #a");
    assert_eq!(line("PRIVMSG", &["bob", ":)"]), "PRIVMSG bob ::)");
    assert_eq!(line("PRIVMSG", &["bob", "a\r\nQUIT"]), "PRIVMSG bob :aQUIT");
    assert_eq!(strip_formatting("\x02bold\x02 \x0304,12red\x03 \x1fu\x0f!"), "bold red u!");
    assert!(mentions("hey Ray, look", "ray"));
    assert!(mentions("ray: yes", "Ray"));
    assert!(!mentions("array of rays", "ray"));
    assert!(same_name("Ray[1]", "ray{1}"));
    assert_eq!(user_name("Ray_99!"), "ray99");
    assert_eq!(split_text("aaaa bbbb cccc dddd eeee", 16), vec!["aaaa bbbb cccc", "dddd eeee"]);
}

#[test]
fn typing() {
    assert_eq!(parse_input("hi"), Some(Input::Say("hi".into())));
    assert_eq!(parse_input("//slash"), Some(Input::Say("/slash".into())));
    assert_eq!(parse_input("/me waves"), Some(Input::Me("waves".into())));
    assert_eq!(parse_input("/join almanac"), Some(Input::Join("#almanac".into(), None)));
    assert_eq!(parse_input("/j #x key"), Some(Input::Join("#x".into(), Some("key".into()))));
    assert_eq!(parse_input("/part bye now"), Some(Input::Part(None, "bye now".into())));
    assert_eq!(parse_input("/part #x"), Some(Input::Part(Some("#x".into()), String::new())));
    assert_eq!(parse_input("/msg bob hi you"), Some(Input::Msg("bob".into(), "hi you".into())));
    assert_eq!(parse_input("/msg bob"), Some(Input::Query("bob".into())));
    assert_eq!(parse_input("/nick a b"), Some(Input::Bad("/nick new-nick".into())));
    assert!(matches!(parse_input("/frob"), Some(Input::Bad(_))));
    assert_eq!(parse_input("   "), None);
}

fn welcomed() -> Session {
    let mut s = Session::new("TestNet", "ray");
    s.minute = 9 * 60;
    assert_eq!(s.register(""), vec!["NICK ray", "USER ray 0 * :Almanac user"]);
    assert_eq!(s.handle(":irc.test 433 * ray :Nickname is already in use."), vec![Effect::Send("NICK ray_".into())]);
    assert_eq!(s.handle(":irc.test 001 ray_ :Welcome to TestNet"), vec![Effect::Welcomed]);
    assert_eq!(s.nick, "ray_");
    s
}

#[test]
fn session() {
    let mut s = welcomed();
    assert_eq!(s.handle("PING :abc"), vec![Effect::Send("PONG abc".into())]);
    s.handle(":ray_!r@h JOIN #almanac");
    let c = s.find("#ALMANAC").unwrap();
    assert_eq!(s.shown, c);
    s.handle(":irc.test 332 ray_ #almanac :Questions \x02welcome\x02");
    s.handle(":irc.test 353 ray_ = #almanac :@ray_ alice +bob");
    s.handle(":irc.test 366 ray_ #almanac :End");
    assert_eq!(s.windows[c].topic, "Questions welcome");
    assert_eq!(s.windows[c].people, vec!["@ray_", "+bob", "alice"]);
    // a mention, a message, an action
    let fx = s.handle(":alice!a@h PRIVMSG #almanac :hi ray_!");
    assert_eq!(fx, vec![Effect::Alert("#almanac".into(), "alice".into(), "hi ray_!".into())]);
    assert!(s.windows[c].lines.last().unwrap().mention);
    assert!(s.handle(":bob!b@h PRIVMSG #almanac :\x01ACTION waves\x01").is_empty());
    assert_eq!(s.windows[c].lines.last().unwrap().what, What::Did { nick: "bob".into() });
    // a private message opens a window, unread while another is shown
    let fx = s.handle(":alice!a@h PRIVMSG ray_ :psst");
    assert_eq!(fx.len(), 1);
    let p = s.find("alice").unwrap();
    assert_eq!((s.windows[p].kind, s.windows[p].unread), (WinKind::Private, 1));
    s.show(p);
    assert_eq!(s.windows[p].unread, 0);
    // people come and go, change names
    s.handle(":carol!c@h JOIN #almanac");
    s.handle(":alice!a@h NICK :alicia");
    assert_eq!(s.windows[p].name, "alicia");
    assert!(s.windows[c].people.contains(&"alicia".to_string()));
    s.handle(":bob!b@h PART #almanac :bye");
    s.handle(":carol!c@h QUIT :lunch");
    assert_eq!(s.windows[c].people, vec!["@ray_", "alicia"]);
    assert_eq!(s.windows[c].unread, 4); // the earlier ones came while it was shown
    // CTCP VERSION answered
    assert_eq!(
        s.handle(":dan!d@h PRIVMSG ray_ :\x01VERSION\x01"),
        vec![Effect::Send("NOTICE dan :\x01VERSION Almanac Chat 1.0\x01".into())]
    );
    // the server closes
    assert_eq!(s.handle("ERROR :Closing Link"), vec![Effect::Closing("Closing Link".into())]);
}

#[test]
fn user_typing() {
    let mut s = welcomed();
    assert!(s.input(0, "hello").is_err());
    assert_eq!(s.input(0, "/join #almanac").unwrap(), vec!["JOIN #almanac"]);
    s.handle(":ray_!r@h JOIN #almanac");
    let c = s.find("#almanac").unwrap();
    assert_eq!(s.input(c, "hi all").unwrap(), vec!["PRIVMSG #almanac :hi all"]);
    assert_eq!(s.windows[c].lines.last().unwrap().what, What::Said { nick: "ray_".into(), own: true });
    assert_eq!(s.input(c, "/me waves").unwrap(), vec!["PRIVMSG #almanac :\x01ACTION waves\x01"]);
    assert_eq!(s.input(c, "/part").unwrap(), vec!["PART #almanac"]);
    assert_eq!(s.input(c, "/msg bob hi").unwrap(), vec!["PRIVMSG bob :hi"]);
    assert!(s.find("bob").is_some());
    assert_eq!(s.input(0, "/query alice").unwrap(), Vec::<String>::new());
    assert_eq!(s.windows[s.shown].name, "alice");
    assert_eq!(s.input(c, "/topic").unwrap(), Vec::<String>::new());
    assert_eq!(s.input(c, "/quit").unwrap(), vec!["QUIT :Leaving"]);
    for k in 0..LINES_MAX + 5 {
        s.handle(&format!(":bob!b@h PRIVMSG #almanac :line {}", k));
    }
    assert_eq!(s.windows[c].lines.len(), LINES_MAX);
    assert!(s.windows[c].added > LINES_MAX + 5);
    let long = "word ".repeat(200);
    assert_eq!(s.input(c, &long).unwrap().len(), 3);
    // starting again keeps the windows and gives the channels to join
    let mut again = s.clone();
    assert_eq!(again.restart(), vec!["#almanac"]);
    assert!(!again.welcomed && !again.windows[c].joined);
    // closing a channel parts it
    let before = s.windows.len();
    assert_eq!(s.input(c, "/close").unwrap(), vec!["PART #almanac"]);
    assert_eq!(s.windows.len(), before - 1);
}

#[test]
fn networks() {
    let text = "# Chat networks (Almanac)\n\n== Libera\nhost irc.libera.chat\nport 6697\ntls yes\nnick ray\nidentify yes\njoin #almanac #help\nsasl later\n\n== Home\nhost 10.0.0.2\nport 6667\ntls no\nnick r\n";
    let list = parse_networks(text);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].join, vec!["#almanac", "#help"]);
    assert!(list[0].identify && !list[1].tls);
    assert_eq!(list[0].other, vec!["sasl later"]);
    assert_eq!(parse_networks(&networks_text(&list)), list);
}

#[test]
fn rendering() {
    let mut s = welcomed();
    s.handle(":ray_!r@h JOIN #a");
    let c = s.find("#a").unwrap();
    s.handle(":alice!a@h PRIVMSG #a :*bold* [x] {r|y}");
    s.handle(":alice!a@h PRIVMSG #a :3. ray_ look");
    let r = render(&s.windows[c], 3, false);
    assert!(r.contains("**alice:** \\*bold\\* \\[x\\] \\{r|y\\}"));
    assert!(r.contains("**alice: 3. ray\\_ look**"));
    assert!(r.starts_with("{s|You joined #a}"));
    let r = render(&s.windows[c], 1, true);
    assert!(r.starts_with("{s|09:00} **alice: "));
}
