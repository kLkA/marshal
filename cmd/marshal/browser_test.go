package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"runtime"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/browsertest"
	"github.com/klka/marshal/internal/extension"
)

// browserEnv names a Chromium or Chrome for Testing binary. Google Chrome does not load an extension from
// the command line. Without the variable the test is skipped.
const browserEnv = "MARSHAL_TEST_BROWSER"

// machine is a scratch home with its own program, configuration and browser profiles.
type machine struct {
	t       *testing.T
	home    string
	config  string
	program string
}

// newMachine makes a scratch home and builds the program into it.
func newMachine(t *testing.T) *machine {
	t.Helper()
	m := newHome(t)
	m.program = filepath.Join(m.home, "marshal")
	if output, err := exec.Command("go", "build", "-o", m.program, ".").CombinedOutput(); err != nil {
		t.Fatalf("%v: %s", err, output)
	}
	return m
}

// newHome makes a scratch home without a program.
func newHome(t *testing.T) *machine {
	t.Helper()
	// A unix socket path is limited to about 100 bytes, so t.TempDir is too long.
	home, err := os.MkdirTemp("/tmp", "marshal")
	if err != nil {
		t.Fatal(err)
	}
	if home, err = filepath.EvalSymlinks(home); err != nil {
		t.Fatal(err)
	}
	// The browser can write for a moment after it was stopped.
	t.Cleanup(func() {
		for range 20 {
			if os.RemoveAll(home) == nil {
				return
			}
			time.Sleep(100 * time.Millisecond)
		}
	})
	m := &machine{t: t, home: home, config: filepath.Join(home, ".config")}
	if runtime.GOOS == "darwin" {
		m.config = filepath.Join(home, "Library", "Application Support")
	}
	return m
}

func (m *machine) command(name string, args ...string) *exec.Cmd {
	command := exec.Command(name, args...)
	command.Env = append(slices.DeleteFunc(os.Environ(), func(entry string) bool {
		return strings.HasPrefix(entry, "HOME=") || strings.HasPrefix(entry, "XDG_")
	}), "HOME="+m.home)
	return command
}

// try runs the program and returns its output and the exit code.
func (m *machine) try(args ...string) (string, int) {
	m.t.Helper()
	command := m.command(m.program, args...)
	output, err := command.CombinedOutput()
	if command.ProcessState == nil {
		m.t.Fatal(err)
	}
	return string(output), command.ProcessState.ExitCode()
}

func (m *machine) run(args ...string) string {
	m.t.Helper()
	output, code := m.try(args...)
	if code != 0 {
		m.t.Fatalf("marshal %v: exit %d: %s", args, code, output)
	}
	return output
}

// start runs a browser with its own profile folder and the extension from its installed folder.
func (m *machine) start(browser, profile, pages string) (stop func()) {
	m.t.Helper()
	return m.launch(browser, profile, filepath.Join(m.config, "marshal", "extension"), pages, "about:blank")
}

// launch runs a browser until the test ends. Every host name leads to the local pages.
func (m *machine) launch(browser, profile, extensionDir, pages, page string) (stop func()) {
	m.t.Helper()
	command := m.command(browser, "--headless=new", "--user-data-dir="+filepath.Join(m.config, profile),
		"--load-extension="+extensionDir,
		"--disable-features=DisableLoadExtensionCommandLineSwitch,LocalNetworkAccessChecks", "--no-first-run", "--no-default-browser-check",
		"--use-mock-keychain", "--password-store=basic", "--disable-background-networking",
		"--host-resolver-rules=MAP * "+pages, page)
	if err := command.Start(); err != nil {
		m.t.Fatal(err)
	}
	stop = sync.OnceFunc(func() {
		_ = command.Process.Signal(os.Interrupt)
		_ = command.Wait()
	})
	m.t.Cleanup(stop)
	return stop
}

func (m *machine) waitForProfiles(count int) []marshal.Profile {
	m.t.Helper()
	var output string
	for deadline := time.Now().Add(20 * time.Second); time.Now().Before(deadline); time.Sleep(100 * time.Millisecond) {
		var code int
		var profiles []marshal.Profile
		output, code = m.try("profiles", "--json")
		if code == 0 && json.Unmarshal([]byte(output), &profiles) == nil && len(profiles) == count {
			return profiles
		}
	}
	m.t.Fatalf("%d profiles did not connect: %s", count, output)
	return nil
}

func (m *machine) tabs(profile string) []marshal.Tab {
	m.t.Helper()
	var tabs []marshal.Tab
	if err := json.Unmarshal([]byte(m.run("tabs", "--profile", profile, "--json")), &tabs); err != nil {
		m.t.Fatal(err)
	}
	return tabs
}

func idOf(t *testing.T, tabs []marshal.Tab, url string) string {
	t.Helper()
	for _, tab := range tabs {
		if tab.URL == url {
			return fmt.Sprint(tab.ID)
		}
	}
	t.Fatalf("no tab with %s in %+v", url, tabs)
	return ""
}

