package cli

import (
	"bytes"
	"context"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"testing"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/browsertest"
	"github.com/klka/marshal/internal/extension"
	"github.com/klka/marshal/internal/setup"
)

const docsHome = "/home/ada"

func readDoc(t *testing.T, path ...string) string {
	t.Helper()
	content, err := os.ReadFile(filepath.Join(append([]string{"..", ".."}, path...)...))
	if err != nil {
		t.Fatal(err)
	}
	return string(content)
}

// blocks returns the code blocks of a language. A block in a list loses its indentation.
func blocks(markdown, language string) []string {
	var found []string
	pattern := regexp.MustCompile("(?ms)^( *)```" + language + "\n(.*?)^ *```$")
	for _, match := range pattern.FindAllStringSubmatch(markdown, -1) {
		found = append(found, regexp.MustCompile("(?m)^"+match[1]).ReplaceAllString(match[2], ""))
	}
	return found
}

// docsComputer is the computer of the documents: Chrome with eight tabs, and the example rules.
func docsComputer(t *testing.T) (*App, *bytes.Buffer, string) {
	t.Helper()
	state := marshal.State{LastWindowID: 1, Groups: []marshal.Group{{ID: 11, WindowID: 1, Title: "keep: reading", Color: "grey"}}}
	for i, url := range []string{
		"https://docs.example.com/guide/install", "https://code.example.com/acme/site/pull/12", "https://news.example.com/today",
		"https://blog.example.com/long-article", "https://ci.example.com/acme/site/runs/481",
		"https://code.example.com/acme/site/pull/12#comment-3", "https://mail.example.com/inbox", "https://docs.example.com/api/tabs",
	} {
		tab := marshal.Tab{ID: 101 + i, WindowID: 1, Index: i, GroupID: marshal.NoGroup, URL: url}
		if tab.ID == 104 {
			tab.GroupID = 11
		}
		state.Tabs = append(state.Tabs, tab)
	}
	home := t.TempDir()
	config := filepath.Join(home, ".config")
	rulesPath := filepath.Join(config, "marshal", "rules.yaml")
	profiles := filepath.Join(config, "google-chrome", "Local State")
	for _, path := range []string{profiles, rulesPath} {
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.WriteFile(profiles, nil, 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(rulesPath, []byte(readDoc(t, "examples", "rules.yaml")), 0o600); err != nil {
		t.Fatal(err)
	}
	var output bytes.Buffer
	return &App{
		Transport: browsertest.Transport{"1": browsertest.New("5f0c2d9a71b3e846", state)},
		Paths: setup.Paths{OS: "linux", ConfigDir: config, Binary: filepath.Join(home, ".local", "bin", "marshal"),
			SocketDir: filepath.Join(config, "marshal", "run")},
		Build: Build{Version: "v" + extension.Version()}, RulesPath: rulesPath, Stdout: &output, Stderr: &output,
	}, &output, home
}

// arguments splits a command line of the docs. Only double quotes are used there.
func arguments(line string) []string {
	var args []string
	for _, match := range regexp.MustCompile(`"([^"]*)"|(\S+)`).FindAllStringSubmatch(line, -1) {
		args = append(args, match[1]+match[2])
	}
	return args[1:]
}

func TestREADMETranscripts(t *testing.T) {
	commands := 0
	for _, path := range [][]string{{"README.md"}, {"docs", "commands.md"}, {"docs", "rules.md"}} {
		commands += transcripts(t, path)
	}
	if commands < 15 {
		t.Errorf("only %d commands were found", commands)
	}
}

// copyRules is the step of the README that makes the first rules file.
const copyRules = "cp -n examples/rules.yaml ~/.config/marshal/rules.yaml"

// transcripts runs the console blocks of a page one after the other on a new computer. When the page has the step
// that copies the rules, there is no rules file before it.
func transcripts(t *testing.T, path []string) int {
	t.Helper()
	app, output, home := docsComputer(t)
	page := readDoc(t, path...)
	if strings.Contains(page, copyRules) {
		if err := os.Remove(app.RulesPath); err != nil {
			t.Fatal(err)
		}
	}
	commands := 0
	for _, block := range blocks(page, "(?:console|sh)") {
		if strings.Contains(block, copyRules) {
			if err := os.WriteFile(app.RulesPath, []byte(readDoc(t, "examples", "rules.yaml")), 0o600); err != nil {
				t.Fatal(err)
			}
		}
		for _, part := range strings.Split("\n"+block, "\n$ ")[1:] {
			line, want, _ := strings.Cut(part, "\n")
			output.Reset()
			app.Run(context.Background(), arguments(line))
			got := strings.ReplaceAll(output.String(), home, docsHome)
			if strings.TrimSpace(got) != strings.TrimSpace(want) {
				t.Errorf("%v: $ %s\ngot:\n%s\nthe page:\n%s", path, line, got, want)
			}
			commands++
		}
	}
	return commands
}

// Each command of a sh block runs on a new computer and must succeed.
func TestShellBlocks(t *testing.T) {
	commands := 0
	for _, path := range [][]string{{"README.md"}, {"docs", "commands.md"}, {"docs", "rules.md"}, {"docs", "library.md"}, {"CONTRIBUTING.md"}, {"SECURITY.md"}, {"skills", "marshal", "SKILL.md"}} {
		for _, block := range blocks(readDoc(t, path...), "sh") {
			for line := range strings.SplitSeq(block, "\n") {
				if !strings.HasPrefix(line, "marshal ") {
					continue
				}
				app, output, _ := docsComputer(t)
				if code := app.Run(context.Background(), arguments(line)); code != ExitOK {
					t.Errorf("%v: %s: exit %d: %s", path, line, code, output)
				}
				commands++
			}
		}
	}
	if commands < 10 {
		t.Errorf("only %d commands were found", commands)
	}
}

// The version stands in the manifest of the extension, and the program reads it there. The other files cannot, so
// this test holds them together. A plugin is updated only when its version changes.
func TestOneVersion(t *testing.T) {
	version := extension.Version()
	for path, want := range map[string]string{
		"CHANGELOG.md":               "# Changelog\n\n## " + version + " - ",
		"README.md":                  "marshal v" + version + ", protocol ",
		"skills/marshal/SKILL.md":    "needs `marshal` v" + version + " or later",
		".claude-plugin/plugin.json": `"version": "` + version + `"`,
		"plugin.json":                `"version": "` + version + `"`,
	} {
		if !strings.Contains(readDoc(t, filepath.FromSlash(path)), want) {
			t.Errorf("%s does not have %q", path, want)
		}
	}
	for _, path := range []string{".claude-plugin/marketplace.json", ".agents/plugins/marketplace.json"} {
		if strings.Contains(readDoc(t, filepath.FromSlash(path)), `"version"`) {
			t.Errorf("%s has a version of its own", path)
		}
	}
}

func TestTheTableListsEveryCommand(t *testing.T) {
	table := readDoc(t, "docs", "commands.md")
	for _, command := range commands() {
		for _, form := range command.forms {
			if !strings.Contains(table, "\n| `"+form+"` |") {
				t.Errorf("the table of commands has no line for %q", form)
			}
		}
	}
	browsers := readDoc(t, "docs", "browsers.md")
	for _, name := range setup.BrowserNames() {
		if !strings.Contains(browsers, "| `"+name+"` |") {
			t.Errorf("the table of browsers has no line for %q", name)
		}
	}
}

func TestTheLibraryPageShowsTheExample(t *testing.T) {
	_, code, _ := strings.Cut(readDoc(t, "examples", "library", "main.go"), "\n")
	if found := blocks(readDoc(t, "docs", "library.md"), "go"); len(found) != 1 || found[0] != code {
		t.Error("the Go block of docs/library.md and examples/library/main.go differ")
	}
}
