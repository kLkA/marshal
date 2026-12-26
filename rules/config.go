// Package rules loads a rules file, plans the steps that bring the tab strip in line with it, and guards
// the protected groups. Build and Config.Check are pure functions: they only read their arguments.
package rules

import (
	"bytes"
	"errors"
	"fmt"
	"io"
	"os"
	"slices"
	"strings"

	"gopkg.in/yaml.v3"
)

const (
	// Strict is the default protection: no step touches a protected group.
	Strict = "strict"
	// Relaxed lets a sync close duplicates in a protected group and push the group to the right, and lets
	// every other request through.
	Relaxed = "relaxed"

	// DefaultColor is the color of a group whose rule names none.
	DefaultColor = "grey"
	noRule       = -1
)

var groupColors = []string{DefaultColor, "blue", "red", "yellow", "green", "pink", "purple", "cyan", "orange"}

// Config is the content of a rules file.
type Config struct {
	// Protected lists title prefixes of tab groups that belong to a person or to another program.
	Protected []string `yaml:"protected"`
	// Protection is Strict or Relaxed. Empty means Strict.
	Protection string      `yaml:"protection"`
	Groups     []GroupRule `yaml:"groups"`
}

// GroupRule names a tab group and the masks of the URLs that belong to it.
type GroupRule struct {
	Name  string   `yaml:"name"`
	Color string   `yaml:"color"`
	Match []string `yaml:"match"`

	line int
}

func (g *GroupRule) UnmarshalYAML(node *yaml.Node) error {
	type plain GroupRule
	if err := node.Decode((*plain)(g)); err != nil {
		return err
	}
	g.line = node.Line
	return nil
}

// Load reads and checks a rules file. The error of a missing file matches os.ErrNotExist.
func Load(path string) (Config, error) {
	data, err := os.ReadFile(path)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return Config{}, fmt.Errorf("no rules file at %s: create it or give another path: %w", path, os.ErrNotExist)
		}
		return Config{}, err
	}
	var cfg Config
	decoder := yaml.NewDecoder(bytes.NewReader(data))
	decoder.KnownFields(true)
	if err := decoder.Decode(&cfg); err != nil && !errors.Is(err, io.EOF) {
		return Config{}, fmt.Errorf("%s: %w", path, err)
	}
	if len(cfg.Groups) == 0 && len(cfg.Protected) == 0 {
		return Config{}, fmt.Errorf("%s: no groups are defined", path)
	}
	if !slices.Contains([]string{"", Strict, Relaxed}, cfg.Protection) {
		return Config{}, fmt.Errorf("%s: unknown protection %q, use %s or %s", path, cfg.Protection, Strict, Relaxed)
	}
	if slices.Contains(cfg.Protected, "") {
		return Config{}, fmt.Errorf("%s: a protected prefix is empty, it would match every group", path)
	}
	seen := make(map[string]bool, len(cfg.Groups))
	for i := range cfg.Groups {
		group := &cfg.Groups[i]
		if err := group.validate(seen); err != nil {
			return Config{}, fmt.Errorf("%s:%d: %w", path, group.line, err)
		}
		if cfg.isProtected(group.Name) {
			return Config{}, fmt.Errorf("%s:%d: group %q has a protected prefix, so no rule can fill it", path, group.line, group.Name)
		}
	}
	return cfg, nil
}

func (g *GroupRule) validate(seen map[string]bool) error {
	switch {
	case g.Name == "":
		return errors.New("a group needs a name")
	case seen[g.Name]:
		return fmt.Errorf("group %q is defined twice", g.Name)
	case len(g.Match) == 0:
		return fmt.Errorf("group %q has no masks", g.Name)
	}
	seen[g.Name] = true
	if g.Color == "" {
		g.Color = DefaultColor
	}
	if !slices.Contains(groupColors, g.Color) {
		return fmt.Errorf("group %q: unknown color %q, use one of: %s", g.Name, g.Color, strings.Join(groupColors, ", "))
	}
	for i, mask := range g.Match {
		cleaned, err := cleanMask(mask)
		if err != nil {
			return fmt.Errorf("group %q: %w", g.Name, err)
		}
		g.Match[i] = cleaned
	}
	return nil
}

// Colors returns the colors that Chrome has for a tab group.
func Colors() []string { return slices.Clone(groupColors) }

// isProtected reports whether a group title starts with one of the protected prefixes.
func (c Config) isProtected(title string) bool {
	return slices.ContainsFunc(c.Protected, func(prefix string) bool { return strings.HasPrefix(title, prefix) })
}

// match returns the index of the first rule that matches the URL, or noRule.
func (c Config) match(rawURL string) int {
	for i, group := range c.Groups {
		for _, mask := range group.Match {
			if matchMask(mask, rawURL) {
				return i
			}
		}
	}
	return noRule
}

// Rule returns the first rule that matches the URL. A sync puts the tab into the group of this rule.
func (c Config) Rule(rawURL string) (GroupRule, bool) {
	rule := c.match(rawURL)
	if rule == noRule {
		return GroupRule{}, false
	}
	return c.Groups[rule], true
}

// ruleNamed returns the index of the rule for the group with this title, or noRule.
func (c Config) ruleNamed(title string) int {
	return slices.IndexFunc(c.Groups, func(group GroupRule) bool { return group.Name == title })
}
