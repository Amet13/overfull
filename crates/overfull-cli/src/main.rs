use overfull_cli::{Io, main_with};

fn main() {
    let argv: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    std::process::exit(main_with(&argv, Io::process()));
}
