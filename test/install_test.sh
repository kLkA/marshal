#!/bin/sh
# Tests install.sh with a server on this computer that plays GitHub, in a temporary home folder: test/install_test.sh
# INSTALL_SH names another script to test.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
script=${INSTALL_SH:-$root/install.sh}
work=$(mktemp -d "${TMPDIR:-/tmp}/marshal-test.XXXXXX")
server=
trap 'if [ -n "$server" ]; then kill "$server"; wait "$server" 2>/dev/null || :; fi; rm -rf "$work"' EXIT
failed=0
problem() {
	echo "FAIL $test: $1"
	sed 's/^/     /' "$work/output"
	failed=1
}

# release <version>: a release with a small program for each target, which prints its version and its target.
release() {
	files=$work/github/v$1
	mkdir -p "$files"
	for target in darwin-arm64 darwin-amd64 linux-arm64 linux-amd64; do
		name=marshal-$1-$target
		mkdir -p "$work/build/$name"
		printf '#!/bin/sh\necho "marshal v%s, %s"\n' "$1" "$target" >"$work/build/$name/marshal"
		chmod +x "$work/build/$name/marshal"
		tar -czf "$files/$name.tar.gz" -C "$work/build" "$name"
		sum=$({ sha256sum 2>/dev/null || shasum -a 256; } <"$files/$name.tar.gz")
		echo "${sum%% *}  $name.tar.gz" >>"$files/checksums.txt"
	done
}

# start <name>: a new test with an empty home folder on Linux x86_64.
start() {
	test=$1
	home=$work/home
	rm -rf "$home"
	mkdir -p "$home" "$work/tmp" "$work/tools"
	program=$home/.local/bin/marshal
	system Linux x86_64 0
}

# system <uname -s> <uname -m> <1 under Rosetta>
system() {
	# shellcheck disable=SC2016 # the small program expands it
	printf '#!/bin/sh\ncase $1 in -s) echo %s ;; -m) echo %s ;; esac\n' "$1" "$2" >"$work/tools/uname"
	printf '#!/bin/sh\necho %s\n' "$3" >"$work/tools/sysctl"
	chmod +x "$work/tools/uname" "$work/tools/sysctl"
}

# run <expected exit code> [<variable>=<value>]...
run() {
	want=$1
	shift
	code=0
	env -u MARSHAL_VERSION -u MARSHAL_INSTALL_DIR HOME="$home" TMPDIR="$work/tmp" PATH="$work/tools:$PATH" \
		MARSHAL_TEST_ONLY_RELEASES="$releases" "$@" "${shell:-sh}" <"$script" >"$work/output" 2>&1 || code=$?
	[ "$code" = "$want" ] || problem "exit code $code, want $want"
	[ -z "$(ls -A "$work/tmp")" ] || problem "the temporary folder stays"
	for left in "$home"/.local/bin/.marshal.*; do
		[ ! -e "$left" ] || problem "$left stays"
	done
}

prints() { grep -qF -- "$1" "$work/output" || problem "the output does not have: $1"; }
installed() { [ "$("$program" 2>&1)" = "marshal v$1" ] || problem "the program is not $1"; }
nothing() { [ ! -e "$program" ] || problem "a program was installed"; }

mkdir "$work/github"
release 0.0.8
release 0.0.9
echo v0.0.9 >"$work/github/latest"
answers() {
	[ -e "$work/port" ] && curl --silent --noproxy '*' --max-time 5 --output /dev/null "http://127.0.0.1:$(cat "$work/port")/releases/latest"
}
python3 -X faulthandler "$root/test/fake_github.py" "$work/github" "$work/port" 2>"$work/server.log" &
server=$!
end=$(($(date +%s) + ${SERVER_SECONDS:-60}))
until answers; do
	if ! kill -0 "$server" 2>/dev/null || [ "$(date +%s)" -ge "$end" ]; then
		echo "the server does not start:" >&2
		kill -ABRT "$server" 2>/dev/null || : # Python then prints the line at which it waits
		wait "$server" 2>/dev/null || :
		server=
		cat "$work/server.log" >&2
		exit 1
	fi
	sleep 0.1
done
releases=http://127.0.0.1:$(cat "$work/port")/kLkA/marshal/releases

