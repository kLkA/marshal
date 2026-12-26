package setup

import (
	"context"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/browsertest"
	"github.com/klka/marshal/internal/extension"
	"github.com/klka/marshal/internal/lock"
)

func write(t *testing.T, path, content string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
}

// computer is a home where these browsers were started.
func computer(t *testing.T, system string, used ...string) Paths {
	t.Helper()
	config := t.TempDir()
	p := Paths{OS: system, ConfigDir: config, Binary: filepath.Join(config, "bin", "marshal"), SocketDir: filepath.Join(config, "marshal", "run")}
	write(t, p.Binary, "")
	for _, folder := range used {
		write(t, filepath.Join(config, folder, "Local State"), "{}")
	}
	return p
}

func manifestPath(p Paths, folder string) string {
	return filepath.Join(p.ConfigDir, folder, "NativeMessagingHosts", "io.github.klka.marshal.json")
}

func TestInstallTable(t *testing.T) {
	tests := []struct {
		system, name string
		folders      []string
	}{
		{macOS, "chrome", []string{"Google/Chrome"}},
		{macOS, "chrome-beta", []string{"Google/Chrome Beta"}},
		{macOS, "chromium", []string{"Chromium"}},
		{macOS, "brave", []string{"Google/Chrome", "BraveSoftware/Brave-Browser"}},
		{macOS, "edge", []string{"Microsoft Edge"}},
		{macOS, "vivaldi", []string{"Vivaldi"}},
		{linux, "chrome", []string{"google-chrome"}},
		{linux, "chrome-beta", []string{"google-chrome-beta"}},
		{linux, "chromium", []string{"chromium"}},
		{linux, "brave", []string{"google-chrome", "BraveSoftware/Brave-Browser"}},
		{linux, "edge", []string{"microsoft-edge"}},
		{linux, "vivaldi", []string{"vivaldi"}},
	}
	for _, test := range tests {
		t.Run(test.system+" "+test.name, func(t *testing.T) {
			p := computer(t, test.system)
			files, err := Install(p, []string{test.name}, false, false)
			if err != nil {
				t.Fatal(err)
			}
			want := []string{p.ExtensionDir()}
			for _, folder := range test.folders {
				want = append(want, manifestPath(p, folder))
			}
			var got []string
			for _, file := range files {
				got = append(got, file.Path)
			}
			if !slices.Equal(got, want) {
				t.Errorf("got  %v\nwant %v", got, want)
			}
			for _, path := range want[1:] {
				content, err := os.ReadFile(path)
				if err != nil {
					t.Fatal(err)
				}
				var manifest hostManifest
				if err := json.Unmarshal(content, &manifest); err != nil {
					t.Fatal(err)
				}
				if manifest.Name != "io.github.klka.marshal" || manifest.Path != p.Binary || manifest.Type != "stdio" ||
					!slices.Equal(manifest.AllowedOrigins, []string{"chrome-extension://" + extension.ID + "/"}) {
					t.Errorf("got %+v", manifest)
				}
			}
		})
	}
	if len(tests) != 2*len(browsers) {
		t.Errorf("%d tests for %d browsers on two systems", len(tests), len(browsers))
	}
}

func TestInstallTakesTheBrowsersInUse(t *testing.T) {
	p := computer(t, linux, "chromium", "vivaldi")
	files, err := Install(p, nil, false, true)
	if err != nil {
		t.Fatal(err)
	}
	if len(files) != 3 || files[1].Path != manifestPath(p, "chromium") || files[2].Path != manifestPath(p, "vivaldi") {
		t.Errorf("got %+v", files)
	}
	for _, file := range files {
		if _, err := os.Stat(file.Path); !errors.Is(err, os.ErrNotExist) {
			t.Errorf("the dry run wrote %s", file.Path)
		}
	}

	if _, err := Install(computer(t, linux), nil, false, false); err == nil || !strings.Contains(err.Error(), "--browser") {
		t.Errorf("no browser: got %v", err)
	}
	if _, err := Install(p, []string{"safari"}, false, false); !errors.As(err, &UnknownBrowserError{}) {
		t.Errorf("unknown browser: got %v", err)
	}
	if _, err := Install(computer(t, "windows"), []string{"chrome"}, false, false); err == nil {
		t.Error("another system is accepted")
	}
}

func TestUninstallRemovesWhatWasWritten(t *testing.T) {
	p := computer(t, macOS, "Google/Chrome", "Vivaldi")
	rulesFile := filepath.Join(p.ConfigDir, "marshal", "rules.yaml")
	write(t, rulesFile, "groups: []")
	if _, err := Install(p, nil, false, false); err != nil {
		t.Fatal(err)
	}
	write(t, filepath.Join(p.SocketDir, "aaaa.sock"), "")
	write(t, filepath.Join(p.SocketDir, "aaaa.sock.lock"), "")

	planned, err := Uninstall(p, true)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(manifestPath(p, "Vivaldi")); err != nil {
		t.Errorf("the dry run removed a file: %v", err)
	}
	removed, err := Uninstall(p, false)
	if err != nil || !slices.Equal(planned, removed) || len(removed) != 4 {
		t.Errorf("planned %+v\nremoved %+v, %v", planned, removed, err)
	}
	for _, file := range removed {
		if _, err := os.Stat(file.Path); !errors.Is(err, os.ErrNotExist) {
			t.Errorf("%s is still there", file.Path)
		}
	}
	if _, err := os.Stat(rulesFile); err != nil {
		t.Errorf("the rules file of the person is gone: %v", err)
	}
	if again, err := Uninstall(p, false); err != nil || len(again) != 0 {
		t.Errorf("second run: %+v, %v", again, err)
	}
}

