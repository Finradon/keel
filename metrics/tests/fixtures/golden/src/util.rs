#[allow(dead_code)]
pub fn label(code: u8) -> &'static str {
    match code {
        0 => "ok",
        1 => "warn",
        2 => "error",
        _ => "unknown",
    }
}

pub fn grade(score: u8) -> char {
    match score {
        90..=100 => 'A',
        80..=89 => 'B',
        70..=79 => 'C',
        60..=69 => 'D',
        50..=59 => 'E',
        40..=49 => 'F',
        30..=39 => 'G',
        20..=29 => 'H',
        10..=19 => 'I',
        1..=9 => 'J',
        _ => 'Z',
    }
}
