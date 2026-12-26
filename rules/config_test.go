package rules

import (
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func writeRules(t *testing.T, content string) string {
	t.Helper()
	path := filepath.Join(t.TempDir(), "rules.yaml")
	if err := os.WriteFile(path, []byte(content), 0o600); err != nil {
		t.Fatal(err)
	}
	return path
}

const validRules = `groups:
  - name: PR
    color: blue
    match:
      - "code.example.com/*/*/pull/**"
  - name: CI
    match:
      - "/code.example.com/*/*/actions/**/"
      - "ci.example.com/**/jobs/**"
`

func TestLoad(t *testing.T) {
	cfg, err := Load(writeRules(t, validRules))
	if err != nil {
		t.Fatal(err)
	}
	if len(cfg.Groups) != 2 {
		t.Fatalf("got %d groups, want 2", len(cfg.Groups))
	}
	ci := cfg.Groups[1]
	if ci.Name != "CI" || ci.Color != DefaultColor || ci.Match[0] != "code.example.com/*/*/actions/**" {
		t.Errorf("got %+v", ci)
	}
}

func TestLoadRefusesFileWithoutGroups(t *testing.T) {
	for _, content := range []string{"", "# only a comment\n", "groups: []\n"} {
		if _, err := Load(writeRules(t, content)); err == nil || !strings.Contains(err.Error(), "no groups are defined") {
			t.Errorf("%q: got %v", content, err)
		}
	}
}

func TestLoadProtectionWithoutGroups(t *testing.T) {
	cfg, err := Load(writeRules(t, "protected: [\"keep:\"]\nprotection: relaxed\n"))
	if err != nil || cfg.Protection != Relaxed || !cfg.isProtected("keep: x") {
		t.Errorf("got %+v, %v", cfg, err)
	}
}

func TestLoadErrors(t *testing.T) {
	tests := []struct {
		name    string
		content string
		want    string
	}{
		{"unknown color", "groups:\n  - name: PR\n    match: [\"example.com/**\"]\n  - name: CI\n    color: rd\n    match: [\"example.com/**\"]\n", `:4: group "CI": unknown color "rd"`},
		{"no name", "groups:\n  - match: [\"example.com/**\"]\n", ":2: a group needs a name"},
		{"no masks", "groups:\n  - name: PR\n", `:2: group "PR" has no masks`},
		{"twice", "groups:\n  - name: PR\n    match: [\"example.com/**\"]\n  - name: PR\n    match: [\"example.org/**\"]\n", `:4: group "PR" is defined twice`},
		{"scheme", "groups:\n  - name: PR\n    match: [\"https://example.com/**\"]\n", "must not carry a scheme"},
		{"empty protected prefix", "protected: [\"\"]\ngroups:\n  - name: PR\n    match: [\"example.com/**\"]\n", "a protected prefix is empty"},
		{"unknown protection", "protection: soft\n" + validRules, `unknown protection "soft", use strict or relaxed`},
		{"rule for a protected group", "protected: [\"P\"]\n" + validRules, `:3: group "PR" has a protected prefix`},
		{"unknown key", "group:\n  - name: PR\n", "field group not found"},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			_, err := Load(writeRules(t, test.content))
			if err == nil || !strings.Contains(err.Error(), test.want) {
				t.Errorf("got %v, want an error with %q", err, test.want)
			}
		})
	}
}

func TestLoadMissingFile(t *testing.T) {
	if _, err := Load(filepath.Join(t.TempDir(), "absent.yaml")); !errors.Is(err, os.ErrNotExist) {
		t.Errorf("got %v, want an error that matches os.ErrNotExist", err)
	}
}

func TestLoadExampleFile(t *testing.T) {
	cfg, err := Load(filepath.Join("..", "examples", "rules.yaml"))
	if err != nil {
		t.Fatal(err)
	}
	if !cfg.isProtected("keep: reading") || cfg.isProtected("reading") {
		t.Errorf("protected prefixes %q", cfg.Protected)
	}
}

func TestConfigMatch(t *testing.T) {
	cfg, err := Load(writeRules(t, validRules))
	if err != nil {
		t.Fatal(err)
	}
	tests := []struct {
		url  string
		want int
	}{
		{"https://code.example.com/a/b/pull/1", 0},
		{"https://code.example.com/a/b/pull/1/checks", 0},
		{"https://code.example.com/a/b/actions/runs/9", 1},
		{"https://ci.example.com/a/b/jobs/9", 1},
		{"https://code.example.com/a/b", noRule},
	}
	for _, test := range tests {
		if got := cfg.match(test.url); got != test.want {
			t.Errorf("match(%q) = %d, want %d", test.url, got, test.want)
		}
	}
	if got := cfg.ruleNamed("CI"); got != 1 {
		t.Errorf("ruleNamed(CI) = %d, want 1", got)
	}
	if got := cfg.ruleNamed(""); got != noRule {
		t.Errorf("ruleNamed(\"\") = %d, want %d", got, noRule)
	}
}
