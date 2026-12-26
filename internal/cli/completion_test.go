package cli

import (
	"strings"
	"testing"

	"github.com/klka/marshal/internal/completion"
	"github.com/klka/marshal/internal/completion/completiontest"
)

func TestCompletion(t *testing.T) {
	ask := func(args ...string) (int, string, string) {
		got := run(t, only(demo()), "", args...)
		return got.code, got.stdout, got.stderr
	}
	for _, shell := range completion.Shells {
		t.Run(shell, func(t *testing.T) {
			code, script, errs := ask("completion", shell)
			if code != 0 || errs != "" {
				t.Fatalf("exit code %d: %s", code, errs)
			}
			for _, c := range []struct{ line, want string }{
				{"", "close completion doctor group groups help install move open profiles reload sync tabs uninstall unpin version"},
				{"un", "uninstall unpin"},
				{"tabs --", "--help --json --match --profile"},
				{"open --group News --color p", "pink purple"},
				{"install --browser b", "brave"},
				{"close ", ""},
				{"completion ", "bash fish zsh"},
			} {
				if got := completiontest.Words(t, shell, script, strings.Split("marshal "+c.line, " ")...); strings.Join(got, " ") != c.want {
					t.Errorf("%q: %q, want %q", c.line, got, c.want)
				}
			}
		})
	}
	for args, code := range map[string]int{
		"completion":          2,
		"completion tcsh":     2,
		"completion bash zsh": 2,
		"completion --help":   0,
	} {
		if got, out, errs := ask(strings.Fields(args)...); got != code || (code == 0) != (errs == "") || (code == 0) != (out != "") {
			t.Errorf("%s: exit code %d, want %d\n%s%s", args, got, code, out, errs)
		}
	}
}