func TestUninstallKeepsTheRegistrationOfAnotherProgram(t *testing.T) {
	p := computer(t, linux, "chromium")
	other := p
	other.Binary = filepath.Join(p.ConfigDir, "other", "marshal")
	write(t, other.Binary, "")
	if _, err := Install(other, nil, false, false); err != nil {
		t.Fatal(err)
	}

	files, err := Uninstall(p, false)
	if err != nil || len(files) != 1 || files[0].Action != ActionKeep || !strings.Contains(files[0].Note, other.Binary) {
		t.Errorf("got %+v, %v", files, err)
	}
	if current, _ := extension.Current(p.ExtensionDir()); !current {
		t.Error("the extension of the other program was removed")
	}

	// install does not take the registration over either.
	var refused OtherProgramError
	if _, err := Install(p, nil, false, false); !errors.As(err, &refused) || refused.Binary != other.Binary {
		t.Errorf("got %v", err)
	}
	if binary, _ := registered(manifestPath(p, "chromium")); binary != other.Binary {
		t.Errorf("a refused install wrote %s", binary)
	}
	if got := problems(Doctor(context.Background(), p, browsertest.Transport{})); !strings.Contains(got["registered in chromium"], "--force") {
		t.Errorf("doctor: got %v", got)
	}
	files, err = Install(p, nil, true, false)
	if err != nil || files[1].Note != "replaces "+other.Binary {
		t.Errorf("got %+v, %v", files, err)
	}
}

func TestUninstallKeepsTheSocketsOfRunningHosts(t *testing.T) {
	p := computer(t, linux)
	for _, id := range []string{"dead", "running"} {
		write(t, filepath.Join(p.SocketDir, id+".sock"), "")
		write(t, filepath.Join(p.SocketDir, id+".sock.lock"), "")
	}
	running := filepath.Join(p.SocketDir, "running.sock")
	held, err := lock.Try(running)
	if err != nil || held == nil {
		t.Fatal(held, err)
	}

	files, err := Uninstall(p, false)
	if err != nil || len(files) != 1 || files[0].Action != ActionKeep || files[0].Path != running {
		t.Errorf("got %+v, %v", files, err)
	}
	var left []string
	entries, _ := os.ReadDir(p.SocketDir)
	for _, entry := range entries {
		left = append(left, entry.Name())
	}
	if !slices.Equal(left, []string{"running.sock", "running.sock.lock"}) {
		t.Errorf("left: %v", left)
	}

	_ = held.Close()
	if _, err := Uninstall(p, false); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(p.SocketDir); !errors.Is(err, os.ErrNotExist) {
		t.Errorf("the folder is still there: %v", err)
	}
}

// The registration for Brave creates the folder of Chrome. This does not make Chrome a browser in use.
func TestBraveDoesNotMakeChromeABrowserInUse(t *testing.T) {
	for _, system := range []string{macOS, linux} {
		p := computer(t, system)
		if _, err := Install(p, []string{"brave"}, false, false); err != nil {
			t.Fatal(err)
		}
		if used, err := choose(p, nil); err == nil {
			t.Errorf("%s: %+v count as in use", system, used)
		}
	}
}

func problems(checks []Check) map[string]string {
	found := map[string]string{}
	for _, check := range checks {
		if !check.OK {
			found[check.Name] = check.Next
		}
	}
	return found
}

func TestDoctorNamesTheNextStep(t *testing.T) {
	ctx := context.Background()
	p := computer(t, linux)
	got := problems(Doctor(ctx, p, browsertest.Transport{}))
	if got["browser"] == "" || got["extension files"] == "" || got["connected profile"] == "" {
		t.Errorf("nothing is installed: got %v", got)
	}

	write(t, filepath.Join(p.ConfigDir, "chromium", "Local State"), "{}")
	if got := problems(Doctor(ctx, p, browsertest.Transport{})); !strings.Contains(got["registered in chromium"], "marshal install") {
		t.Errorf("not registered: got %v", got)
	}

	if _, err := Install(p, nil, false, false); err != nil {
		t.Fatal(err)
	}
	got = problems(Doctor(ctx, p, browsertest.Transport{}))
	if len(got) != 1 || !strings.Contains(got["connected profile"], p.ExtensionDir()) {
		t.Errorf("the extension is not loaded: got %v", got)
	}

	browser := browsertest.New("aaaa", marshal.State{})
	checks := Doctor(ctx, p, browsertest.Transport{"1": browser})
	if !Healthy(checks) {
		t.Errorf("all is done: got %+v", checks)
	}

	browser.Hello.Protocol = marshal.Version - 1
	if got := problems(Doctor(ctx, p, browsertest.Transport{"1": browser})); !strings.Contains(got["connected profile"], "reload") {
		t.Errorf("old extension: got %v", got)
	}

	browser.Hello.Protocol, browser.Hello.SameID = marshal.Version, true
	if got := problems(Doctor(ctx, p, browsertest.Transport{"1": browser})); !strings.Contains(got["connected profile"], "Make a new id") {
		t.Errorf("copied profile: got %v", got)
	}

	write(t, filepath.Join(p.ExtensionDir(), "background.js"), "old")
	moved := p
	moved.Binary += "-moved"
	got = problems(Doctor(ctx, moved, browsertest.Transport{}))
	if got["extension files"] == "" || got["registered in chromium"] == "" {
		t.Errorf("old files and a moved program: got %v", got)
	}
}
