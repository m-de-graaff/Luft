use std::io;

fn main() -> io::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("bench") {
        println!("{} nodes", luft::perft::bench());
        return Ok(());
    }
    luft::uci::run(io::stdin().lock(), &mut io::stdout())
}
