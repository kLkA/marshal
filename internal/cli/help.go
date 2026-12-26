package cli

import (
	"context"
	"flag"
	"fmt"
	"io"
	"strings"
	"text/tabwriter"

	"github.com/klka/marshal/rules"
)

var colorUsage = "`color` of a new group: " + strings.Join(rules.Colors(), ", ")

type command struct {
	name    string
	forms   []string
	summary string
	details string
	// example has the arguments of an example. The help writes the program and the command before it.
	example string
	run     func(*App, context.Context, *flag.FlagSet, []string) error
}

// usageError is a mistake in the command line; the usage of the command is printed after it.
type usageError struct{ message string }

func (e usageError) Error() string { return e.message }

func commands() []command {
	return []command{
		{
			name: "install", forms: []string{"install [--browser <name>]... [--force] [--dry-run] [--json]"},
			summary: "write the extension to a folder and register this program in the browsers",
			details: "Without --browser it takes every supported browser that was started on this computer.\nRun it once, after each update, and after you move the program.\nIt does not replace the registration of another marshal program without --force.",
			example: `--dry-run`,
			run:     (*App).install,
		},
		{
			name: "uninstall", forms: []string{"uninstall [--dry-run] [--json]"},
			summary: "remove what install wrote; the rules file stays",
			example: `--dry-run`,
			run:     (*App).uninstall,
		},
		{
			name: "doctor", forms: []string{"doctor [--json]"},
			summary: "check the installation and print the next step",
			run:     (*App).doctor,
		},
		{
			name: "profiles", forms: []string{"profiles [--json]"},
			summary: "print the connected browser profiles",
			details: "Columns: name, id, browser, problem. Set the name in the options of the extension.",
			example: `--json`,
			run:     (*App).profiles,
		},
		{
			name: "tabs", forms: []string{"tabs [--match <mask>] [--json]"},
			summary: "print the tabs",
			details: "Columns: tab id, window id, group title, URL.",
			example: `--match "docs.example.com/**"`,
			run:     (*App).tabs,
		},
		{
			name: "groups", forms: []string{"groups [--json]"},
			summary: "print the tab groups with their tabs",
			example: `--json`,
			run:     (*App).groups,
		},
		{
			name: "sync", forms: []string{"sync [--dry-run] [--json] [--rules <file>]"},
			summary: "apply the rules file: close duplicates, group and order the tabs",
			details: "Tabs without a group in other windows move to the window with the most tabs.\nPinned tabs and protected groups are never touched. Use --dry-run first.",
			example: `--dry-run`,
			run:     (*App).sync,
		},
		{
			name: "open", forms: []string{"open <url>...", "open --group <title> [--color <color>] <url>..."},
			summary: "open URLs in the background in a group, or reload them when they are there",
			details: "Without --group a page goes into the group that the rules file names for it, or stays without a group.\nA tab outside that group is never reloaded.\nColumns: action, tab id, group title, URL.",
			example: `--group News https://news.example.com/today`,
			run:     (*App).open,
		},
		{
			name: "group", forms: []string{"group [--color <color>] <title> <tab-id>..."},
			summary: "put tabs into a group",
			details: "The group is looked up in the window of the first tab and is created when it does not exist.",
			example: `--color cyan Today 103`,
			run:     (*App).group,
		},
		{
			name: "move", forms: []string{"move <tab-id> <index>"},
			summary: "move a tab to an index in its window",
			details: "The first index is 0. The index -1 is the end of the window.",
			example: `103 -1`,
			run:     (*App).move,
		},
		{
			name: "reload", forms: []string{"reload <tab-id>...", "reload --group <title>"},
			summary: "reload tabs, or every tab of a group",
			example: `101 102`,
			run:     (*App).reload,
		},
		{
			name: "unpin", forms: []string{"unpin <tab-id>..."},
			summary: "unpin tabs, so that sync and group can take them",
			example: `101`,
			run:     (*App).unpin,
		},
		{
			name: "close", forms: []string{"close <tab-id>...", "close --match <mask> --dry-run", "close --match <mask> --yes"},
			summary: "close tabs",
			details: "With tab ids it closes at once. --match needs --dry-run, which shows the tabs, or --yes, which closes them.",
			example: `--match "news.example.com/**" --dry-run`,
			run:     (*App).close,
		},
		{
			name: "completion", forms: []string{"completion <shell>"},
			summary: "print the script that completes commands and flags in bash, zsh or fish",
			details: "The first lines of the script say how to load it. It never asks the browser.",
			example: "bash",
			run:     (*App).completion,
		},
		{
			name: "version", forms: []string{"version [--json]"},
			summary: "print the version, the commit and the system",
			run:     (*App).version,
		},
	}
}

func (a *App) printHelp(w io.Writer) {
	fmt.Fprint(w, "marshal controls the tabs and tab groups of a Chrome browser from the terminal.\n\nusage: marshal <command> [flags] [arguments]\n\ncommands:\n")
	table := tabwriter.NewWriter(w, 0, 0, 3, ' ', 0)
	for _, command := range commands() {
		fmt.Fprintf(table, "  %s\t%s\n", command.name, command.summary)
	}
	_ = table.Flush()
	fmt.Fprintf(w, `
Flags stand before the arguments. "marshal <command> --help" explains one command with an example.
Every command that changes tabs has --dry-run, --json, --profile and --rules.

rules file: %s

exit codes:
  %d   success
  %d   failure: an unknown tab, a wrong rules file, another version, a problem found
      by doctor, or the browser refused a step or did not answer in time
  %d   wrong command line
  %d   the command would touch a protected group; nothing was changed
  %d   several profiles are connected, two of them have one id, or none has the
      name of --profile
  %d   no browser with the extension is connected
`, a.RulesPath, ExitOK, ExitFailed, ExitUsage, ExitProtected, ExitProfile, ExitNotConnected)
}

func (a *App) printCommandHelp(command command, flags *flag.FlagSet) {
	for _, form := range command.forms {
		fmt.Fprintf(a.Stdout, "usage: marshal %s\n", form)
	}
	fmt.Fprintf(a.Stdout, "\n%s.\n", strings.ToUpper(command.summary[:1])+command.summary[1:])
	if command.details != "" {
		fmt.Fprintln(a.Stdout, command.details)
	}
	first := true
	flags.VisitAll(func(f *flag.Flag) {
		if first {
			fmt.Fprint(a.Stdout, "\nflags:\n")
			first = false
		}
		value, usage := flag.UnquoteUsage(f)
		if value != "" {
			value = " <" + value + ">"
		}
		fmt.Fprintf(a.Stdout, "  --%s%s\n        %s", f.Name, value, usage)
		if f.DefValue != "" && f.DefValue != "false" {
			fmt.Fprintf(a.Stdout, " (default %s)", f.DefValue)
		}
		fmt.Fprintln(a.Stdout)
	})
	fmt.Fprintf(a.Stdout, "\nexample:\n  %s\n", strings.TrimSpace("marshal "+command.name+" "+command.example))
}
