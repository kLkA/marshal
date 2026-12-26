package extension

import (
	"crypto/sha256"
	"encoding/base64"
	"encoding/json"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"testing"

	"github.com/klka/marshal"
)

func read(t *testing.T, name string) []byte {
	t.Helper()
	content, err := fs.ReadFile(Files(), name)
	if err != nil {
		t.Fatal(err)
	}
	return content
}

func TestIDMatchesManifestKey(t *testing.T) {
	var manifest struct {
		Key string `json:"key"`
	}
	if err := json.Unmarshal(read(t, "manifest.json"), &manifest); err != nil {
		t.Fatal(err)
	}
	publicKey, err := base64.StdEncoding.DecodeString(manifest.Key)
	if err != nil {
		t.Fatal(err)
	}
	digest := sha256.Sum256(publicKey)
	var id strings.Builder
	for _, value := range digest[:16] {
		id.WriteByte('a' + value>>4)
		id.WriteByte('a' + value&0x0f)
	}
	if id.String() != ID {
		t.Errorf("the manifest key gives id %s, the constant is %s", id.String(), ID)
	}
}

func TestConstantsOfTheExtension(t *testing.T) {
	script := string(read(t, "background.js"))
	if !strings.Contains(script, strconv.Quote(HostName)) {
		t.Errorf("background.js does not connect to %s", HostName)
	}
	match := regexp.MustCompile(`PROTOCOL_VERSION = (\d+);`).FindStringSubmatch(script)
	if match == nil || match[1] != strconv.Itoa(marshal.Version) {
		t.Errorf("background.js has the protocol version %v, the program %d", match, marshal.Version)
	}
}

func TestExportCurrentRemove(t *testing.T) {
	dir := filepath.Join(t.TempDir(), "a", "extension")
	assertCurrent := func(want bool) {
		t.Helper()
		if got, err := Current(dir); err != nil || got != want {
			t.Errorf("current: got %v, %v, want %v", got, err, want)
		}
	}
	assertCurrent(false)
	paths, err := Export(dir)
	if err != nil || len(paths) < 5 {
		t.Fatalf("got %v, %v", paths, err)
	}
	assertCurrent(true)
	if err := os.WriteFile(filepath.Join(dir, "background.js"), []byte("old"), 0o644); err != nil {
		t.Fatal(err)
	}
	assertCurrent(false)

	foreign := filepath.Join(dir, "notes.txt")
	if err := os.WriteFile(foreign, nil, 0o600); err != nil {
		t.Fatal(err)
	}
	if err := Remove(dir); err != nil {
		t.Fatal(err)
	}
	if entries, _ := os.ReadDir(dir); len(entries) != 1 || entries[0].Name() != "notes.txt" {
		t.Errorf("left: %v, want only the file of the person", entries)
	}
}

// What the extension cannot do is a promise to the person who loads it. The browser enforces it by the manifest.
func TestTheManifestGivesNothingMore(t *testing.T) {
	var manifest map[string]any
	if err := json.Unmarshal(read(t, "manifest.json"), &manifest); err != nil {
		t.Fatal(err)
	}
	want := map[string]any{
		"permissions": []any{"tabs", "tabGroups", "nativeMessaging", "alarms", "storage"},
		"incognito":   "not_allowed",
		// Only its own id: no other extension and no web page can send a message. For an empty list Chrome shows an error
		// button next to the extension.
		"externally_connectable": map[string]any{"ids": []any{ID}},
		"content_security_policy": map[string]any{
			"extension_pages": "default-src 'none'; script-src 'self'; connect-src 'none'; form-action 'none'; base-uri 'none'",
		},
	}
	for key, value := range want {
		if !reflect.DeepEqual(manifest[key], value) {
			t.Errorf("%s is %v, want %v", key, manifest[key], value)
		}
	}
	known := []string{"manifest_version", "name", "version", "description", "minimum_chrome_version", "key", "background", "options_ui"}
	for key := range manifest {
		if _, checked := want[key]; !checked && !slices.Contains(known, key) {
			t.Errorf("the manifest has the key %q, which can open a new way; add it here after a check", key)
		}
	}
}