func TestWithABrowser(t *testing.T) {
	browser := os.Getenv(browserEnv)
	if browser == "" {
		t.Skipf("%s is not set", browserEnv)
	}
	pages := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		fmt.Fprint(w, "<title>page</title>")
	}))
	t.Cleanup(pages.Close)
	m := newMachine(t)
	data := map[string]string{"darwin": "Chromium", "linux": "chromium"}[runtime.GOOS]

	m.run("install", "--browser", "chromium")
	m.start(browser, data, strings.TrimPrefix(pages.URL, "http://"))
	first := m.waitForProfiles(1)[0].ID
	if output, code := m.try("doctor"); code != 0 {
		t.Fatalf("doctor: exit %d: %s", code, output)
	}

	rules := filepath.Join(m.home, ".config", "marshal", "rules.yaml")
	if err := os.MkdirAll(filepath.Dir(rules), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(rules, []byte(`
protected: ["keep:"]
groups:
  - {name: Reviews, color: blue, match: ["code.example.com/**"]}
  - {name: Docs, color: green, match: ["docs.example.com/**"]}
`), 0o600); err != nil {
		t.Fatal(err)
	}

	// Tabs from the left: notes(mail docs/1 news), keep(read/1 read/2), docs/2, code/1, code/1#a, docs/1.
	m.run("open", "--group", "notes", "http://mail.example.com/", "http://docs.example.com/1", "http://news.example.com/")
	m.run("open", "--group", "keep: reading", "http://read.example.com/1", "http://read.example.com/2")
	for i, page := range []string{"http://docs.example.com/2", "http://code.example.com/1", "http://code.example.com/1#a", "http://docs.example.com/3"} {
		m.run("open", "--group", fmt.Sprint("single ", i), page)
	}
	var opened struct {
		Tabs []struct {
			TabID int `json:"tab_id"`
		} `json:"tabs"`
	}
	if err := json.Unmarshal([]byte(m.run("open", "--json", "--group", "late", "http://late.example.com/")), &opened); err != nil {
		t.Fatal(err)
	}
	if got := idOf(t, m.tabs(first), "http://late.example.com/"); got != fmt.Sprint(opened.Tabs[0].TabID) {
		t.Errorf("open answered with the tab %d, the browser has %s", opened.Tabs[0].TabID, got)
	}

	kept := func() []int {
		var ids []int
		for _, tab := range m.tabs(first) {
			if strings.Contains(tab.URL, "read.example.com") {
				ids = append(ids, tab.ID, tab.GroupID)
			}
		}
		return ids
	}
	before := kept()
	for _, args := range [][]string{
		{"close", fmt.Sprint(before[0])},
		{"open", "--group", "keep: reading", "http://read.example.com/3"},
		{"close", "--match", "read.example.com/**", "--yes"},
	} {
		if output, code := m.try(args...); code != 3 {
			t.Errorf("%v: exit %d: %s", args, code, output)
		}
	}

	preview := m.run("sync", "--dry-run")
	done := m.run("sync")
	if !strings.HasSuffix(preview, strings.TrimSpace(done)+" (dry run)\n") || !strings.HasPrefix(done, "closed 1, grouped 4,") {
		t.Errorf("the dry run said %q, sync did %q", preview, done)
	}
	if again := m.run("sync"); again != "closed 0, grouped 0, moved 0\n" {
		t.Errorf("the second sync did %q\n%s", again, m.run("groups"))
	}
	if after := kept(); !slices.Equal(before, after) || len(before) != 4 {
		t.Errorf("the protected group was %v and is %v", before, after)
	}
	var strip []string
	for _, tab := range m.tabs(first) {
		strip = append(strip, strings.TrimPrefix(tab.URL, "http://"))
	}
	t.Logf("tab strip after sync: %v", strip)

	news := idOf(t, m.tabs(first), "http://news.example.com/")
	m.run("group", "News", news)
	m.run("move", news, "0")
	m.run("reload", news)
	m.run("close", news)

	// The browser refuses this address. The answer still has the tab that was opened before.
	output, code := m.try("open", "--group", "Partial", "http://one.example.com/", "javascript:void(0)", "http://three.example.com/")
	if code != 1 || !strings.Contains(output, "\nopened 1, reloaded 0\n") || !strings.Contains(output, "step 1 (open) failed") {
		t.Errorf("a refused address: exit %d: %s", code, output)
	}

	// A second profile: the command makes no choice.
	other := filepath.Join(m.config, "Other", "NativeMessagingHosts")
	if err := os.MkdirAll(other, 0o755); err != nil {
		t.Fatal(err)
	}
	manifest, err := os.ReadFile(filepath.Join(m.config, data, "NativeMessagingHosts", "io.github.klka.marshal.json"))
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(other, "io.github.klka.marshal.json"), manifest, 0o600); err != nil {
		t.Fatal(err)
	}
	stopOther := m.start(browser, "Other", strings.TrimPrefix(pages.URL, "http://"))
	m.waitForProfiles(2)
	if output, code := m.try("tabs"); code != 4 || !strings.Contains(output, first) {
		t.Errorf("two profiles: exit %d: %s", code, output)
	}
	if len(m.tabs(first)) < 5 {
		t.Error("the first profile cannot be chosen by its id")
	}
	// A restart keeps the id. A copy of the profile has the same one, and is reported while both run.
	idOfOther := func(profiles []marshal.Profile) string {
		for _, profile := range profiles {
			if profile.ID != first {
				return profile.ID
			}
		}
		return ""
	}
	other1 := idOfOther(m.waitForProfiles(2))
	stopOther()
	m.waitForProfiles(1)
	if err := os.CopyFS(filepath.Join(m.config, "Copy"), os.DirFS(filepath.Join(m.config, "Other"))); err != nil {
		t.Fatal(err)
	}
	m.start(browser, "Other", strings.TrimPrefix(pages.URL, "http://"))
	if got := idOfOther(m.waitForProfiles(2)); got != other1 {
		t.Errorf("the id was %s and is %s after a restart", other1, got)
	}
	stopCopy := m.start(browser, "Copy", strings.TrimPrefix(pages.URL, "http://"))
	reported := 0
	for _, profile := range m.waitForProfiles(3) {
		if profile.SameID && profile.ID == other1 {
			reported++
		}
	}
	if output, code := m.try("doctor"); reported != 1 || code != 1 || !strings.Contains(output, "Make a new id") {
		t.Errorf("a copied profile: %d reported, doctor: exit %d: %s", reported, code, output)
	}
	stopCopy()
	m.waitForProfiles(2)

	// The sockets of the running browsers stay.
	if output := m.run("uninstall"); strings.Count(output, "keep\t") != 2 {
		t.Errorf("uninstall: %s", output)
	}
	if len(m.tabs(first)) < 5 {
		t.Error("uninstall cut the connection of a running browser")
	}
}

