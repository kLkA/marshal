#!/bin/sh
# Installs marshal, or updates it: https://github.com/kLkA/marshal
#
#   curl -fsSL https://raw.githubusercontent.com/kLkA/marshal/main/install.sh | sh
#
# It downloads the program of a release from GitHub, compares its SHA-256 with checksums.txt of the same release, and
# puts it into ~/.local/bin. It needs no sudo and changes no other file: no shell file and nothing of a browser.
#
#   MARSHAL_VERSION      the version to install, such as 0.0.5; the newest one by default
#   MARSHAL_INSTALL_DIR  the folder of the program, ~/.local/bin by default. The browser remembers the path of the
#                        program, so take a folder that stays.
#
# Everything is in functions, and the last line starts them. So a script that was cut on the way does nothing.

say() { printf '%s\n' "$*"; }

fail() {
	printf 'marshal was not installed: %s\n' "$1" >&2
	shift
	for line in "$@"; do printf '  %s\n' "$line" >&2; done
	exit 1
}

has() { command -v "$1" >/dev/null 2>&1; }

cleanup() {
	if [ -n "$staged" ]; then rm -f "$staged"; fi
	if [ -n "$tmp" ]; then rm -rf "$tmp"; fi
}

# without_program ends the script on a system that has no program in the releases.
without_program() {
	fail "there is no program for $1." \
		"The releases have programs for macOS and Linux, on arm64 and x86_64." \
		"For another processor, build it with Rust: https://github.com/kLkA/marshal/blob/main/docs/guide.md#building-with-rust"
}

find_target() {
	system=$(uname -s)
	machine=$(uname -m)
	case $system in
	Darwin) os=darwin ;;
	Linux) os=linux ;;
	*) without_program "$system $machine" ;;
	esac
	case $machine in
	arm64 | aarch64) arch=arm64 ;;
	x86_64 | amd64) arch=amd64 ;;
	*) without_program "$system $machine" ;;
	esac
	# A terminal that runs under Rosetta says x86_64 on an Apple processor.
	if [ "$os-$arch" = darwin-amd64 ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || :)" = 1 ]; then
		arch=arm64
	fi
	target=$os-$arch
}

# run_wget keeps the messages of wget. wget follows a redirect to any protocol, so the addresses are checked here.
run_wget() {
	if ! LC_ALL=C wget -S -T 30 "$@" 2>"$tmp/wget.log"; then
		tail -n 3 "$tmp/wget.log" >&2
		return 1
	fi
	if grep -qi 'certificate validation not implemented' "$tmp/wget.log"; then
		say "this wget does not check certificates; install curl" >&2
		return 1
	fi
	if [ "$protocol" = https ] && grep -qi '^ *location: *http:' "$tmp/wget.log"; then
		say "the server sent wget to an address without https" >&2
		return 1
	fi
}

# download <address> <file>
download() {
	if [ "$loader" = curl ]; then
		curl -fsSL --proto "=$protocol" --proto-redir "=$protocol" --tlsv1.2 --connect-timeout 30 -o "$2" "$1"
	else
		run_wget -O "$2" "$1"
	fi
}

# newest prints the tag of the newest release. GitHub redirects releases/latest to releases/tag/<tag>.
newest() {
	if [ "$loader" = curl ]; then
		address=$(curl -fsSLI --proto "=$protocol" --proto-redir "=$protocol" --tlsv1.2 --connect-timeout 30 \
			-o /dev/null -w '%{url_effective}' "$releases/latest") || return 1
	else
		run_wget --spider "$releases/latest" || return 1
		address=$(tr -d '\r' <"$tmp/wget.log" | sed -n 's/^ *[Ll]ocation: *\([^ ]*\).*/\1/p' | tail -n 1)
	fi
	case $address in
	*/releases/tag/*) say "${address##*/releases/tag/}" ;;
	*) return 1 ;;
	esac
}

sha256() {
	if has sha256sum; then
		sha256sum <"$1"
	elif has shasum; then
		shasum -a 256 <"$1"
	else
		openssl dgst -sha256 -r <"$1"
	fi | cut -d ' ' -f 1
}

# version_of prints the version of a marshal program, such as v0.0.2, and nothing for any other file.
version_of() {
	"$1" version 2>/dev/null </dev/null | sed -n '1s/^marshal \(v[0-9][^, ]*\), .*/\1/p' || :
}

