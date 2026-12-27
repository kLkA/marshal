# Contributing

Open an issue before a large change. Small corrections can come as a pull request at once.

## Build and test

You need Rust 1.86 or later and Node.js (tested with version 24). The extension is plain JavaScript without a build step.

```sh
make check            # only the compiler checks, the quickest answer
make test             # all tests of the crates
make lint             # the format and the hints of clippy
make fast             # target/fast/marshal, a quick build for daily use
make build            # target/release/marshal, the program of a release
make test-extension   # the extension with a fake browser interface
test/install_test.sh  # install.sh, with a server on your computer that plays GitHub; needs python3
```

CI also runs `cargo audit`, which looks for known weaknesses in the dependencies.

These tests use scratch folders and a fake browser. They never touch your browser or your configuration.

Two tests start a real browser with its own home folder. They do nothing until you name a Chromium or
Chrome for Testing binary. Google Chrome itself does not load an extension from the command line.

```sh
MARSHAL_TEST_BROWSER=/path/to/chromium cargo test -p marshal --test browser
```

`node test/compare/compare.mjs <old program> <new program>` runs two builds of `marshal` through the same scenarios, with the real
extension over a fake browser interface. It compares the output, the exit codes, the files and the messages, also between the command
of one build and the host of the other. Run it before a release against the last one. A wanted difference stands in the program with its reason.

To try a change in your own browser, run `target/fast/marshal install`. When another copy is
installed, this needs `--force`, and the browser then starts `target/fast/marshal`.

## Rules for a change

- A change has a test that fails without it.
- The tests of the completion ask bash, zsh and fish, and skip a shell that is not installed. `REQUIRE_SHELLS=1` makes that a
  failure, as in CI.
- The tests run the commands of the README, the guide and the other pages in `docs` and compare the output. Change both together.
- Decisions belong into the program. The extension only reads the tabs and executes steps.
- A new kind of step needs the extension, `crates/rules/src/strip.rs` (the model of the tab strip), `test/fake_browser.mjs` and cases
  in `test/strip_cases.json`. Take the expected result from the test with a real browser: the guard is only as right
  as the model.
- The extension never searches for a group or a window. The program decides and names it by id.
- When parts from before and after a change of the messages do not work together, raise `VERSION` in
  `crates/protocol/src/messages.rs` and `PROTOCOL_VERSION` in `extension/background.js`. A test compares the two.
- Write a line in `CHANGELOG.md`, with the step to do when users must do something.
- The version stands in `Cargo.toml`. A test names the other files that must follow. The plugin of the
  AI agents is updated only when the version changes.
- A tag such as `v0.0.3` starts the workflow `release`: it builds the four programs, and makes the release with the archives, `checksums.txt` and
  the entry of the changelog.
- A dependency needs a reason: each one makes the build longer, and its license belongs into `THIRD_PARTY_LICENSES`. No crate uses procedural macros or async code.
- Use invented data only: `example.com` addresses, no real URLs, names or paths.
