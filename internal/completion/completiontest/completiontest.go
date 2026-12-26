// Package completiontest asks a real shell for the words of a completion script.
package completiontest

import (
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

const bash = `source "$1"; shift
COMP_WORDS=("$@"); COMP_CWORD=$(($# - 1))
$(complete -p "$1" | sed 's/.*-F \([^ ]*\).*/\1/')
[[ ${#COMPREPLY[@]} -eq 0 ]] || printf '%s\n' "${COMPREPLY[@]}"`

// The functions of the completion system print their words here, so that no terminal is needed.
const zsh = `compdef() { function=$1 }
_describe() { [[ $1 == -o ]] && shift; local item; for item in "${(@P)2}"; do item=${item%%:*}; [[ $item == ${words[CURRENT]}* ]] && print -r -- $item; done }
_files() { local file; for file in ${words[CURRENT]}*(N); do print -r -- $file; done }
_message() { }
source "$1"; shift
words=("$@"); CURRENT=$#
$function; true`

const fish = `source $argv[1]; complete -C (string join ' ' -- $argv[2..-1]) | string split -f1 \t; true`

// required is set in CI, where all shells are installed.
const required = "REQUIRE_SHELLS"

// Words returns the sorted words that the shell offers for the last one of line. When the shell is not
// installed, the test is skipped, and with REQUIRE_SHELLS=1 it fails.
func Words(t *testing.T, shell, script string, line ...string) []string {
	t.Helper()
	path, err := exec.LookPath(shell)
	if err != nil {
		if os.Getenv(required) != "" {
			t.Fatal(err)
		}
		t.Skipf("%s is not installed", shell)
	}
	file := filepath.Join(t.TempDir(), "script")
	if err := os.WriteFile(file, []byte(script), 0o600); err != nil {
		t.Fatal(err)
	}
	args := map[string][]string{
		"bash": {"--noprofile", "--norc", "-c", bash, "bash"},
		"zsh":  {"-f", "-c", zsh, "zsh"},
		"fish": {"--no-config", "-c", fish},
	}[shell]
	cmd := exec.Command(path, append(append(args, file), line...)...)
	var errs strings.Builder
	cmd.Stderr = &errs
	out, err := cmd.Output()
	if err != nil || errs.Len() > 0 {
		t.Fatalf("%s %q: %v\n%s", shell, line, err, errs.String())
	}
	words := strings.Split(strings.TrimSuffix(string(out), "\n"), "\n")
	if len(out) == 0 {
		words = nil
	}
	slices.Sort(words)
	return words
}