main() {
	set -eu
	tmp=
	staged=
	trap cleanup EXIT
	trap 'exit 129' HUP
	trap 'exit 130' INT
	trap 'exit 143' TERM

	releases=https://github.com/kLkA/marshal/releases
	protocol=https
	# Only for test/install_test.sh: a server on this computer that plays GitHub.
	if [ -n "${MARSHAL_TEST_ONLY_RELEASES:-}" ]; then
		releases=$MARSHAL_TEST_ONLY_RELEASES
		protocol=http
		case $releases in
		*@*) fail "MARSHAL_TEST_ONLY_RELEASES must not have an @." ;;
		http://127.0.0.1:*) say "test: the files come from $releases" >&2 ;;
		*) fail "MARSHAL_TEST_ONLY_RELEASES is only for the tests and must start with http://127.0.0.1:" ;;
		esac
	fi

	find_target
	if has curl; then
		loader=curl
	elif has wget; then
		loader=wget
	else
		fail "curl or wget is needed for the download."
	fi
	for tool in tar mktemp; do
		has "$tool" || fail "$tool is needed."
	done
	has sha256sum || has shasum || has openssl ||
		fail "sha256sum, shasum or openssl is needed to check the download."

	dir=${MARSHAL_INSTALL_DIR:-}
	if [ -z "$dir" ]; then
		[ -n "${HOME:-}" ] || fail "HOME is not set. Name the folder of the program in MARSHAL_INSTALL_DIR."
		dir=$HOME/.local/bin
	fi
	case $dir in
	/*) ;;
	*) fail "MARSHAL_INSTALL_DIR must be a full path that starts with /, and it is $dir" ;;
	esac
	dir=${dir%/}
	program=$dir/marshal

	old=
	if [ -d "$program" ]; then
		fail "$program is a folder."
	elif [ -e "$program" ]; then
		old=$(version_of "$program")
		[ -n "$old" ] || fail "$program exists, and it does not answer like this marshal." \
			"Move it away, or name another folder in MARSHAL_INSTALL_DIR."
	fi

	tmp=$(mktemp -d "${TMPDIR:-/tmp}/marshal.XXXXXX") || fail "a temporary folder cannot be made."

	version=${MARSHAL_VERSION:-}
	if [ -z "$version" ]; then
		version=$(newest) || fail "the newest release was not found at $releases/latest"
	fi
	version=${version#v}
	case $version in
	*[!0-9A-Za-z.-]*) fail "this is not a version: $version" ;;
	[0-9]*) ;;
	*) fail "this is not a version: $version" ;;
	esac

	name=marshal-$version-$target
	files=$releases/download/v$version
	say "downloading $files/$name.tar.gz"
	for file in checksums.txt "$name.tar.gz"; do
		download "$files/$file" "$tmp/$file" || fail "$file of v$version cannot be downloaded." \
			"The releases and their files: https://github.com/kLkA/marshal/releases"
	done

	want=$(awk -v file="$name.tar.gz" '$2 == file || $2 == "*" file { print $1 }' "$tmp/checksums.txt")
	[ -n "$want" ] || fail "checksums.txt of v$version does not name $name.tar.gz."
	got=$(sha256 "$tmp/$name.tar.gz")
	[ "$got" = "$want" ] || fail "the SHA-256 of $name.tar.gz is wrong, so the file was not used." \
		"expected: $want" "received: $got"

	tar -xzf "$tmp/$name.tar.gz" -C "$tmp" "$name/marshal" || fail "$name.tar.gz cannot be opened."

	# The new program waits beside the old one, so that the last step is one rename.
	mkdir -p "$dir" || fail "the folder $dir cannot be made."
	staged=$(mktemp "$dir/.marshal.XXXXXX") ||
		fail "you cannot write to $dir. Name another folder in MARSHAL_INSTALL_DIR."
	cat "$tmp/$name/marshal" >"$staged" || fail "the program cannot be written to $dir."
	chmod 755 "$staged"
	new=$(version_of "$staged")
	[ "$new" = "v$version" ] || fail "the program of v$version does not run on this computer ($target)."

	same=
	if [ -n "$old" ] && cmp -s "$staged" "$program"; then
		same=yes
	else
		mv -f "$staged" "$program" || fail "$program cannot be replaced."
		staged=
	fi
	report
}

report() {
	command=marshal
	first=
	case ":${PATH:-}:" in
	*":$dir:"*)
		first=$(command -v marshal || :)
		[ "$first" = "$program" ] || command=$program
		;;
	*) command=$program ;;
	esac

	if [ -n "$same" ]; then
		say "marshal $new is already installed, nothing was changed: $program"
	elif [ -n "$old" ]; then
		say "marshal $old was replaced by $new: $program"
	else
		say "marshal $new is installed: $program"
	fi

	if [ "$command" != marshal ] && [ -n "$first" ]; then
		say ""
		say "Your terminal finds another marshal first: $first"
		say "Remove that one, or put $dir before it in your PATH."
	elif [ "$command" != marshal ]; then
		say ""
		say "$dir is not in your PATH. Add this line to ~/.zshrc or ~/.bashrc, then open a new terminal:"
		if [ "$dir" = "${HOME:-}/.local/bin" ]; then
			# shellcheck disable=SC2016 # the shell of the person expands it
			say '  export PATH="$HOME/.local/bin:$PATH"'
		else
			say "  export PATH=\"$dir:\$PATH\""
		fi
	fi

	say ""
	if [ -n "$same" ]; then
		say "next: $command doctor"
		say "  It checks the extension and the browsers, and names the next step."
	elif [ -n "$old" ]; then
		say "next: each version has its own extension, and the browser keeps the old one until you reload it."
		say "  1. $command install"
		say "  2. open chrome://extensions and click the reload button of marshal, in each profile"
	else
		say "next: start your browser once, then run"
		say "  $command install"
		say "  It writes the extension, registers the program in your browsers and says how to load the extension."
	fi
	say ""
	say "to remove it: $command uninstall, then rm \"$program\""
}

main
