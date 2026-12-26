package main

import (
	"encoding/json"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/browsertest"
	"github.com/klka/marshal/internal/host"
)

const (
	useCasesPath = "../../docs/use-cases.md"
	prompt       = "$ "
)

// transcript is one command of the page and the output that the page shows.
type transcript struct{ command, output string }

func transcripts(section string) []transcript {
	var found []transcript
	for _, block := range regexp.MustCompile("(?ms)^```console\n(.*?)^```$").FindAllStringSubmatch(section, -1) {
		for _, part := range strings.Split("\n"+block[1], "\n"+prompt)[1:] {
			command, output, _ := strings.Cut(part, "\n")
			found = append(found, transcript{command, strings.TrimSuffix(output, "\n")})
		}
	}
	return found
}

// setTheScene makes the browser and the files that a section starts with: the output of its first
// "marshal tabs" are the tabs, "marshal profiles" the profiles, "cat" a file, and the yaml block the rules.
func (m *machine) setTheScene(section string, commands []transcript) {
	m.t.Helper()
	write := func(path, content string) {
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			m.t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(content), 0o600); err != nil {
			m.t.Fatal(err)
		}
	}
	if rules := regexp.MustCompile("(?ms)^```yaml\n(.*?)^```$").FindStringSubmatch(section); rules != nil {
		write(filepath.Join(m.home, ".config", "marshal", "rules.yaml"), rules[1])
	}
	state := marshal.State{
		LastWindowID: 1,
		Tabs:         []marshal.Tab{{ID: 1, WindowID: 1, GroupID: marshal.NoGroup, URL: "https://start.example.com/"}},
	}
	names := map[string]string{"5f0c2d9a71b3e846": ""}
	written := false
	for _, c := range commands {
		switch {
		case c.command == "marshal tabs" && state.Tabs[0].ID == 1:
			state = stateFrom(m.t, c.output)
		case c.command == "marshal profiles":
			clear(names)
			for line := range strings.SplitSeq(c.output, "\n") {
				columns := strings.Split(line, "\t")
				names[columns[1]] = columns[0]
			}
		// A file that a command before has written is not part of the scene.
		case strings.Contains(c.command, " > "):
			written = true
		case strings.HasPrefix(c.command, "cat ") && !written:
			write(filepath.Join(m.home, strings.TrimPrefix(c.command, "cat ")), c.output+"\n")
		}
	}
	for id, name := range names {
		browser := browsertest.New(id, state)
		browser.Hello.Name = name
		m.connect(browser)
	}
	m.waitForProfiles(len(names))
}

func stateFrom(t *testing.T, output string) marshal.State {
	t.Helper()
	state := marshal.State{LastWindowID: 1}
	groups := map[string]int{"": marshal.NoGroup}
	for index, line := range strings.Split(output, "\n") {
		columns := strings.Split(line, "\t")
		id, err := strconv.Atoi(columns[0])
		if err != nil {
			t.Fatal(err)
		}
		window, err := strconv.Atoi(columns[1])
		if err != nil {
			t.Fatal(err)
		}
		if _, known := groups[columns[2]]; !known {
			groups[columns[2]] = 500 + index
			state.Groups = append(state.Groups, marshal.Group{ID: 500 + index, WindowID: window, Title: columns[2], Color: "grey"})
		}
		state.Tabs = append(state.Tabs, marshal.Tab{ID: id, WindowID: window, Index: index, GroupID: groups[columns[2]], URL: columns[3]})
	}
	return state
}

// connect runs a host for a fake browser, on the sockets of this machine.
func (m *machine) connect(browser *browsertest.Browser) {
	extensionIn, hostOut := io.Pipe()
	hostIn, extensionOut := io.Pipe()
	ended := make(chan error, 1)
	go func() {
		ended <- host.Run(hostIn, hostOut, marshal.Sockets{Dir: filepath.Join(m.config, "marshal", "run")})
	}()
	go func() {
		for {
			frame, err := host.ReadFrame(extensionIn)
			if err != nil {
				return
			}
			var request marshal.Request
			_ = json.Unmarshal(frame, &request)
			answer, _ := json.Marshal(browser.Answer(request))
			if host.WriteFrame(extensionOut, answer) != nil {
				return
			}
		}
	}()
	m.t.Cleanup(func() {
		_ = extensionOut.Close()
		select {
		case err := <-ended:
			if err != nil {
				m.t.Error(err)
			}
		case <-time.After(5 * time.Second):
			m.t.Error("the host did not end")
		}
		_ = extensionIn.Close()
	})
}

func TestUseCases(t *testing.T) {
	content, err := os.ReadFile(useCasesPath)
	if err != nil {
		t.Fatal(err)
	}
	program := newMachine(t).program
	sections := strings.Split(string(content), "\n## ")[1:]
	for _, section := range sections {
		title, _, _ := strings.Cut(section, "\n")
		t.Run(title, func(t *testing.T) {
			m := newHome(t)
			m.program = program
			commands := transcripts(section)
			if len(commands) < 3 {
				t.Fatalf("only %d commands were found", len(commands))
			}
			m.setTheScene(section, commands)
			for _, c := range commands {
				shell := m.command("sh", "-c", c.command)
				shell.Dir = m.home
				shell.Env = append(shell.Env, "PATH="+filepath.Dir(program)+":"+os.Getenv("PATH"))
				output, _ := shell.CombinedOutput()
				if got := strings.TrimSuffix(string(output), "\n"); got != c.output {
					t.Errorf("$ %s\ngot:\n%s\npage:\n%s", c.command, got, c.output)
				}
			}
		})
	}
	checkLinks(t, string(content), sections)
}

// checkLinks compares the links of the README and of the page itself with the titles.
func checkLinks(t *testing.T, page string, sections []string) {
	t.Helper()
	readme, err := os.ReadFile("../../README.md")
	if err != nil {
		t.Fatal(err)
	}
	for _, section := range sections {
		title, _, _ := strings.Cut(section, "\n")
		anchor := "#" + strings.ReplaceAll(strings.ToLower(title), " ", "-") + ")"
		if !strings.Contains(string(readme), "(docs/use-cases.md"+anchor) {
			t.Errorf("the README has no link to %q", title)
		}
		if !strings.Contains(page, "("+anchor) {
			t.Errorf("the list at the top has no link to %q", title)
		}
	}
	if links := strings.Count(string(readme), "(docs/use-cases.md#"); links != len(sections) {
		t.Errorf("the README has %d links to %d use cases", links, len(sections))
	}
}
