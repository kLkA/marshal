//! Prints the plan of a rules file and applies it. The page docs/library.md shows the same code.
use marshal_client::{Browser, Client, Error, Sockets};
use marshal_rules::{build, sync, Config, Guard};
use std::time::{Duration, Instant};

fn main() -> Result<(), Error> {
    let path = std::env::args().nth(1).expect("give the path of a rules file");
    let config = Config::load(&path)?;
    let deadline = Instant::now() + Duration::from_secs(30);
    let sockets = Sockets::of_this_user()?;
    // The empty name takes the only profile. With several, the error lists them.
    let browser = Client::connect(&sockets, "", deadline)?;
    let state = browser.state(deadline)?;
    println!("plan: {}", build(&state, &config).summary);

    let guarded = Guard::new(&browser, &config);
    let (done, result) = sync(&guarded, &config, deadline);
    println!("done: {}", done.summary);
    result
}