// The model of the tab strip decides what the guard allows, so it must move tabs like a real browser.
func TestStripCasesInABrowser(t *testing.T) {
	browser := os.Getenv(browserEnv)
	if browser == "" {
		t.Skipf("%s is not set", browserEnv)
	}
	type outcome struct {
		Name    string             `json:"name"`
		After   browsertest.Layout `json:"after"`
		Error   *marshal.Result    `json:"error"`
		Message string             `json:"message"`
	}
	arrived := make(chan []outcome, 1)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Access-Control-Allow-Origin", "*")
		// Every host name leads here, so the browser sends other requests too.
		if r.URL.Path != "/outcomes" {
			return
		}
		var outcomes []outcome
		if err := json.NewDecoder(r.Body).Decode(&outcomes); err != nil {
			t.Error(err)
		}
		arrived <- outcomes
	}))
	t.Cleanup(server.Close)
	m := newMachine(t)
	dir := filepath.Join(m.home, "extension")
	if _, err := extension.Export(dir); err != nil {
		t.Fatal(err)
	}
	casesFile := filepath.Join("..", "..", "test", "strip_cases.json")
	for _, path := range []string{casesFile, filepath.Join("..", "..", "test", "browser", "cases.html"), filepath.Join("..", "..", "test", "browser", "cases.js")} {
		content, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(dir, filepath.Base(path)), content, 0o600); err != nil {
			t.Fatal(err)
		}
	}
	// In this copy the service worker only opens the page with the cases, and the page runs background.js.
	manifestPath := filepath.Join(dir, "manifest.json")
	manifest, err := os.ReadFile(manifestPath)
	if err != nil {
		t.Fatal(err)
	}
	manifest = bytes.Replace(manifest, []byte(`"service_worker": "background.js"`), []byte(`"service_worker": "start.js"`), 1)
	// The page reads the cases and posts the outcomes, which the policy of the extension forbids.
	manifest = regexp.MustCompile(`(?s)"content_security_policy": \{.*?\},`).ReplaceAll(manifest, nil)
	start := fmt.Sprintf("chrome.tabs.create({ url: %q });", "cases.html?report="+url.QueryEscape(server.URL+"/outcomes"))
	for path, content := range map[string][]byte{manifestPath: manifest, filepath.Join(dir, "start.js"): []byte(start)} {
		if err := os.WriteFile(path, content, 0o600); err != nil {
			t.Fatal(err)
		}
	}
	m.launch(browser, "Cases", dir, strings.TrimPrefix(server.URL, "http://"), "about:blank")

	cases := browsertest.Cases(t, casesFile)
	select {
	case outcomes := <-arrived:
		if len(outcomes) != len(cases) {
			t.Fatalf("%d outcomes for %d cases", len(outcomes), len(cases))
		}
		for i, got := range outcomes {
			t.Run(cases[i].Name, func(t *testing.T) {
				if got.Message != "" {
					t.Log(got.Message)
				}
				cases[i].Compare(t, got.After, got.Error)
			})
		}
	case <-time.After(60 * time.Second):
		t.Fatal("the browser sent no outcomes")
	}
}
