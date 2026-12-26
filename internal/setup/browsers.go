package setup

import (
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"
)

const (
	hostsDir = "NativeMessagingHosts"
	// profilesFile is written by every Chromium browser at its first start, next to its profiles.
	profilesFile = "Local State"
)

// browser is one line of the table of supported browsers. The folders are relative to the folder for
// application settings: ~/Library/Application Support on macOS, ~/.config on Linux.
type browser struct {
	name string
	// data has the profiles of the browser.
	data map[string]string
	// hosts are the folders where the browser looks for programs. Empty means the data folder.
	hosts map[string][]string
}

const (
	macOS = "darwin"
	linux = "linux"
)

var browsers = []browser{
	{name: "chrome", data: map[string]string{macOS: "Google/Chrome", linux: "google-chrome"}},
	{name: "chrome-beta", data: map[string]string{macOS: "Google/Chrome Beta", linux: "google-chrome-beta"}},
	{name: "chromium", data: map[string]string{macOS: "Chromium", linux: "chromium"}},
	{
		name: "brave",
		data: map[string]string{macOS: "BraveSoftware/Brave-Browser", linux: "BraveSoftware/Brave-Browser"},
		// Brave looks in the folder of Chrome. Its own folder is written too, in case Brave changes this.
		hosts: map[string][]string{
			macOS: {"Google/Chrome", "BraveSoftware/Brave-Browser"},
			linux: {"google-chrome", "BraveSoftware/Brave-Browser"},
		},
	},
	{name: "edge", data: map[string]string{macOS: "Microsoft Edge", linux: "microsoft-edge"}},
	{name: "vivaldi", data: map[string]string{macOS: "Vivaldi", linux: "vivaldi"}},
}

// BrowserNames lists the names for install --browser.
func BrowserNames() []string {
	names := make([]string, len(browsers))
	for i, b := range browsers {
		names[i] = b.name
	}
	return names
}

// installed reports whether the browser was started. The folder alone says nothing: install creates the folder
// of Chrome for Brave.
func (b browser) installed(p Paths) bool {
	_, err := os.Stat(filepath.Join(p.ConfigDir, b.data[p.OS], profilesFile))
	return err == nil
}

func (b browser) manifests(p Paths) []string {
	folders := b.hosts[p.OS]
	if len(folders) == 0 {
		folders = []string{b.data[p.OS]}
	}
	paths := make([]string, len(folders))
	for i, folder := range folders {
		paths[i] = filepath.Join(p.ConfigDir, folder, hostsDir, manifestFile)
	}
	return paths
}

// choose returns the named browsers, or the ones that are in use on this computer.
func choose(p Paths, names []string) ([]browser, error) {
	if p.OS != macOS && p.OS != linux {
		return nil, fmt.Errorf("%s is not supported, only macOS and Linux are", p.OS)
	}
	var chosen []browser
	for _, name := range names {
		index := slices.IndexFunc(browsers, func(b browser) bool { return b.name == name })
		if index < 0 {
			return nil, UnknownBrowserError{Name: name}
		}
		chosen = append(chosen, browsers[index])
	}
	if len(names) > 0 {
		return chosen, nil
	}
	for _, b := range browsers {
		if b.installed(p) {
			chosen = append(chosen, b)
		}
	}
	if len(chosen) == 0 {
		return nil, fmt.Errorf("no supported browser was started with profiles in %s; start the browser once, or name it with --browser: %s", p.ConfigDir, strings.Join(BrowserNames(), ", "))
	}
	return chosen, nil
}

// UnknownBrowserError says that a name is not in the table.
type UnknownBrowserError struct{ Name string }

func (e UnknownBrowserError) Error() string {
	return fmt.Sprintf("unknown browser %q, use one of: %s", e.Name, strings.Join(BrowserNames(), ", "))
}
