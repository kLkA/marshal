// Package cli holds the marshal commands, their help and the exit codes.
package cli

import (
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"slices"
	"strings"
	"time"

	"github.com/klka/marshal"
	"github.com/klka/marshal/internal/setup"
	"github.com/klka/marshal/rules"
)

// The exit codes.
const (
	ExitOK           = 0
	ExitFailed       = 1
	ExitUsage        = 2 // the command line is wrong
	ExitProtected    = 3
	ExitProfile      = 4
	ExitNotConnected = 5
)

// Timeout is the longest time of one command.
const Timeout = 30 * time.Second

// App is the command line with everything it needs from outside.
type App struct {
	Transport marshal.Transport
	Paths     setup.Paths
	// Build is for the commands version and doctor.
	Build     Build
	RulesPath string
	Stdout    io.Writer
	Stderr    io.Writer
}

// Run executes one command and returns the exit code.
func (a *App) Run(ctx context.Context, args []string) int {
	if len(args) == 0 {
		a.printHelp(a.Stderr)
		return ExitUsage
	}
	if slices.Contains(helpWords, args[0]) || args[0] == "help" {
		if len(args) == 1 || strings.HasPrefix(args[1], "-") {
			a.printHelp(a.Stdout)
			return ExitOK
		}
		args = []string{args[1], "--help"}
	}
	if args[0] == "--version" || args[0] == "-version" {
		args = append([]string{"version"}, args[1:]...)
	}
	for _, command := range commands() {
		if command.name == args[0] {
			return a.runCommand(ctx, command, args[1:])
		}
	}
	fmt.Fprintf(a.Stderr, "unknown command %q, run \"marshal --help\" for the list\n", args[0])
	return ExitUsage
}

func (a *App) runCommand(ctx context.Context, command command, args []string) int {
	flags := flag.NewFlagSet(command.name, flag.ContinueOnError)
	flags.SetOutput(io.Discard)
	err := command.run(a, ctx, flags, args)
	if err == nil {
		return ExitOK
	}
	if errors.Is(err, flag.ErrHelp) {
		a.printCommandHelp(command, flags)
		return ExitOK
	}
	if errors.Is(err, errUnhealthy) {
		return ExitFailed
	}
	fmt.Fprintln(a.Stderr, err)
	var invalid usageError
	var version marshal.VersionError
	var several marshal.ProfileError
	switch {
	case errors.As(err, &invalid):
		for _, form := range command.forms {
			fmt.Fprintf(a.Stderr, "usage: marshal %s\n", form)
		}
		return ExitUsage
	case errors.Is(err, marshal.ErrNotConnected):
		fmt.Fprintln(a.Stderr, "start the browser and wait up to 30 seconds; \"marshal doctor\" shows what is missing")
		return ExitNotConnected
	case errors.As(err, &rules.ProtectedError{}):
		if flags.Lookup(flagForce) != nil {
			fmt.Fprintln(a.Stderr, "the group belongs to a person or to another program; use --force to do it anyway")
		}
		return ExitProtected
	case errors.As(err, &marshal.SameIDError{}), errors.As(err, &several) && slices.ContainsFunc(several.Running, sameID):
		fmt.Fprintln(a.Stderr, "two running profiles have one id, because one is a copy of the other: "+setup.NewIDStep)
		return ExitProfile
	case errors.As(err, &several):
		fmt.Fprintln(a.Stderr, "use --profile <name>; the name is set in the options of the extension")
		return ExitProfile
	case errors.As(err, &version):
		if version.Newer() {
			fmt.Fprintln(a.Stderr, "update this program; \"marshal doctor\" shows which program the browser uses")
		} else {
			fmt.Fprintln(a.Stderr, "run \"marshal install\", then click the reload button of marshal in chrome://extensions")
		}
	}
	return ExitFailed
}

func sameID(profile marshal.Profile) bool { return profile.SameID }

var helpWords = []string{"--help", "-help", "-h"}

// parse accepts between least and most arguments after the flags; most < 0 means no limit.
// A word that asks for the help counts in every place before "--", so it is never a title or a URL.
func parse(flags *flag.FlagSet, args []string, least, most int) error {
	words := args
	if end := slices.Index(args, "--"); end >= 0 {
		words = args[:end]
	}
	if slices.ContainsFunc(words, func(word string) bool { return slices.Contains(helpWords, word) }) {
		return flag.ErrHelp
	}
	if err := flags.Parse(args); err != nil {
		if errors.Is(err, flag.ErrHelp) {
			return err
		}
		return usageError{err.Error()}
	}
	switch count := flags.NArg(); {
	case most == 0 && count > 0:
		return usageError{fmt.Sprintf("%s takes no arguments, got %q", flags.Name(), flags.Arg(0))}
	case count < least:
		return usageError{fmt.Sprintf("%s needs more arguments", flags.Name())}
	case most > 0 && count > most:
		return usageError{fmt.Sprintf("%s got too many arguments", flags.Name())}
	}
	return nil
}

func writeJSON(w io.Writer, value any) error {
	encoder := json.NewEncoder(w)
	encoder.SetEscapeHTML(false)
	encoder.SetIndent("", "  ")
	return encoder.Encode(value)
}
