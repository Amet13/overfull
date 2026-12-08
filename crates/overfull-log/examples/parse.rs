//! `cargo run -p overfull-log --example parse -- main.log` prints the parsed log as JSON.
fn main() {
    let path = std::env::args().nth(1).expect("usage: parse <log>");
    let text = std::fs::read_to_string(path).expect("readable log");
    let parsed = overfull_log::parse_log(&text, None);
    println!("{}", serde_json::to_string_pretty(&parsed).unwrap());
}