for shell in sh dash bash; do
	command -v "$shell" >/dev/null || continue
	start "a new installation with $shell"
	run 0
	installed "0.0.9, linux-amd64"
	prints "marshal v0.0.9 is installed"
	# shellcheck disable=SC2016 # this is the text
	prints 'export PATH="$HOME/.local/bin:$PATH"'
	prints "$program install"
	[ "$(find "$home" -type f)" = "$program" ] || problem "other files were written"
done
shell="sh"

while read -r name machine rosetta target; do
	start "the program for $name $machine, Rosetta $rosetta"
	system "$name" "$machine" "$rosetta"
	run 0
	installed "0.0.9, $target"
done <<'END'
Darwin arm64 0 darwin-arm64
Darwin x86_64 0 darwin-amd64
Darwin x86_64 1 darwin-arm64
Linux x86_64 0 linux-amd64
Linux aarch64 0 linux-arm64
END

for unknown in "FreeBSD amd64" "Linux riscv64" "MINGW64_NT-10.0 x86_64"; do
	start "no program for $unknown"
	system "${unknown% *}" "${unknown#* }" 0
	run 1
	nothing
	prints "there is no program for $unknown"
	prints "build it with Rust"
done

start "an update"
run 0 MARSHAL_VERSION=v0.0.8
installed "0.0.8, linux-amd64"
run 0 PATH="$work/tools:$home/.local/bin:$PATH"
installed "0.0.9, linux-amd64"
prints "marshal v0.0.8 was replaced by v0.0.9"
prints "  1. marshal install"
prints "reload button"
run 0
prints "already installed"

archive=$work/github/v0.0.9/marshal-0.0.9-linux-amd64.tar.gz
start "a wrong checksum"
run 0 MARSHAL_VERSION=0.0.8
cp "$archive" "$work/good"
echo more >>"$archive"
run 1
installed "0.0.8, linux-amd64"
prints "SHA-256 of marshal-0.0.9-linux-amd64.tar.gz is wrong"
rm "$program"
run 1
nothing
mv "$work/good" "$archive"

sums=$work/github/v0.0.9/checksums.txt
start "a file without a checksum"
cp "$sums" "$work/good"
grep -v linux-amd64 "$work/good" >"$sums"
run 1
nothing
prints "does not name"
rm "$sums"
run 1
nothing
prints "checksums.txt of v0.0.9 cannot be downloaded"
mv "$work/good" "$sums"

start "a missing file"
run 1 MARSHAL_VERSION=0.0.7
nothing
mv "$archive" "$work/good"
run 1
nothing
prints "marshal-0.0.9-linux-amd64.tar.gz of v0.0.9 cannot be downloaded"
mv "$work/good" "$archive"

start "another program with this name"
mkdir -p "$home/.local/bin"
printf '#!/bin/sh\necho other\n' >"$program"
chmod +x "$program"
run 1
[ "$("$program")" = other ] || problem "it was replaced"

start "wget without curl"
if command -v wget >/dev/null; then
	mkdir "$work/only"
	for tool in sh wget tar gzip mktemp awk sed grep tail tr cut cmp cat chmod mkdir mv rm sha256sum shasum openssl; do
		if path=$(command -v "$tool"); then ln -s "$path" "$work/only/$tool"; fi
	done
	run 0 PATH="$work/tools:$work/only"
	installed "0.0.9, linux-amd64"
	run 1 PATH="$work/tools:$work/only" MARSHAL_VERSION=0.0.7
else
	echo "skip $test: wget is not installed"
fi

whole=$script
script=$work/cut
last=$(($(wc -c <"$whole") - 5)) # the last line is "main"
for at in $(seq 1 211 "$last") "$last" $((last + 1)) $((last + 3)); do
	start "a script that was cut after $at bytes"
	head -c "$at" "$whole" >"$script"
	env HOME="$home" TMPDIR="$work/tmp" PATH="$work/tools:$PATH" MARSHAL_TEST_ONLY_RELEASES="$releases" \
		sh <"$script" >"$work/output" 2>&1 || :
	[ -z "$(ls -A "$home")" ] || problem "it wrote files"
done

[ "$failed" = 1 ] || echo ok
exit "$failed"
