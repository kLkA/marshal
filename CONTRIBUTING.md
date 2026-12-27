# Contributing

Open an issue before a large change. Small corrections can come as a pull request at once.

## Build and test

You need Go 1.27 (Go from 1.21 on gets the version of `go.mod` by itself) and Node.js (tested with version 24). The extension is plain JavaScript without a build step.

```sh
make build            # bin/marshal
make test             # go vet and the tests with the race detector
make test-extension   # the extension with a fake browser interface
golangci-lint run     # version 2.14
test/install_test.sh  # install.sh, with a server on your computer that plays GitHub; needs python3
```

CI also runs `govulncheck`, which looks for known weaknesses in Go and in the dependencies.

These tests use scratch folders and a fake browser. They never touch your browser or your configuration.

Two tests start a real browser with its own home folder. They are skipped until you name a Chromium or
Chrome for Testing binary. Google Chrome itself does not load an extension from the command line.

```sh
MARSHAL_TEST_BROWSER=/path/to/chromium go test -run Browser -v ./cmd/marshal
```

To try a change in your own browser, run `bin/marshal install`. When another copy is
installed, this needs `--force`, and the browser then starts `bin/marshal`.

## Rules for a change

- A change has a test that fails without it.
- The tests of the completion ask bash, zsh and fish, and skip a shell that is not installed. `REQUIRE_SHELLS=1` makes that a
  failure, as in CI.
- The tests run the commands of the README and of the pages in `docs` and compare the output. Change both together.
- Decisions belong into the program. The extension only reads the tabs and executes steps.
- A new kind of step needs the extension, `internal/strip` (the model of the tab strip), `test/fake_browser.mjs` and cases
  in `test/strip_cases.json`. Take the expected result from the test with a real browser: the guard is only as right
  as the model.
- The extension never searches for a group or a window. The program decides and names it by id.
- When parts from before and after a change of the messages do not work together, raise `Version` in `protocol.go`
  and `PROTOCOL_VERSION` in `internal/extension/files/background.js`. A test compares the two.
- Write a line in `CHANGELOG.md`, with the step to do when users must do something.
- The version stands in `internal/extension/files/manifest.json`. A test names the other files that must follow. The plugin of the
  AI agents is updated only when the version changes.
- A release is built from its commit: `scripts/build-release <new folder>` makes the archives and `checksums.txt`.
- Use invented data only: `example.com` addresses, no real URLs, names or paths.
