use super::*;
use crate::{
    damage::{translations, Footprint},
    round::CommandSender,
    test_support::Lobby,
};
use sl_mirror::NetworkReader;

fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-4, "{a} != {b}");
}

#[test]
fn payload_wire_format_matches_write_self() {
    let p = Payload::text("HELLO", true, true);
    let w = p.message();
    let mut r = NetworkReader::new(w.as_slice());
    assert_eq!(r.read_u16().unwrap(), message_id(MESSAGE));
    assert_eq!(r.read_string().unwrap(), Some("HELLO"));
    assert_eq!(r.read_u8().unwrap(), 1 + 127);

    let p = Payload::custom("A", Some("sub".into()), false);
    let w = p.message();
    let mut r = NetworkReader::new(w.as_slice());
    r.read_u16().unwrap();
    r.read_string().unwrap();
    assert_eq!(r.read_u8().unwrap(), 2);
    assert_eq!(r.read_string().unwrap(), Some("sub"));

    let p = Payload::translated("X", vec![Part { kind: subtitle::CONTAIN_UNIT, data: vec![None] }]);
    let w = p.message();
    let mut r = NetworkReader::new(w.as_slice());
    r.read_u16().unwrap();
    r.read_string().unwrap();
    assert_eq!(r.read_u8().unwrap(), 3 + 127);
    assert_eq!(r.read_u8().unwrap(), 1); // parts
    assert_eq!(r.read_u8().unwrap(), 1); // arguments
    assert_eq!(r.read_string().unwrap(), None);
    assert_eq!(r.read_u8().unwrap(), subtitle::CONTAIN_UNIT);
}

#[test]
fn durations_follow_lines_and_modifiers() {
    let dot = f64::from(line(".").unwrap().duration);
    approx(duration(&Payload::text(".", false, false)), dot);
    approx(duration(&Payload::text(".", false, true)), 2.5 + dot);
    // $PITCH divides, $SLEEP adds, $SPAC overrides one word only.
    approx(duration(&Payload::text("$PITCH_2 .", false, false)), dot / 2.);
    approx(duration(&Payload::text("$SLEEP_1 .", false, false)), dot + 1.);
    approx(duration(&Payload::text("$SPACING_0.8 . .", false, false)), 0.8 + dot);
    // Unknown words are silent.
    approx(duration(&Payload::text("NOTAWORDATALL", false, false)), 0.);
    // Numbers expand into digit lines.
    let three = f64::from(line("3").unwrap().duration);
    let hundred = f64::from(line("HUNDRED").unwrap().duration);
    approx(duration(&Payload::text("300", false, false)), three + hundred);
    assert_eq!(number_lines("21", 21.), ["20", "1"]);
    assert_eq!(number_lines("1.5", 1.5), ["1", "POINT", "5"]);
    assert_eq!(number_lines("-12", -12.), ["NEGATIVE", "12"]);
}

#[test]
fn helpers_match_the_original() {
    assert_eq!(convert_scp("SCP-173"), ("173".into(), "1 7 3 ".into()));
    assert_eq!(convert_scp("Tutorial"), ("404".into(), "4 0 4".into()));
    assert_eq!(translate_unit(Some("ALPHA-05")), "NATO_A 05");
    assert_eq!(translate_unit(None), "ERROR");
    assert_eq!(glitchify("A B C", 0.), "A B C");
    let g = glitchify("A B C", 1.);
    assert!(g.starts_with("A "));
}

#[tokio::test]
async fn queue_plays_highest_priority_then_waits_for_cooldown() {
    let mut l = Lobby::new(1, Default::default()).await;
    let (w, srv) = (&mut l.world, &mut l.server);
    w.cassie_queue(Announcement::new(Payload::text(".", true, false), 0., 0.));
    w.cassie_queue(Announcement::new(Payload::text("$PITCH_2 .", true, false), 1., 0.));
    w.update_cassie(srv, 0.);
    let current = w.cassie.current.as_ref().unwrap();
    assert_eq!(current.payload.content, "$PITCH_2 .");
    assert_eq!(w.cassie.queue.len(), 1);
    approx(w.cassie.next_time - w.cassie.finish_time, 1.);
    // Still within the cooldown: nothing new starts.
    w.update_cassie(srv, 0.);
    assert_eq!(w.cassie.queue.len(), 1);
    // Finished but cooling down: the current announcement ends.
    w.cassie.finish_time = 0.;
    w.update_cassie(srv, 0.);
    assert!(w.cassie.current.is_none());
    w.cassie.next_time = 0.;
    w.update_cassie(srv, 0.);
    assert!(w.cassie.queue.is_empty());
    assert!(w.cassie.current.is_some());
    w.cassie_clear(srv);
    assert!(w.cassie.current.is_none());
}

