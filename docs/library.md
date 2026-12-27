# Rust library

The crate `marshal-client` has the messages and the client. The crate `marshal-rules` has the planner as a function without side effects,
and the guard of the protected groups. Both come from the repository:

```toml
[dependencies]
marshal-client = { git = "https://github.com/kLkA/marshal", tag = "v0.0.5" }
marshal-rules = { git = "https://github.com/kLkA/marshal", tag = "v0.0.5" }
```

This program prints the plan of a rules file and applies it:

```rust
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
```

- `Client::apply` sends steps without a check. `Guard` adds the check of the protected groups.
- When a step fails, the error is `Error::Step` with the position of the step, the number of steps that are done
  and the ids of the tabs that were opened.
- A step names a group by its id. `group_of_step` is the id of a group that an earlier step of the request makes.
- `Client::connect` takes any `Transport`. The fake browser of the tests, [`crates/testing`](../crates/testing/src/lib.rs), is one in memory.
- Titles, names and addresses are foreign text. `marshal_client::text::clean` makes them safe for a terminal.

## What you can replace

- **`Transport`** finds the running profiles and carries one request to one of them. `Sockets` is the one for the host.
- **`Browser`** has `state` and `apply`. The planner and the guard need only this, so a browser that needs no extension can implement
  it directly.
- **`Config`** is the rules file as data. A program can fill it without a file.

`build` is a pure function: state and rules in, list of steps out. The guard runs the steps on a model of the tab strip and refuses
the whole request when one of them touches a protected group. [Protocol](protocol.md) has every step.

## From the Go package

The Go packages of the versions 0.0.1 and 0.0.2 are replaced by these crates. `github.com/klka/marshal@v0.0.2` stays available without changes, and it
works with the programs of protocol version 2.

| Go | Rust |
|---|---|
| `marshal.DefaultSockets()` | `Sockets::of_this_user()` |
| `marshal.Connect(ctx, sockets, name)` | `Client::connect(&sockets, name, deadline)` |
| `marshal.Profiles(ctx, sockets)` | `profiles(&sockets, deadline)` |
| `client.State(ctx)`, `client.Apply(ctx, steps)` | `client.state(deadline)`, `client.apply(&steps, deadline)` |
| `marshal.StepError`, `marshal.ErrNotConnected` and so on | the variants of `Error` |
| `rules.Load(path)` | `Config::load(path)` |
| `rules.Build(state, cfg)`, `rules.Sync(ctx, browser, cfg)` | `build(&state, &config)`, `sync(&browser, &config, deadline)` |
| `rules.Guard(browser, cfg)` | `Guard::new(&browser, &config)` |
