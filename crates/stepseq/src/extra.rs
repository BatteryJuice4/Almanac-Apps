//! Rhythms to start a pattern's drums from, the example tune, chords, and typing notes.

use crate::song::{Note, Song, Sound, DRUMS, PATTERNS};

/// A rhythm: its name, its steps (16 or 12), and the kick's, snare's, hat's, open hat's, clap's
/// and tom's steps. They are the plain patterns every drummer knows.
pub type Rhythm = (&'static str, u8, [&'static str; 6]);

pub const RHYTHMS: [Rhythm; 7] = [
    ("Rock", 16, ["x.......x.x.....", "....x.......x...", "x.x.x.x.x.x.x.x.", "", "", ""]),
    ("Dance", 16, ["x...x...x...x...", "", "", "..x...x...x...x.", "....x.......x...", ""]),
    ("March", 16, ["x.......x.......", "....x.......x.xx", "", "", "", ""]),
    ("Bossa Nova", 16, ["x..xx..xx..xx..x", "x..x..x...x..x..", "x.x.x.x.x.x.x.x.", "", "", ""]),
    ("Shuffle", 16, ["x.......x.......", "....x.......x...", "x..xx..xx..xx..x", "", "", ""]),
    ("Waltz", 12, ["x...........", "", "....x...x...", "", "", ""]),
    ("Jazz Waltz", 12, ["x.....x.....", "........x...", "x...x..xx...", "", "", ""]),
];

/// The rhythms a tune of `steps` steps can take.
pub fn rhythms(steps: u8) -> impl Iterator<Item = &'static Rhythm> {
    RHYTHMS.iter().filter(move |r| r.1 == steps)
}

/// Puts a rhythm in a pattern in place of its drums.
pub fn set_rhythm(song: &mut Song, pattern: usize, r: &Rhythm) {
    song.patterns[pattern].notes[DRUMS].clear();
    for (drum, line) in r.2.iter().enumerate() {
        for (step, _) in line.bytes().enumerate().filter(|(_, c)| *c == b'x') {
            song.put(pattern, DRUMS, Note { step: step as u8, len: 1, pitch: drum as u8 });
        }
    }
}

/// What a tap puts in: a note, or a chord on it (in half steps above it).
pub const CHORDS: [(&str, &[u8]); 5] =
    [("Note", &[0]), ("Major", &[0, 4, 7]), ("Minor", &[0, 3, 7]), ("7th", &[0, 4, 7, 10]), ("Octave", &[0, 12])];

/// The note a letter plays, in half steps above the octave's C: the row A S D F G H J K L is the
/// white keys and W E, T Y U, O P above it the black ones.
pub fn typed(c: char) -> Option<u8> {
    "awsedftgyhujkolp".chars().position(|k| k == c.to_ascii_lowercase()).map(|k| k as u8)
}

/// The first pattern without a note, if any.
pub fn free_pattern(song: &Song) -> Option<usize> {
    (0..PATTERNS).find(|&k| song.patterns[k].is_empty())
}

/// "Ode to Joy": Beethoven's tune (1824), our own accompaniment.
pub fn example() -> Song {
    Song::parse(
        "tune 1\ntitle Ode to Joy\ntempo 112\nsteps 16\nswing 0\n\
         part lead flute 3\npart chords strings 1\npart bass pluck 2\npart drums chip 2\n\
         order A B C D A B C E\n\
         A lead E5@1+4 E5@5+4 F5@9+4 G5@13+4\n\
         A chords C4@1+16 E4@1+16 G4@1+16\nA bass C3@1+4 G2@9+4\n\
         A drums kick@1 hat@5 kick@9 hat@13\n\
         B lead G5@1+4 F5@5+4 E5@9+4 D5@13+4\n\
         B chords B3@1+16 D4@1+16 G4@1+16\nB bass G2@1+4 D3@9+4\n\
         B drums kick@1 hat@5 kick@9 hat@13\n\
         C lead C5@1+4 C5@5+4 D5@9+4 E5@13+4\n\
         C chords C4@1+16 E4@1+16 G4@1+16\nC bass C3@1+4 G2@9+4\n\
         C drums kick@1 hat@5 kick@9 hat@13\n\
         D lead E5@1+6 D5@7+2 D5@9+8\n\
         D chords C4@1+8 E4@1+8 G4@1+8 B3@9+8 D4@9+8 G4@9+8\nD bass C3@1+4 G2@9+6\n\
         D drums kick@1 hat@5 snare@9 snare@13 snare@15\n\
         E lead D5@1+6 C5@7+2 C5@9+8\n\
         E chords B3@1+6 D4@1+6 G4@1+6 C4@7+10 E4@7+10 G4@7+10\nE bass G2@1+4 C3@9+8\n\
         E drums kick@1 hat@5 kick@9\n",
    )
    .unwrap_or_else(|| Song::new("Ode to Joy"))
}

/// How a part's sound is named on the screen.
pub fn sound_name(song: &Song, part: usize) -> &'static str {
    if part == DRUMS { "Drums" } else { Sound::name(song.parts[part].sound) }
}
