package completion_test

import (
	"flag"
	"os"
	"slices"
	"strings"
	"testing"

	"github.com/klka/marshal/internal/completion"
	"github.com/klka/marshal/internal/completion/completiontest"
)

func commands() []completion.Command {
	flags := func(define func(*flag.FlagSet), words map[string][]string) []completion.Flag {
		fs := flag.NewFlagSet("", flag.ContinueOnError)
		define(fs)
		return completion.Flags(fs, words)
	}
	return []completion.Command{
		{Name: "show", Help: "read a thing: it's `here` and costs $5", Flags: flags(func(fs *flag.FlagSet) {
			fs.Bool("json", false, "print \"JSON\"")
			fs.String("format", "", "form of the output")
			fs.String("name", "", "a name")
			fs.String("rules", "", "read the rules from this `file`")
			fs.String("o", "", "file for the output")
		}, map[string][]string{"format": {"text", "json"}})},
		{Name: "plan send", Help: "plan a message"},
		{Name: "plan set", Help: "plan a set"},
		{Name: "check", File: true},
		{Name: "completion", Words: completion.Shells},
	}
}

func TestWords(t *testing.T) {
	t.Chdir(t.TempDir())
	if err := os.WriteFile("rules one.yaml", nil, 0o600); err != nil {
		t.Fatal(err)
	}
	root := []completion.Flag{{Name: "version"}, {Name: "timeout", Value: true}}
	for _, shell := range completion.Shells {
		t.Run(shell, func(t *testing.T) {
			script, err := completion.Script(shell, "my-tool", root, commands())
			if err != nil {
				t.Fatal(err)
			}
			for _, c := range []struct{ line, want string }{
				{"|", "check completion help plan show"},
				{"p|", "plan"},
				{"--v|", "--version"},
				{"-|", "--help --timeout --version"},
				{"plan|", "plan"},
				{"plan |", "send set"},
				{"plan se|", "send set"},
				{"plan --help sen|", "send"},
				{"help |", "check completion help plan show"},
				{"help plan s|", "send set"},
				{"--timeout 5s pl|", "plan"},
				{"--timeout |", ""},
				{"show --|", "--format --help --json --name --rules"},
				{"show --name plan --j|", "--json"},
				{"show --format |", "json text"},
				{"show --format j|", "json"},
				{"show --name |", ""},
				{"show 7 |", ""},
				{"show --rules ru|", "rules one.yaml"},
				{"show -o ru|", "rules one.yaml"},
				{"plan send --|", "--help"},
				{"check ru|", "rules one.yaml"},
				{"check --|", "--help"},
				{"completion |", "bash fish zsh"},
				{"nothing |", "check completion help plan show"},
			} {
				line, _ := strings.CutSuffix("my-tool "+c.line, "|")
				got := completiontest.Words(t, shell, script, strings.Split(line, " ")...)
				if shell == "fish" { // fish also offers the short flags at a single hyphen
					got = slices.DeleteFunc(got, func(w string) bool { return len(w) == 2 && w[0] == '-' })
				}
				if strings.Join(got, " ") != c.want {
					t.Errorf("%s: %q, want %q", c.line, got, c.want)
				}
			}
			if shell == "bash" { // it cuts a word at "="
				if got := completiontest.Words(t, shell, script, "my-tool", "show", "--format", "=", "te"); !slices.Equal(got, []string{"text"}) {
					t.Errorf("--format=te: %q", got)
				}
				if got := completiontest.Words(t, shell, script, "my-tool", "--timeout", "=", "5s", "pl"); !slices.Equal(got, []string{"plan"}) {
					t.Errorf("--timeout=5s pl: %q", got)
				}
			}
		})
	}
}

func TestUnknownShell(t *testing.T) {
	if s, err := completion.Script("tcsh", "my-tool", nil, commands()); err == nil || s != "" {
		t.Error("tcsh has a script")
	}
}
