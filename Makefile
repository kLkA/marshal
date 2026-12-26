.PHONY: build test test-extension

build:
	go build -o bin/marshal ./cmd/marshal

test:
	go vet ./...
	go test -race ./...

test-extension:
	node --test --test-timeout=30000 test/background.test.mjs test/strip_cases.test.mjs