#[tokio::test]
async fn scp_terminations_merge_while_waiting() {
    let mut l = Lobby::new(3, Default::default()).await;
    let (a, b, c) = (l.players[0], l.players[1], l.players[2]);
    l.set_role(a, Role::Scp173);
    l.set_role(b, Role::Scp049);
    l.set_role(c, Role::Scp096);
    let warhead = DamageHandler::new(Kind::Warhead, -1., Footprint::default());
    l.world.cassie_scp_termination(&mut l.server, a, &warhead);
    l.world.cassie_scp_termination(&mut l.server, b, &warhead);
    assert_eq!(l.world.cassie.queue.len(), 1);
    let decon = DamageHandler::universal(-1., translations::DECONTAMINATION);
    l.world.cassie_scp_termination(&mut l.server, c, &decon);
    assert_eq!(l.world.cassie.queue.len(), 2);
    let mut first = l.world.cassie.queue.remove(0);
    first.glitch_scale = 0.;
    l.world.cassie.next_time = 0.;
    l.world.cassie.queue.clear();
    l.world.cassie_queue(first);
    l.world.update_cassie(&mut l.server, 0.);
    let current = l.world.cassie.current.as_ref().unwrap();
    assert_eq!(
        current.payload.content,
        "SCP 1 7 3 . SCP 0 4 9 SUCCESSFULLY TERMINATED BY ALPHA WARHEAD"
    );
    let Subtitles::FromTranslation(parts) = &current.payload.subtitles else { panic!() };
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[2].kind, subtitle::TERMINATED_BY_WARHEAD);
}

#[tokio::test]
async fn remote_admin_cassie_commands() {
    let mut l = Lobby::new(1, Default::default()).await;
    let (w, srv) = (&mut l.world, &mut l.server);
    let run = |w: &mut World, srv: &mut Server, cmd: &str, args: &[&str]| {
        w.player_command(srv, CommandSender::Console, cmd, args).unwrap()
    };
    assert_eq!(run(w, srv, "cassie", &["hello", "world"]), (true, "Announcement sent!".into()));
    let a = w.cassie.queue.pop().unwrap();
    assert_eq!(a.payload, Payload::text("HELLO WORLD ", true, true));
    assert_eq!(a.glitch_scale, 0.);
    assert_eq!(run(w, srv, "cassie_sl", &["x"]), (true, "Silent announcement sent!".into()));
    assert!(!w.cassie.queue.pop().unwrap().payload.background);
    assert!(!run(w, srv, "cassie", &[]).0);
    assert_eq!(
        run(w, srv, "cassieadvanced", &["custom", "true", "2", "my", "sub", "pitch", "test"]),
        (true, "Announcement sent!".into())
    );
    let a = w.cassie.queue.pop().unwrap();
    assert_eq!(a.payload, Payload::custom("PITCH TEST ", Some("my sub ".into()), true));
    assert!(!run(w, srv, "cassieadvanced", &["fromtranslation", "true", "x"]).0);
    assert!(!run(w, srv, "cassieadvanced", &["none", "maybe", "x"]).0);
    let (ok, words) = run(w, srv, "cassiewords", &["^NATO_A$"]);
    assert!(ok);
    assert_eq!(words, "CASSIE words: NATO_A");
    w.cassie_queue(Announcement::new(Payload::text(".", true, true), 0., 0.));
    assert_eq!(run(w, srv, "clearcassie", &[]), (true, "Cleared Cassie word queue!".into()));
    assert!(w.cassie.queue.is_empty());
}
