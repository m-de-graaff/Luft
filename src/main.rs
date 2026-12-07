use std::io;

fn main() -> io::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("bench") {
        let (nodes, elapsed) = luft::search::bench();
        let nps = (nodes as f64 / elapsed.as_secs_f64().max(1e-9)) as u64;
        println!("{nodes} nodes {nps} nps");
        return Ok(());
    }
    luft::uci::run(io::stdin().lock(), io::stdout())?;
    Ok(())
}
